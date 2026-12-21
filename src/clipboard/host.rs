//! The host desktop's clipboard, reached as a client of the host compositor
//! through `ext-data-control-v1`, which works without keyboard focus. Every
//! format crosses, both ways, and nothing is read until someone pastes: a
//! paste on either side is handed a pipe straight to the copying app.
//!
//! The protocol runs on a thread of its own and talks to the frame loop
//! through two queues.
use anyhow::{Context, Result};
use std::{
    io::{Read, Write},
    os::fd::{AsFd, AsRawFd, OwnedFd},
    sync::{
        Mutex,
        mpsc::{self, Receiver, Sender},
    },
};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry::WlRegistry, wl_seat::WlSeat},
};
use wayland_protocols::ext::data_control::v1::client::{
    ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
    ext_data_control_source_v1::{self, ExtDataControlSourceV1},
};

/// Offered alongside everything veron puts on the host clipboard, so its
/// own selection coming back is not taken for news.
const MARKER: &str = "application/x-veron-selection";

/// What the host side did.
#[derive(Debug)]
pub enum Event {
    /// An app on the host copied something in these formats. `serial`
    /// names it when asking for its contents.
    Copied { serial: u64, formats: Vec<String> },
    /// The host's clipboard was emptied.
    Cleared,
    /// An app on the host pastes what veron offered, in this format, into
    /// this pipe.
    Wanted { format: String, fd: OwnedFd },
}
enum Command {
    Offer(Vec<String>),
    Receive {
        serial: u64,
        format: String,
        fd: OwnedFd,
    },
}
pub struct Host {
    commands: Sender<Command>,
    /// Writing a byte wakes the protocol thread; closing it ends the thread.
    wake: std::io::PipeWriter,
    events: Receiver<Event>,
}
impl Host {
    /// The compositor veron itself runs in.
    pub fn connect() -> Result<Self> {
        Self::start(Connection::connect_to_env().context("no host Wayland session")?)
    }
    /// A compositor on the other end of this socket.
    #[cfg(test)]
    pub fn over(stream: std::os::unix::net::UnixStream) -> Result<Self> {
        Self::start(Connection::from_socket(stream)?)
    }
    fn start(conn: Connection) -> Result<Self> {
        let (globals, mut queue) = registry_queue_init::<Bridge>(&conn)?;
        let qh = queue.handle();
        let seat: WlSeat = globals.bind(&qh, 1..=1, ())?;
        let manager: ExtDataControlManagerV1 = globals
            .bind(&qh, 1..=1, ())
            .context("the host compositor offers no ext-data-control")?;
        let device = manager.get_data_device(&seat, &qh, ());
        let (events, received) = mpsc::channel();
        let (commands, orders) = mpsc::channel();
        let (sleep, wake) = std::io::pipe()?;
        let mut bridge = Bridge {
            manager,
            device,
            offer: None,
            serial: 0,
            source: None,
            events,
        };
        // Learn the host's current selection before the frame loop asks.
        queue.roundtrip(&mut bridge)?;
        std::thread::Builder::new()
            .name("host clipboard".into())
            .spawn(move || {
                if let Err(e) = bridge.run(&conn, &mut queue, &orders, sleep) {
                    eprintln!("host clipboard: {e:#}")
                }
            })?;
        Ok(Self {
            commands,
            wake,
            events: received,
        })
    }
    fn send(&mut self, command: Command) {
        if self.commands.send(command).is_ok() {
            let _ = self.wake.write_all(&[0]);
        }
    }
    /// veron's clipboard now holds these formats: offer them to the host.
    pub fn offer(&mut self, formats: Vec<String>) {
        self.send(Command::Offer(formats))
    }
    /// Write the host's copy `serial` in this format into this pipe. A copy
    /// the host has since replaced writes nothing.
    pub fn receive(&mut self, serial: u64, format: String, fd: OwnedFd) {
        self.send(Command::Receive { serial, format, fd })
    }
    pub fn events(&self) -> impl Iterator<Item = Event> + '_ {
        self.events.try_iter()
    }
}

