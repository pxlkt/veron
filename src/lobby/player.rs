//! The film as a guest in Veron sees it: a window like any app's, whose
//! pictures come from the host. Each is decoded when it comes and shown when
//! it is due (`due.rs`), without ever leaving the graphics card if that can
//! decode it. The sound is played beside the voices (`voice/streams.rs`).
use super::{
    codec::{Decoder, Picture, render_nodes},
    due::Clock,
    guest::APP,
    wire::{FromGuest, Kind, stamp},
};
use anyhow::{Context as _, Result, ensure};
use bytes::Bytes;
use std::{
    collections::{HashMap, VecDeque},
    ffi::OsString,
    fs::File,
    io::{Read, Write},
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
        unix::{
            fs::{FileExt, MetadataExt},
            net::UnixStream,
        },
    },
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};
use tokio::sync::mpsc as queue;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_compositor::WlCompositor,
        wl_pointer::{self, WlPointer},
        wl_registry::WlRegistry,
        wl_seat::{self, WlSeat},
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::{
    wp::linux_dmabuf::zv1::client::{
        zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1},
        zwp_linux_dmabuf_feedback_v1::{self, ZwpLinuxDmabufFeedbackV1},
        zwp_linux_dmabuf_v1::ZwpLinuxDmabufV1,
    },
    xdg::shell::client::{
        xdg_surface::{self, XdgSurface},
        xdg_toplevel::{self, XdgToplevel},
        xdg_wm_base::{self, XdgWmBase},
    },
};

/// This many messages wait for a player that is stuck, and then no more.
const WAITING: usize = 512;
/// This many pictures wait for their time decoded. The graphics card has
/// places for a few more than that.
const READY: usize = 8;
/// Pictures wait for a decoder that takes this long, in microseconds. Waiting
/// is no help to one that does not keep up: once it is this far behind it goes
/// on from a newer picture, after it had some time to begin.
const TAKES: i64 = 50_000;
const BEHIND: i64 = 150_000;
const BEGIN: i64 = 1_000_000;
/// BGRX, as DRM calls it.
const XRGB: u32 = u32::from_le_bytes(*b"XR24");
/// Before anything has come.
const SIZE: [u32; 2] = [1280, 720];

