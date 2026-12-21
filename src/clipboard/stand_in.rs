//! A private host desktop for tests: a compositor of its own, on a thread,
//! with a seat, a clipboard and `ext-data-control-v1`. Tests never touch the
//! real host's clipboard.
use super::Contents;
use crate::compositor::Connection;
use smithay::{
    delegate_compositor, delegate_data_device, delegate_ext_data_control, delegate_seat,
    input::{Seat, SeatHandler, SeatState, pointer::CursorImageStatus},
    reexports::wayland_server::{Client, Display, protocol::wl_surface::WlSurface},
    wayland::compositor::{CompositorClientState, CompositorHandler, CompositorState},
    wayland::selection::{
        SelectionHandler, SelectionSource, SelectionTarget,
        data_device::{
            ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
            request_data_device_client_selection, set_data_device_selection,
        },
        ext_data_control::{DataControlHandler, DataControlState},
    },
};
use std::{
    io::{Read, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    time::Duration,
};

enum Order {
    Copy(Contents),
    Paste(String, OwnedFd),
}
struct Host {
    compositor: CompositorState,
    seats: SeatState<Self>,
    seat: Seat<Self>,
    data: DataDeviceState,
    control: DataControlState,
    copied: Sender<Vec<String>>,
}
pub struct StandIn {
    orders: Sender<Order>,
    /// Formats of every selection a client set.
    pub copied: Receiver<Vec<String>>,
}
impl StandIn {
    /// The stand-in, and a connection to it for the bridge. It shuts down
    /// with this handle.
    pub fn start() -> anyhow::Result<(Self, UnixStream)> {
        let (ours, theirs) = UnixStream::pair()?;
        let (orders, received) = mpsc::channel();
        let (copied, reported) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        std::thread::spawn(move || {
            let mut display = Display::<Host>::new().unwrap();
            let mut dh = display.handle();
            let mut seats = SeatState::new();
            let seat = seats.new_wl_seat(&dh, "host");
            let mut host = Host {
                compositor: CompositorState::new::<Host>(&dh),
                seats,
                seat,
                data: DataDeviceState::new::<Host>(&dh),
                control: DataControlState::new::<Host, _>(&dh, None, |_| true),
                copied,
            };
            dh.insert_client(theirs, Arc::new(Connection::default()))
                .unwrap();
            ready.send(()).unwrap();
            loop {
                if display.dispatch_clients(&mut host).is_err() {
                    break;
                }
                let _ = display.flush_clients();
                match received.recv_timeout(Duration::from_millis(2)) {
                    Ok(Order::Copy(contents)) => {
                        let formats = contents.keys().cloned().collect();
                        set_data_device_selection(&dh, &host.seat, formats, Arc::new(contents))
                    }
                    Ok(Order::Paste(format, fd)) => {
                        request_data_device_client_selection(&host.seat, format, fd).unwrap()
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
                let _ = display.flush_clients();
            }
        });
        started.recv()?;
        Ok((
            Self {
                orders,
                copied: reported,
            },
            ours,
        ))
    }
    /// An app on the host copies this.
    pub fn copy(&self, contents: Contents) {
        self.orders.send(Order::Copy(contents)).unwrap()
    }
    /// An app on the host pastes in this format. The contents arrive on
    /// the returned queue once the copying side has written them all.
    pub fn paste(&self, format: &str) -> Receiver<Vec<u8>> {
        let (reader, writer) = std::io::pipe().unwrap();
        self.orders
            .send(Order::Paste(format.into(), writer.into()))
            .unwrap();
        let (done, out) = mpsc::channel();
        std::thread::spawn(move || {
            let mut bytes = vec![];
            let mut reader = reader;
            if reader.read_to_end(&mut bytes).is_ok() {
                let _ = done.send(bytes);
            }
        });
        out
    }
}
impl CompositorHandler for Host {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }
    fn client_compositor_state<'a>(&self, c: &'a Client) -> &'a CompositorClientState {
        c.get_data::<Connection>().unwrap().state()
    }
    fn commit(&mut self, _: &WlSurface) {}
}
impl SeatHandler for Host {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;
    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }
    fn cursor_image(&mut self, _: &Seat<Self>, _: CursorImageStatus) {}
}
impl SelectionHandler for Host {
    type SelectionUserData = Arc<Contents>;
    fn new_selection(
        &mut self,
        ty: SelectionTarget,
        source: Option<SelectionSource>,
        _: Seat<Self>,
    ) {
        if ty == SelectionTarget::Clipboard
            && let Some(source) = source
        {
            let _ = self.copied.send(source.mime_types());
        }
    }
    fn send_selection(
        &mut self,
        _: SelectionTarget,
        format: String,
        fd: OwnedFd,
        _: Seat<Self>,
        contents: &Arc<Contents>,
    ) {
        if let Some(bytes) = contents.get(&format) {
            let _ = std::fs::File::from(fd).write_all(bytes);
        }
    }
}
impl DataDeviceHandler for Host {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data
    }
}
impl ClientDndGrabHandler for Host {}
impl ServerDndGrabHandler for Host {}
impl DataControlHandler for Host {
    fn data_control_state(&self) -> &DataControlState {
        &self.control
    }
}
delegate_compositor!(Host);
delegate_seat!(Host);
delegate_data_device!(Host);
delegate_ext_data_control!(Host);
