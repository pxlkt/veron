//! One clipboard for Wayland clients, X11 clients, veron itself and the
//! host desktop. Wayland and X11 share every format through Smithay's XWM
//! bridge, and the host's clipboard through [`host`]. Contents only move
//! when someone pastes: the pasting side gets a pipe to the copying side.
pub mod host;
#[cfg(test)]
pub mod stand_in;
use crate::compositor::Server;
use smithay::wayland::selection::{
    SelectionHandler, SelectionSource, SelectionTarget,
    data_device::{
        clear_data_device_selection, current_data_device_selection_userdata,
        request_data_device_client_selection, set_data_device_selection,
    },
};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    os::fd::OwnedFd,
    sync::Arc,
};

/// The most text veron itself takes from the clipboard.
const PASTED: u64 = 4096;
/// Something veron copied itself, by format.
pub type Contents = BTreeMap<String, Arc<[u8]>>;
/// Who holds a selection that no Wayland client owns.
#[derive(Clone)]
pub enum Origin {
    X11,
    /// The host's copy with this serial.
    Host(u64),
    Own(Arc<Contents>),
}
#[derive(Default)]
pub struct Clipboard {
    /// The bridge to the host's clipboard, when the host offers one.
    pub host: Option<host::Host>,
    /// Formats of a selection XWayland has not been told about yet.
    owed_to_x11: Option<Vec<String>>,
}
/// Serve bytes to whoever asked for them, without holding up the frame.
fn write(fd: OwnedFd, bytes: Arc<[u8]>) {
    std::thread::spawn(move || {
        let _ = std::fs::File::from(fd).write_all(&bytes);
    });
}
impl SelectionHandler for Server {
    type SelectionUserData = Origin;
    /// A Wayland client took or cleared a selection.
    fn new_selection(
        &mut self,
        ty: SelectionTarget,
        source: Option<SelectionSource>,
        _: smithay::input::Seat<Self>,
    ) {
        let formats = source.map(|s| s.mime_types());
        if ty == SelectionTarget::Clipboard {
            // Whatever XWayland was still owed is no longer the clipboard.
            self.clipboard.owed_to_x11 = None
        }
        if let Some(wm) = &mut self.wm
            && let Err(e) = wm.new_selection(ty, formats.clone())
        {
            eprintln!("clipboard: {e}")
        }
        if ty == SelectionTarget::Clipboard
            && let Some(formats) = formats
        {
            self.offer_host(formats)
        }
    }
    /// A Wayland client pastes a selection no Wayland client owns.
    fn send_selection(
        &mut self,
        ty: SelectionTarget,
        format: String,
        fd: OwnedFd,
        _: smithay::input::Seat<Self>,
        origin: &Origin,
    ) {
        match origin {
            Origin::X11 => {
                if let Some(wm) = &mut self.wm
                    && let Err(e) = wm.send_selection(ty, format, fd, self.event_loop.clone())
                {
                    eprintln!("clipboard: {e}")
                }
            }
            origin => self.paste(origin.clone(), format, fd),
        }
    }
}
impl Server {
    fn origin(&self) -> Option<Origin> {
        current_data_device_selection_userdata(&self.seat).map(|o| o.clone())
    }
    fn offer_host(&mut self, formats: Vec<String>) {
        if let Some(host) = &mut self.clipboard.host {
            host.offer(formats)
        }
    }
    /// Write a selection held outside Wayland into a paste's pipe.
    fn paste(&mut self, origin: Origin, format: String, fd: OwnedFd) {
        match origin {
            Origin::Host(serial) => {
                if let Some(host) = &mut self.clipboard.host {
                    host.receive(serial, format, fd)
                }
            }
            Origin::Own(contents) => {
                if let Some(bytes) = contents.get(&format) {
                    write(fd, bytes.clone())
                }
            }
            Origin::X11 => {
                if let Some(wm) = &mut self.wm
                    && let Err(e) = wm.send_selection(
                        SelectionTarget::Clipboard,
                        format,
                        fd,
                        self.event_loop.clone(),
                    )
                {
                    eprintln!("clipboard: {e}")
                }
            }
        }
    }
    /// An X11 client may use the clipboard while one of them has the keyboard.
    pub fn x11_focused(&self) -> bool {
        use smithay::reexports::wayland_server::Resource;
        let focus = self.seat.get_keyboard().and_then(|k| k.current_focus());
        focus.is_some_and(|surface| {
            self.registry
                .windows
                .values()
                .any(|w| w.shell.x11_surface().is_some() && w.surface.id() == surface.id())
        })
    }
    /// An X11 client took the clipboard.
    pub fn x11_selection(&mut self, formats: Vec<String>) {
        set_data_device_selection(&self.display, &self.seat, formats.clone(), Origin::X11);
        self.clipboard.owed_to_x11 = None;
        self.offer_host(formats)
    }
    pub fn x11_cleared(&mut self) {
        if matches!(self.origin(), Some(Origin::X11)) {
            clear_data_device_selection(&self.display, &self.seat)
        }
    }
    /// An X11 client pastes.
    pub fn x11_paste(&mut self, format: String, fd: OwnedFd) {
        self.serve(format, fd)
    }
    /// Write the clipboard, whoever holds it, into a paste's pipe.
    fn serve(&mut self, format: String, fd: OwnedFd) {
        match self.origin() {
            None => {
                if let Err(e) = request_data_device_client_selection(&self.seat, format, fd) {
                    eprintln!("clipboard: {e}")
                }
            }
            Some(origin) => self.paste(origin, format, fd),
        }
    }
    /// Make a selection that no client owns the clipboard's, everywhere.
    fn hold(&mut self, formats: Vec<String>, origin: Origin) {
        set_data_device_selection(&self.display, &self.seat, formats.clone(), origin);
        self.clipboard.owed_to_x11 = Some(formats);
        self.tell_x11()
    }
    /// veron copies something of its own, for its clients and the host.
    pub fn copy(&mut self, contents: Contents) {
        let formats: Vec<String> = contents.keys().cloned().collect();
        self.hold(formats.clone(), Origin::Own(contents.into()));
        self.offer_host(formats)
    }
    /// Send on what text the clipboard has, once whoever copied it has written
    /// it. Nothing comes if it has none.
    pub fn read_clipboard(&mut self, to: std::sync::mpsc::Sender<String>) {
        let Ok((from, write)) = std::io::pipe() else {
            return;
        };
        self.serve("text/plain;charset=utf-8".into(), write.into());
        std::thread::spawn(move || {
            let mut bytes = vec![];
            // More than this is no line of text.
            let read = from.take(PASTED).read_to_end(&mut bytes);
            if read.is_ok_and(|n| n > 0) {
                let _ = to.send(String::from_utf8_lossy(&bytes).into_owned());
            }
        });
    }
    fn tell_x11(&mut self) {
        let Some(wm) = &mut self.wm else { return };
        let Some(formats) = self.clipboard.owed_to_x11.take() else {
            return;
        };
        if let Err(e) = wm.new_selection(SelectionTarget::Clipboard, Some(formats)) {
            eprintln!("clipboard: {e}")
        }
    }
    /// Carry the host's copies in and serve its pastes. Runs every frame.
    pub fn share_clipboard(&mut self) {
        self.tell_x11();
        let Some(host) = &self.clipboard.host else {
            return;
        };
        let events: Vec<_> = host.events().collect();
        for event in events {
            match event {
                host::Event::Copied { serial, formats } => self.hold(formats, Origin::Host(serial)),
                host::Event::Cleared => {
                    if matches!(self.origin(), Some(Origin::Host(_))) {
                        clear_data_device_selection(&self.display, &self.seat);
                        self.clipboard.owed_to_x11 = None;
                        if let Some(wm) = &mut self.wm
                            && let Err(e) = wm.new_selection(SelectionTarget::Clipboard, None)
                        {
                            eprintln!("clipboard: {e}")
                        }
                    }
                }
                host::Event::Wanted { format, fd } => self.serve(format, fd),
            }
        }
    }
}