pub struct Player {
    /// And when each came.
    messages: mpsc::SyncSender<(i64, Bytes)>,
    clock: Clock,
    /// Some of them were left out.
    lost: Arc<AtomicBool>,
    wake: UnixStream,
    /// What there is to tell the host, that something is `Lost`. It ends with
    /// the window.
    pub says: queue::UnboundedReceiver<FromGuest>,
}
impl Player {
    /// Open a window there, or where any app would.
    pub fn open(display: Option<OsString>, clock: Clock) -> Result<Self> {
        let (messages, coming) = mpsc::sync_channel(WAITING);
        let (say, says) = queue::unbounded_channel();
        let (wake, woken) = UnixStream::pair()?;
        wake.set_nonblocking(true)?;
        woken.set_nonblocking(true)?;
        let lost = Arc::new(AtomicBool::new(false));
        let (theirs, same) = (lost.clone(), clock.clone());
        std::thread::spawn(move || {
            if let Err(e) = run(display, same, coming, &theirs, woken, say) {
                eprintln!("lobby: the film's window: {e:#}")
            }
        });
        Ok(Self {
            messages,
            clock,
            lost,
            wake,
            says,
        })
    }
    /// A `Config` or a `Picture`.
    pub fn show(&mut self, message: Bytes) {
        // It must not hold up the connection.
        if self.messages.try_send((self.clock.now(), message)).is_err() {
            self.lost.store(true, Ordering::Relaxed)
        }
        let _ = self.wake.write(&[0]);
    }
}
fn run(
    display: Option<OsString>,
    clock: Clock,
    coming: mpsc::Receiver<(i64, Bytes)>,
    lost: &AtomicBool,
    mut woken: UnixStream,
    say: queue::UnboundedSender<FromGuest>,
) -> Result<()> {
    let connection = match display {
        Some(name) => {
            let mut path = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default());
            path.push(name);
            Connection::from_socket(UnixStream::connect(path)?)?
        }
        None => Connection::connect_to_env()?,
    };
    let (globals, mut events) = registry_queue_init::<Window>(&connection)?;
    let mut window = Window::open(&globals, &mut events)?;
    let mut film = Film::new(clock, say);
    while !window.closed {
        events.dispatch_pending(&mut window)?;
        loop {
            if lost.swap(false, Ordering::Relaxed) {
                film.lose()
            }
            match coming.try_recv() {
                Ok((came, message)) => film.take(came, message, &window.card),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
            }
        }
        film.decode(&window.card);
        if let Some((made, picture)) = film.due()
            && let Err(e) = window.show(made, picture, &mut film, &events.handle())
        {
            eprintln!("lobby: a picture is not shown: {e:#}")
        }
        if film.say.is_closed() {
            return Ok(());
        }
        // Until something comes, or is due.
        let next = film.next();
        connection.flush()?;
        let Some(reading) = events.prepare_read() else {
            continue;
        };
        let wait = libc::timespec {
            tv_sec: next / 1_000_000,
            tv_nsec: next % 1_000_000 * 1000,
        };
        let mut from = [connection.as_fd().as_raw_fd(), woken.as_raw_fd()].map(|fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        });
        unsafe { libc::ppoll(from.as_mut_ptr(), 2, &wait, std::ptr::null()) };
        if from[0].revents != 0 {
            reading.read()?;
        } else {
            drop(reading)
        }
        if from[1].revents != 0 {
            let _ = woken.read(&mut [0; WAITING]);
        }
    }
    Ok(())
}
/// Pictures on their way to the window.
struct Film {
    clock: Clock,
    say: queue::UnboundedSender<FromGuest>,
    config: Bytes,
    decoder: Option<Decoder>,
    /// How many there were: each has places of its own for its pictures. And
    /// when the last one was made.
    made: usize,
    began: i64,
    /// The graphics card could not do it.
    slowly: bool,
    /// The next picture that can be shown is a whole one.
    lost: bool,
    /// When these came, and not yet decoded.
    coming: VecDeque<(i64, Bytes)>,
    /// By which decoder each is.
    ready: VecDeque<(usize, Picture)>,
}
impl Film {
    fn new(clock: Clock, say: queue::UnboundedSender<FromGuest>) -> Self {
        Self {
            clock,
            say,
            config: Bytes::new(),
            decoder: None,
            made: 0,
            began: 0,
            slowly: false,
            lost: true,
            coming: VecDeque::new(),
            ready: VecDeque::new(),
        }
    }
    /// Leave out what there is and ask for a whole picture.
    fn lose(&mut self) {
        if !std::mem::replace(&mut self.lost, true) {
            let _ = self.say.send(FromGuest::Lost);
        }
        self.leave_out()
    }
    /// All up to the next whole one, if that is there already.
    fn leave_out(&mut self) {
        while self.coming.front().is_some_and(|(_, m)| m[1] == 0) {
            self.coming.pop_front();
        }
    }
    fn take(&mut self, came: i64, message: Bytes, card: &Card) {
        match Kind::of(&message) {
            Some((Kind::Config, [_, _, _, _, ..])) => {
                self.config = message.slice(5..);
                self.slowly = false;
                self.coming.clear();
                self.lost = true;
                self.open(card)
            }
            Some((Kind::Picture, [_, rest @ ..])) if stamp(rest).is_some() => {
                self.coming.push_back((came, message))
            }
            _ => {}
        }
    }
    fn open(&mut self, card: &Card) {
        let node = card.node.as_deref().filter(|_| !self.slowly);
        let decoder = Decoder::new(node, &self.config).or_else(|e| {
            if node.is_some() {
                self.slowly = true;
                Decoder::new(None, &self.config)
            } else {
                Err(e)
            }
        });
        self.made += 1;
        self.began = self.clock.now();
        self.decoder = (decoder.inspect_err(|e| eprintln!("lobby: the film: {e:#}"))).ok()
    }
    /// Whether what comes next has waited for the decoder, and not for its
    /// time.
    fn behind(&self) -> bool {
        let now = self.clock.now();
        let Some((came, message)) = self.coming.front() else {
            return false;
        };
        let due = stamp(&message[2..]).map(|(at, _)| self.clock.due().at(at as i64));
        let began = now - self.began > BEGIN;
        began && now - came > BEHIND && due.is_some_and(|due| now > due)
    }
    /// Decode the next, unless enough are ready.
    fn decode(&mut self, card: &Card) {
        if self.behind() {
            self.lose()
        }
        if self.lost {
            self.leave_out()
        }
        if self.ready.len() >= READY {
            return;
        }
        let Some((came, message)) = self.coming.pop_front() else {
            return;
        };
        let Some((at, data)) = stamp(&message[2..]) else {
            return;
        };
        let Some(decoder) = &mut self.decoder else {
            return;
        };
        match decoder.decode(data, at, card.shows && !self.slowly) {
            Ok(picture) => {
                self.lost = false;
                let now = self.clock.now().min(came + TAKES);
                self.clock.due().came(now, at as i64);
                self.ready.extend(picture.map(|p| (self.made, p)))
            }
            Err(e) => {
                eprintln!("lobby: the film: {e:#}");
                // The processor can decode what this card cannot.
                if self.lost && !self.slowly && card.node.is_some() {
                    self.slowly = true;
                    self.open(card)
                }
                self.lost = false;
                self.lose()
            }
        }
    }
    /// The last of those that are due. Any before it are too late.
    fn due(&mut self) -> Option<(usize, Picture)> {
        let now = self.clock.due().stamp(self.clock.now());
        let count = (self.ready.iter())
            .take_while(|(_, p)| p.stamp() as i64 <= now)
            .count();
        self.ready.drain(..count).next_back()
    }
    /// How long until there is something to do.
    fn next(&self) -> i64 {
        if !self.coming.is_empty() && self.ready.len() < READY {
            return 0;
        }
        let now = self.clock.now();
        let due = (self.ready.front()).map(|(_, p)| self.clock.due().at(p.stamp() as i64));
        due.map_or(1_000_000, |at| (at - now).clamp(0, 1_000_000))
    }
}
/// The graphics card that shows what is on the window's surface.
#[derive(Default)]
struct Card {
    node: Option<String>,
    /// Whether it shows pictures that are on it.
    shows: bool,
}
struct Window {
    surface: WlSurface,
    _toplevel: (XdgSurface, XdgToplevel),
    dmabuf: Option<ZwpLinuxDmabufV1>,
    shm: WlShm,
    card: Card,
    /// Which arrangements of a picture on the card it can show.
    table: Vec<u8>,
    device: u64,
    modifiers: Vec<u64>,
    /// Buffers of pictures on the card: by which decoder's it is, and where.
    places: HashMap<(usize, u64), WlBuffer>,
    /// They are being looked at, and nothing is to be drawn there.
    held: HashMap<(usize, u64), Picture>,
    pages: Option<Pages>,
    configured: bool,
    told: bool,
    closed: bool,
}
impl Window {
    fn open(globals: &GlobalList, events: &mut EventQueue<Self>) -> Result<Self> {
        let queue = events.handle();
        let compositor: WlCompositor = globals.bind(&queue, 4..=6, ())?;
        let shell: XdgWmBase = globals.bind(&queue, 1..=6, ())?;
        let dmabuf: Option<ZwpLinuxDmabufV1> = globals.bind(&queue, 4..=5, ()).ok();
        let _seat: Option<WlSeat> = globals.bind(&queue, 1..=7, ()).ok();
        let surface = compositor.create_surface(&queue, ());
        let xdg = shell.get_xdg_surface(&surface, &queue, ());
        let toplevel = xdg.get_toplevel(&queue, ());
        toplevel.set_app_id(APP.into());
        toplevel.set_title("Lobby".into());
        surface.commit();
        let feedback = dmabuf.as_ref().map(|d| d.get_default_feedback(&queue, ()));
        let mut window = Self {
            surface,
            _toplevel: (xdg, toplevel),
            told: dmabuf.is_none(),
            dmabuf,
            shm: globals.bind(&queue, 1..=1, ())?,
            card: Card::default(),
            table: vec![],
            device: 0,
            modifiers: vec![],
            places: HashMap::new(),
            held: HashMap::new(),
            pages: None,
            configured: false,
            closed: false,
        };
        while !(window.configured && window.told) {
            events.blocking_dispatch(&mut window)?;
        }
        if let Some(feedback) = feedback {
            feedback.destroy()
        }
        let device = window.device;
        let node = (render_nodes().into_iter())
            .find(|node| std::fs::metadata(node).is_ok_and(|m| m.rdev() == device));
        window.card = Card {
            shows: node.is_some() && !window.modifiers.is_empty(),
            node,
        };
        // It is black until the first picture.
        window.page(SIZE, &queue, |to| {
            to.fill(0);
            Ok(())
        })?;
        Ok(window)
    }
    fn show(
        &mut self,
        made: usize,
        picture: Picture,
        film: &mut Film,
        queue: &QueueHandle<Self>,
    ) -> Result<()> {
        let size = picture.size();
        let place = picture.on_card().map(|c| (made, c.place));
        let Some(place) = place else {
            let decoder = film.decoder.as_mut().context("no decoder")?;
            return self.page(size, queue, |to| decoder.draw(&picture, to));
        };
        if let Some(on) = picture.on_card()
            && !self.places.contains_key(&place)
        {
            if !self.modifiers.contains(&on.modifier) {
                // It is copied from here on.
                self.card.shows = false;
                return Ok(());
            }
            self.forget(made);
            let dmabuf = self.dmabuf.as_ref().context("no dmabuf")?;
            let params = dmabuf.create_params(queue, ());
            let [high, low] = [(on.modifier >> 32) as u32, on.modifier as u32];
            params.add(on.file, 0, on.offset, on.stride, high, low);
            let [w, h] = size.map(|v| v as i32);
            let none = zwp_linux_buffer_params_v1::Flags::empty();
            let buffer = params.create_immed(w, h, XRGB, none, queue, Some(place));
            params.destroy();
            self.places.insert(place, buffer);
        }
        self.commit(&self.places[&place], size);
        self.held.insert(place, picture);
        Ok(())
    }
    /// Buffers of a decoder before this one are not used again.
    fn forget(&mut self, made: usize) {
        let held = &self.held;
        self.places.retain(|place, buffer| {
            let keep = place.0 == made || held.contains_key(place);
            if !keep {
                buffer.destroy()
            }
            keep
        })
    }
    /// Show what this draws, from memory.
    fn page(
        &mut self,
        size: [u32; 2],
        queue: &QueueHandle<Self>,
        draw: impl FnOnce(&mut [u8]) -> Result<()>,
    ) -> Result<()> {
        if self.pages.as_ref().is_none_or(|p| p.size != size) {
            self.pages = Some(Pages::new(&self.shm, size, queue)?)
        }
        let pages = self.pages.as_mut().context("no memory")?;
        let Some(free) = pages.busy.iter().position(|v| !v) else {
            return Ok(());
        };
        draw(&mut pages.drawn)?;
        let at = free * pages.drawn.len();
        pages.file.write_all_at(&pages.drawn, at as u64)?;
        pages.busy[free] = true;
        let buffer = pages.buffers[free].clone();
        self.commit(&buffer, size);
        Ok(())
    }
    fn commit(&self, buffer: &WlBuffer, size: [u32; 2]) {
        let [w, h] = size.map(|v| v as i32);
        self.surface.attach(Some(buffer), 0, 0);
        self.surface.damage_buffer(0, 0, w, h);
        self.surface.commit()
    }
}
/// Pictures in memory that the compositor sees as well.
struct Pages {
    size: [u32; 2],
    file: File,
    drawn: Vec<u8>,
    buffers: [WlBuffer; 3],
    busy: [bool; 3],
}
impl Pages {
    fn new(shm: &WlShm, size: [u32; 2], queue: &QueueHandle<Window>) -> Result<Self> {
        let fd = unsafe { libc::memfd_create(c"veron-lobby".as_ptr(), libc::MFD_CLOEXEC) };
        ensure!(fd >= 0, "no memory to share");
        let file = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
        let stride = Decoder::stride(size[0]);
        let bytes = stride * size[1] as usize;
        file.set_len(bytes as u64 * 3)?;
        let pool = shm.create_pool(file.as_fd(), bytes as i32 * 3, queue, ());
        let ([w, h], stride) = (size.map(|v| v as i32), stride as i32);
        let format = wl_shm::Format::Xrgb8888;
        let buffers = std::array::from_fn(|i| {
            pool.create_buffer((i * bytes) as i32, w, h, stride, format, queue, None)
        });
        pool.destroy();
        Ok(Self {
            size,
            file,
            drawn: vec![0; bytes],
            buffers,
            busy: [false; 3],
        })
    }
}
impl Drop for Pages {
    fn drop(&mut self) {
        self.buffers.iter().for_each(WlBuffer::destroy)
    }
}
/// Which place on the card it is of, if it is.
type Place = Option<(usize, u64)>;
impl Dispatch<WlBuffer, Place> for Window {
    fn event(
        window: &mut Self,
        buffer: &WlBuffer,
        event: wl_buffer::Event,
        place: &Place,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let wl_buffer::Event::Release = event else {
            return;
        };
        if let Some(place) = place {
            window.held.remove(place);
        } else if let Some(pages) = &mut window.pages
            && let Some(i) = pages.buffers.iter().position(|b| b == buffer)
        {
            pages.busy[i] = false
        }
    }
}
impl Dispatch<ZwpLinuxDmabufFeedbackV1, ()> for Window {
    fn event(
        window: &mut Self,
        _: &ZwpLinuxDmabufFeedbackV1,
        event: zwp_linux_dmabuf_feedback_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwp_linux_dmabuf_feedback_v1::Event;
        match event {
            Event::FormatTable { fd, size } => {
                let mut table = vec![0; size as usize];
                if File::from(fd).read_exact_at(&mut table, 0).is_ok() {
                    window.table = table
                }
            }
            Event::MainDevice { device } => {
                if let Ok(device) = device.try_into() {
                    window.device = u64::from_ne_bytes(device)
                }
            }
            Event::TrancheFormats { indices } => {
                let rows = window.table.as_chunks::<16>().0;
                for i in indices.as_chunks::<2>().0 {
                    let Some(row) = rows.get(u16::from_ne_bytes(*i) as usize) else {
                        continue;
                    };
                    if row[..4] == XRGB.to_ne_bytes() {
                        let modifier = row[8..].try_into().expect("eight bytes");
                        window.modifiers.push(u64::from_ne_bytes(modifier))
                    }
                }
            }
            Event::Done => window.told = true,
            _ => {}
        }
    }
}
impl Dispatch<XdgSurface, ()> for Window {
    fn event(
        window: &mut Self,
        xdg: &XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            // It is as big as its pictures, whatever it is asked to be.
            xdg.ack_configure(serial);
            window.configured = true
        }
    }
}
impl Dispatch<XdgToplevel, ()> for Window {
    fn event(
        window: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_toplevel::Event::Close = event {
            window.closed = true
        }
    }
}
impl Dispatch<XdgWmBase, ()> for Window {
    fn event(
        _: &mut Self,
        shell: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            shell.pong(serial)
        }
    }
}
impl Dispatch<WlSeat, ()> for Window {
    fn event(
        _: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(has),
        } = event
            && has.contains(wl_seat::Capability::Pointer)
        {
            seat.get_pointer(queue, ());
        }
    }
}
impl Dispatch<WlPointer, ()> for Window {
    fn event(
        _: &mut Self,
        pointer: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // No cursor is in the way of the film.
        if let wl_pointer::Event::Enter { serial, .. } = event {
            pointer.set_cursor(serial, None, 0, 0)
        }
    }
}
impl Dispatch<WlRegistry, GlobalListContents> for Window {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
delegate_noop!(Window: ignore WlCompositor);
delegate_noop!(Window: ignore WlSurface);
delegate_noop!(Window: ignore WlShm);
delegate_noop!(Window: ignore WlShmPool);
delegate_noop!(Window: ignore ZwpLinuxDmabufV1);
delegate_noop!(Window: ignore ZwpLinuxBufferParamsV1);
#[cfg(test)]
mod tests {
    use super::*;
    use crate::lobby::{
        codec::{Encoder, Way},
        wire,
    };
    /// What is there of a film with these, each due as it comes.
    fn film() -> Result<(Film, queue::UnboundedReceiver<FromGuest>, Vec<Bytes>)> {
        let size = [320, 180];
        let mut encoder = Encoder::new(&Way::X264, size, 60, 1_000_000)?;
        let mut config = vec![Kind::Config as u8, 64, 1, 180, 0];
        config.extend(&encoder.config);
        let (say, said) = queue::unbounded_channel();
        let mut film = Film::new(Clock::default(), say);
        film.take(0, config.into(), &Card::default());
        let pictures = (0..12u64).map(|i| {
            let pixels = [i as u8 * 20, 90, 200, 255].repeat(320 * 180);
            let made = encoder.encode(&pixels, i * 1000, i % 6 == 0)?;
            let made = made.context("no picture")?;
            Ok(wire::picture(made.key, made.stamp, &made.data).into())
        });
        let pictures = pictures.collect::<Result<_>>()?;
        Ok((film, said, pictures))
    }
    fn ready(film: &Film) -> Vec<u64> {
        film.ready.iter().map(|v| v.1.stamp() / 1000).collect()
    }
    #[test]
    fn who_decodes_too_slowly_goes_on_from_a_whole_picture() -> Result<()> {
        let (mut film, mut said, pictures) = film()?;
        let card = Card::default();
        for picture in &pictures[..3] {
            film.take(film.clock.now(), picture.clone(), &card);
            film.decode(&card)
        }
        assert_eq!(ready(&film), [0, 1, 2]);
        assert!(said.try_recv().is_err());
        film.ready.clear();
        std::thread::sleep(std::time::Duration::from_millis(100));
        // These have waited for too long, but for the last three.
        let now = film.clock.now();
        for (i, picture) in pictures.iter().enumerate().skip(3) {
            let came = if i < 9 { now - BEHIND - 1000 } else { now };
            film.take(came, picture.clone(), &card)
        }
        // A decoder may take longer when it is new.
        assert!(!film.behind());
        film.began -= BEGIN;
        film.decode(&card);
        assert_eq!(ready(&film), [6]);
        assert_eq!(said.try_recv(), Ok(FromGuest::Lost));
        assert!(said.try_recv().is_err());
        Ok(())
    }
    #[test]
    fn the_last_that_is_due_is_shown() -> Result<()> {
        let (mut film, _said, pictures) = film()?;
        let card = Card::default();
        // Nothing follows from what is not there.
        for picture in &pictures[1..] {
            film.take(film.clock.now(), picture.clone(), &card);
            film.decode(&card)
        }
        assert_eq!(ready(&film), [6, 7, 8, 9, 10, 11]);
        std::thread::sleep(std::time::Duration::from_millis(20));
        let (_, picture) = film.due().unwrap();
        assert_eq!(picture.stamp(), 11_000);
        assert!(film.ready.is_empty() && film.due().is_none());
        Ok(())
    }
}