struct Bridge {
    manager: ExtDataControlManagerV1,
    device: ExtDataControlDeviceV1,
    /// The host's selection, when another app owns it.
    offer: Option<(u64, ExtDataControlOfferV1)>,
    serial: u64,
    /// veron's selection, while it is the host's.
    source: Option<ExtDataControlSourceV1>,
    events: Sender<Event>,
}
impl Bridge {
    fn run(
        &mut self,
        conn: &Connection,
        queue: &mut EventQueue<Self>,
        orders: &Receiver<Command>,
        mut sleep: std::io::PipeReader,
    ) -> Result<()> {
        let qh = queue.handle();
        loop {
            queue.dispatch_pending(self)?;
            conn.flush()?;
            let Some(guard) = queue.prepare_read() else {
                continue;
            };
            let mut fds =
                [guard.connection_fd().as_raw_fd(), sleep.as_raw_fd()].map(|fd| libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                });
            if unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) } < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(e.into());
            }
            if fds[0].revents != 0 {
                if let Err(e) = guard.read() {
                    let blocked = matches!(&e, wayland_client::backend::WaylandError::Io(io)
                        if io.kind() == std::io::ErrorKind::WouldBlock);
                    if !blocked {
                        return Err(e.into());
                    }
                }
            } else {
                drop(guard)
            }
            if fds[1].revents != 0 && sleep.read(&mut [0; 64])? == 0 {
                // veron let go of the bridge.
                return Ok(());
            }
            for order in orders.try_iter() {
                self.order(order, &qh)
            }
        }
    }
    fn order(&mut self, order: Command, qh: &QueueHandle<Self>) {
        match order {
            Command::Offer(formats) => {
                let source = self.manager.create_data_source(qh, ());
                for f in formats.iter().filter(|f| *f != MARKER) {
                    source.offer(f.clone())
                }
                source.offer(MARKER.into());
                self.device.set_selection(Some(&source));
                if let Some(old) = self.source.replace(source) {
                    old.destroy()
                }
            }
            Command::Receive { serial, format, fd } => {
                if let Some((current, offer)) = &self.offer
                    && *current == serial
                {
                    offer.receive(format, fd.as_fd())
                }
                // Our end closes here; the copying app holds the other.
            }
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Bridge {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as wayland_client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlSeat, ()> for Bridge {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: <WlSeat as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<ExtDataControlManagerV1, ()> for Bridge {
    fn event(
        _: &mut Self,
        _: &ExtDataControlManagerV1,
        _: <ExtDataControlManagerV1 as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
/// The formats an offer announced.
type Formats = Mutex<Vec<String>>;
fn formats(offer: &ExtDataControlOfferV1) -> Vec<String> {
    use wayland_client::Proxy;
    offer
        .data::<Formats>()
        .map(|f| f.lock().unwrap().clone())
        .unwrap_or_default()
}
impl Dispatch<ExtDataControlDeviceV1, ()> for Bridge {
    fn event(
        b: &mut Self,
        _: &ExtDataControlDeviceV1,
        event: ext_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_data_control_device_v1::Event;
        match event {
            Event::Selection { id } => {
                let old = b.offer.take().map(|(_, old)| old.destroy());
                let Some(offer) = id else {
                    // Only an emptied copy from the host is news.
                    if old.is_some() {
                        let _ = b.events.send(self::Event::Cleared);
                    }
                    return;
                };
                let formats = formats(&offer);
                if formats.is_empty() || formats.iter().any(|f| f == MARKER) {
                    // Our own selection, back from the host, or nothing.
                    offer.destroy();
                    return;
                }
                b.serial += 1;
                b.offer = Some((b.serial, offer));
                let _ = b.events.send(self::Event::Copied {
                    serial: b.serial,
                    formats,
                });
            }
            Event::PrimarySelection { id: Some(offer) } => offer.destroy(),
            Event::Finished => eprintln!("host clipboard: the host closed its data device"),
            _ => {}
        }
    }
    event_created_child!(Bridge, ExtDataControlDeviceV1, [
        ext_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ExtDataControlOfferV1, Formats::default()),
    ]);
}
impl Dispatch<ExtDataControlOfferV1, Formats> for Bridge {
    fn event(
        _: &mut Self,
        _: &ExtDataControlOfferV1,
        event: ext_data_control_offer_v1::Event,
        formats: &Formats,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let ext_data_control_offer_v1::Event::Offer { mime_type } = event {
            formats.lock().unwrap().push(mime_type)
        }
    }
}
impl Dispatch<ExtDataControlSourceV1, ()> for Bridge {
    fn event(
        b: &mut Self,
        source: &ExtDataControlSourceV1,
        event: ext_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_data_control_source_v1::Event;
        match event {
            Event::Send { mime_type, fd } => {
                if mime_type != MARKER {
                    let _ = b.events.send(self::Event::Wanted {
                        format: mime_type,
                        fd,
                    });
                }
            }
            Event::Cancelled => {
                if b.source.as_ref() == Some(source) {
                    b.source = None
                }
                source.destroy()
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard::{Contents, stand_in::StandIn};
    use std::time::{Duration, Instant};
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n not really";
    const WAIT: Duration = Duration::from_secs(5);
    fn next(bridge: &Host) -> Event {
        let start = Instant::now();
        loop {
            if let Some(e) = bridge.events().next() {
                return e;
            }
            assert!(start.elapsed() < WAIT, "the bridge said nothing");
            std::thread::sleep(Duration::from_millis(2))
        }
    }
    fn contents(items: &[(&str, &[u8])]) -> Contents {
        items
            .iter()
            .map(|(f, b)| (f.to_string(), (*b).into()))
            .collect()
    }
    #[test]
    fn host_copies_cross_in_every_format_when_pasted() -> Result<()> {
        let (host, socket) = StandIn::start()?;
        let mut bridge = Host::over(socket)?;
        host.copy(contents(&[
            ("image/png", PNG),
            ("text/plain;charset=utf-8", b"a picture"),
        ]));
        let Event::Copied { serial, formats } = next(&bridge) else {
            panic!("expected a copy")
        };
        assert_eq!(formats, ["image/png", "text/plain;charset=utf-8"]);
        let (mut reader, writer) = std::io::pipe()?;
        bridge.receive(serial, "image/png".into(), writer.into());
        let mut bytes = vec![];
        reader.read_to_end(&mut bytes)?;
        assert_eq!(bytes, PNG);
        // A copy the host has replaced gives nothing.
        host.copy(contents(&[("text/plain", b"newer")]));
        let Event::Copied { serial: newer, .. } = next(&bridge) else {
            panic!("expected a copy")
        };
        assert!(newer > serial);
        let (mut reader, writer) = std::io::pipe()?;
        bridge.receive(serial, "text/plain".into(), writer.into());
        let mut bytes = vec![];
        reader.read_to_end(&mut bytes)?;
        assert!(bytes.is_empty());
        Ok(())
    }
    #[test]
    fn veron_copies_reach_the_host_without_coming_back() -> Result<()> {
        let (host, socket) = StandIn::start()?;
        let mut bridge = Host::over(socket)?;
        bridge.offer(vec!["image/png".into(), "text/plain".into()]);
        let formats = host.copied.recv_timeout(WAIT)?;
        assert!(formats.iter().any(|f| f == "image/png"));
        assert!(formats.iter().any(|f| f == "text/plain"));
        let pasted = host.paste("image/png");
        let Event::Wanted { format, fd } = next(&bridge) else {
            panic!("expected a paste, not our own copy back")
        };
        assert_eq!(format, "image/png");
        std::fs::File::from(fd).write_all(PNG)?;
        assert_eq!(pasted.recv_timeout(WAIT)?, PNG);
        std::thread::sleep(Duration::from_millis(50));
        assert!(bridge.events().next().is_none());
        Ok(())
    }
}
