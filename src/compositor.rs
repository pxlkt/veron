use crate::geom::SCALE;
use crate::registry::{Command, Event, Mode as Request, Registry};
use crate::vulkan::{Gpu, Image};
use smithay::reexports::calloop::{Interest, LoopHandle};
use smithay::{backend::allocator::dmabuf::Dmabuf, delegate_dmabuf, wayland::dmabuf::*};
use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    delegate_fractional_scale, delegate_viewporter,
    desktop::{
        PopupKeyboardGrab, PopupKind, PopupManager, PopupPointerGrab, Window,
        find_popup_root_surface,
    },
    input::pointer::Focus,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    utils::SERIAL_COUNTER,
    wayland::{fractional_scale::*, viewporter::*, xwayland_shell::XWaylandShellState},
    xwayland::{X11Wm, XWaylandClientData, xwm::X11Window},
};
use smithay::{
    delegate_compositor, delegate_output, delegate_seat, delegate_shm, delegate_xdg_shell,
    input::{Seat, SeatHandler, SeatState, pointer::CursorImageStatus},
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::wayland_server::{
        Client, DisplayHandle, Resource,
        backend::ClientData,
        protocol::{
            wl_buffer::WlBuffer, wl_callback::WlCallback, wl_data_source::WlDataSource,
            wl_seat::WlSeat, wl_surface::WlSurface,
        },
    },
    utils::Serial,
    wayland::{buffer::BufferHandler, compositor::*, output::OutputHandler, shell::xdg::*, shm::*},
};
use smithay::{delegate_data_device, wayland::selection::data_device::*};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// Key repeat, as clients are told it: the delay in milliseconds before a
/// held key repeats, then repeats per second.
pub const REPEAT_DELAY: i32 = 400;
pub const REPEAT_RATE: i32 = 25;
#[derive(Default)]
pub struct Connection(CompositorClientState);
impl ClientData for Connection {}
impl Connection {
    #[cfg(test)]
    pub fn state(&self) -> &CompositorClientState {
        &self.0
    }
}
pub struct Server {
    gpu: Arc<Gpu>,
    pub imports: crate::vulkan::Imports,
    pub(crate) event_loop: LoopHandle<'static, Self>,
    pub(crate) display: DisplayHandle,
    dma: DmabufState,
    pub registry: Registry,
    pub initial_size: Option<[i32; 2]>,
    pub wm: Option<X11Wm>,
    pub clipboard: crate::clipboard::Clipboard,
    pub xshell: XWaylandShellState,
    pub xwindows: Vec<crate::x11::XWindow>,
    pub xpopups: Vec<crate::x11::XPopup>,
    pub last_x11_toplevel: Option<X11Window>,
    pub seat: Seat<Self>,
    pub cursor: CursorImageStatus,
    /// Something is dragged from an app, to be dropped on it or another, and
    /// what it looks like.
    pub dragged: Option<Option<WlSurface>>,
    /// The window whose app asks to have it moved, by a press on it.
    pub moving: Option<WlSurface>,
    pub hit: Option<(u64, [f64; 2])>,
    popups: PopupManager,
    pub(crate) requests: Vec<(WlSurface, Request, bool)>,
    compositor: CompositorState,
    data: DataDeviceState,
    shell: XdgShellState,
    shm: ShmState,
    seats: SeatState<Self>,
    output: Output,
    callbacks: Vec<WlCallback>,
    /// Callbacks held for the theater screen's window until its scheduled release.
    screen_callbacks: Vec<WlCallback>,
    /// Whether theater-screen callbacks are paced separately from other windows.
    pub hold_screen_callbacks: bool,
    /// Latest commit from the theater screen: when it became ready, whether it
    /// carried a new buffer, and whether it carried a frame callback.
    pub screen_commit: Option<(Instant, bool, bool)>,
}
/// The one mode of the display that apps see. Its rate is in millihertz,
/// rounded to a hundredth of a hertz so 60 is not told as 59.999.
fn mode(period: Duration) -> Mode {
    let rate = (100. / period.as_secs_f64()).round() as i32 * 10;
    Mode {
        size: (crate::geom::OUTPUT[0], crate::geom::OUTPUT[1]).into(),
        refresh: rate,
    }
}
impl Server {
    pub fn new(
        d: &DisplayHandle,
        gpu: Arc<Gpu>,
        event_loop: LoopHandle<'static, Self>,
    ) -> anyhow::Result<Self> {
        let mut dma = DmabufState::new();
        if let Some(f) = gpu.feedback()? {
            dma.create_global_with_default_feedback::<Self>(d, &f);
        }
        let output = Output::new(
            "VR-1".into(),
            PhysicalProperties {
                size: (530, 300).into(),
                subpixel: Subpixel::Unknown,
                make: "veron".into(),
                model: "virtual".into(),
            },
        );
        let mode = mode(crate::pace::FRAME);
        output.change_current_state(
            Some(mode),
            None,
            Some(smithay::output::Scale::Fractional(SCALE)),
            None,
        );
        output.set_preferred(mode);
        output.create_global::<Self>(d);
        let mut seats = SeatState::new();
        let mut seat = seats.new_wl_seat(d, "veron");
        seat.add_pointer();
        seat.add_keyboard(Default::default(), REPEAT_DELAY, REPEAT_RATE)?;
        FractionalScaleManagerState::new::<Self>(d);
        ViewporterState::new::<Self>(d);
        Ok(Self {
            gpu,
            imports: Default::default(),
            event_loop,
            display: d.clone(),
            dma,
            wm: None,
            clipboard: Default::default(),
            xshell: XWaylandShellState::new::<Self>(d),
            xwindows: vec![],
            xpopups: vec![],
            last_x11_toplevel: None,
            seat,
            cursor: CursorImageStatus::Hidden,
            dragged: None,
            moving: None,
            hit: None,
            popups: PopupManager::default(),
            requests: vec![],
            data: DataDeviceState::new::<Self>(d),
            registry: Registry::default(),
            initial_size: None,
            compositor: CompositorState::new_v6::<Self>(d),
            shell: XdgShellState::new::<Self>(d),
            shm: ShmState::new::<Self>(d, []),
            output,
            seats,
            callbacks: vec![],
            screen_callbacks: vec![],
            hold_screen_callbacks: false,
            screen_commit: None,
        })
    }
    /// Tell apps that a picture is shown for this long, if it is news.
    pub fn follow(&mut self, period: Duration) {
        let new = mode(period);
        if let Some(old) = self.output.current_mode().filter(|old| *old != new) {
            (self.output).change_current_state(Some(new), None, None, None);
            self.output.set_preferred(new);
            self.output.delete_mode(old)
        }
    }
    pub fn finish_frame(&mut self, time: u32) {
        for cb in self.callbacks.drain(..) {
            if cb.is_alive() {
                cb.done(time)
            }
        }
        if !self.hold_screen_callbacks {
            self.finish_screen(time);
        }
    }
    pub fn has_screen_callbacks(&self) -> bool {
        !self.screen_callbacks.is_empty()
    }
    pub fn finish_screen(&mut self, time: u32) {
        for cb in self.screen_callbacks.drain(..) {
            if cb.is_alive() {
                cb.done(time)
            }
        }
    }
    /// Whether `s` is the theater screen's window surface or a subsurface of it.
    fn is_theater_screen(&self, s: &WlSurface) -> bool {
        let Some(id) = self.registry.desktop.shell.theater.screen else {
            return false;
        };
        let Some(root) = self.registry.windows.get(&id).map(|w| &w.surface) else {
            return false;
        };
        let mut cur = s.clone();
        loop {
            if cur == *root {
                return true;
            }
            match get_parent(&cur) {
                Some(parent) => cur = parent,
                None => return false,
            }
        }
    }
}
impl CompositorHandler for Server {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor
    }
    fn client_compositor_state<'a>(&self, c: &'a Client) -> &'a CompositorClientState {
        if let Some(x) = c.get_data::<XWaylandClientData>() {
            &x.compositor_state
        } else {
            &c.get_data::<Connection>().unwrap().0
        }
    }
    fn destroyed(&mut self, s: &WlSurface) {
        self.registry.remove(s);
        if let Some(x) = self.xwindows.iter().find(|x| x.surface == *s) {
            self.remove_x11_window(x.x11.window_id())
        }
        self.xpopups.retain(|p| p.surface != *s);
        self.requests.retain(|(a, _, _)| a != s);
    }
    fn new_surface(&mut self, s: &WlSurface) {
        // Delay the whole transaction (including synchronized children) until the
        // implicit writer fence is ready. Other clients keep making progress.
        add_pre_commit_hook::<Self, _>(s, |state, dh, surface| {
            let pending = with_states(surface, |states| {
                let mut attrs = states.cached_state.get::<SurfaceAttributes>();
                let BufferAssignment::NewBuffer(buffer) = attrs.pending().buffer.as_ref()? else {
                    return None;
                };
                get_dmabuf(buffer)
                    .ok()?
                    .generate_blocker(Interest::READ)
                    .ok()
            });
            let (Some((blocker, source)), Some(client)) = (pending, surface.client()) else {
                return;
            };
            let display = dh.clone();
            match state.event_loop.insert_source(source, move |_, _, server| {
                server
                    .client_compositor_state(&client)
                    .blocker_cleared(server, &display);
                Ok(())
            }) {
                Ok(_) => add_blocker(surface, blocker),
                Err(e) => surface.post_error(0u32, format!("could not monitor DMA-BUF fence: {e}")),
            }
        });
        with_states(s, |a| {
            send_surface_state(s, a, SCALE.ceil() as i32, smithay::utils::Transform::Normal)
        })
    }
    fn commit(&mut self, s: &WlSurface) {
        let has_buffer = with_states(s, |a| {
            matches!(
                a.cached_state.get::<SurfaceAttributes>().current().buffer,
                Some(BufferAssignment::NewBuffer(_))
            )
        });
        on_commit_buffer_handler::<Self>(s);
        self.popups.commit(s);
        self.output.enter(s);
        let screen = self.is_theater_screen(s);
        let mut cbs = with_states(s, |a| {
            std::mem::take(
                &mut a
                    .cached_state
                    .get::<SurfaceAttributes>()
                    .current()
                    .frame_callbacks,
            )
        });
        let had_cb = !cbs.is_empty();
        if screen {
            let (prev_buf, prev_cb) = self
                .screen_commit
                .map_or((false, false), |(_, b, c)| (b, c));
            self.screen_commit = Some((Instant::now(), prev_buf || has_buffer, prev_cb || had_cb));
            if self.hold_screen_callbacks {
                self.screen_callbacks.append(&mut cbs);
            } else {
                self.callbacks.append(&mut cbs);
            }
        } else {
            self.callbacks.append(&mut cbs);
        }
        if let Some(t) = self
            .shell
            .toplevel_surfaces()
            .iter()
            .find(|t| t.wl_surface() == s)
        {
            if !t.is_initial_configure_sent() {
                if let Some([x, y]) = self.initial_size
                    && t.parent().is_none()
                {
                    let size = constrained(s, x, y);
                    t.with_pending_state(|a| a.size = Some(size));
                }
                t.send_configure();
            } else if self.registry.id(s).is_some()
                && !smithay::backend::renderer::utils::with_renderer_surface_state(s, |r| {
                    r.buffer().is_some()
                })
                .unwrap_or(false)
            {
                t.reset_initial_configure_sent();
                self.registry.remove(s);
                self.output.leave(s);
            }
        }
        if let Some(PopupKind::Xdg(p)) = self.popups.find_popup(s)
            && !p.is_initial_configure_sent()
        {
            let _ = p.send_configure();
        }
    }
}
pub fn constrained(
    surface: &WlSurface,
    x: i32,
    y: i32,
) -> smithay::utils::Size<i32, smithay::utils::Logical> {
    with_states(surface, |a| {
        let mut cache = a.cached_state.get::<SurfaceCachedState>();
        let v = cache.current();
        (
            limit(x, v.min_size.w, v.max_size.w),
            limit(y, v.min_size.h, v.max_size.h),
        )
            .into()
    })
}
impl FractionalScaleHandler for Server {
    fn new_fractional_scale(&mut self, s: WlSurface) {
        with_states(&s, |a| {
            with_fractional_scale(a, |f| f.set_preferred_scale(SCALE))
        })
    }
}
delegate_fractional_scale!(Server);
delegate_viewporter!(Server);
impl XdgShellHandler for Server {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.shell
    }
    fn new_toplevel(&mut self, _: ToplevelSurface) {}
    fn toplevel_destroyed(&mut self, t: ToplevelSurface) {
        self.requests.retain(|(s, _, _)| s != t.wl_surface());
        self.registry.remove(t.wl_surface())
    }
    fn new_popup(&mut self, p: PopupSurface, pos: PositionerState) {
        p.with_pending_state(|a| {
            a.geometry = pos.get_geometry();
            a.positioner = pos
        });
        let _ = self.popups.track_popup(PopupKind::Xdg(p));
    }
    fn grab(&mut self, p: PopupSurface, seat: WlSeat, serial: Serial) {
        if !self.seat.owns(&seat) {
            p.send_popup_done();
            return;
        }
        let popup = PopupKind::Xdg(p);
        let Ok(root) = find_popup_root_surface(&popup) else {
            return;
        };
        if let Ok(grab) = self
            .popups
            .grab_popup::<Self>(root, popup, &self.seat, serial)
        {
            let k = self.seat.get_keyboard().unwrap();
            k.set_focus(self, grab.current_grab(), serial);
            k.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
            self.seat.get_pointer().unwrap().set_grab(
                self,
                PopupPointerGrab::new(&grab),
                serial,
                Focus::Keep,
            );
        }
    }
    fn reposition_request(&mut self, p: PopupSurface, pos: PositionerState, token: u32) {
        p.with_pending_state(|a| {
            a.geometry = pos.get_geometry();
            a.positioner = pos
        });
        p.send_repositioned(token);
    }
    fn move_request(&mut self, t: ToplevelSurface, _: WlSeat, serial: Serial) {
        if self.seat.get_pointer().unwrap().has_grab(serial) {
            self.moving = Some(t.wl_surface().clone())
        }
    }
    fn maximize_request(&mut self, t: ToplevelSurface) {
        self.request(t, Request::Maximized, true)
    }
    fn unmaximize_request(&mut self, t: ToplevelSurface) {
        self.request(t, Request::Maximized, false)
    }
    fn fullscreen_request(
        &mut self,
        t: ToplevelSurface,
        _: Option<smithay::reexports::wayland_server::protocol::wl_output::WlOutput>,
    ) {
        self.request(t, Request::Fullscreen, true)
    }
    fn unfullscreen_request(&mut self, t: ToplevelSurface) {
        self.request(t, Request::Fullscreen, false)
    }
}
impl SeatHandler for Server {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;
    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seats
    }
    fn focus_changed(&mut self, seat: &Seat<Self>, focus: Option<&WlSurface>) {
        set_data_device_focus(&self.display, seat, focus.and_then(Resource::client));
    }
    fn cursor_image(&mut self, _: &Seat<Self>, status: CursorImageStatus) {
        self.cursor = status
    }
}
impl BufferHandler for Server {
    fn buffer_destroyed(&mut self, buffer: &WlBuffer) {
        self.imports.remove(buffer);
    }
}
impl ShmHandler for Server {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}
impl OutputHandler for Server {}
delegate_output!(Server);
delegate_seat!(Server);
delegate_xdg_shell!(Server);
delegate_compositor!(Server);
delegate_shm!(Server);
impl DataDeviceHandler for Server {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data
    }
}
impl ClientDndGrabHandler for Server {
    fn started(&mut self, _: Option<WlDataSource>, icon: Option<WlSurface>, _: Seat<Self>) {
        self.dragged = Some(icon)
    }
    fn dropped(&mut self, _: Option<WlSurface>, _: bool, _: Seat<Self>) {
        self.dragged = None
    }
}
impl ServerDndGrabHandler for Server {
    fn send(&mut self, _: String, _: std::os::fd::OwnedFd, _: Seat<Self>) {}
}
delegate_data_device!(Server);
impl Server {
    fn request(&mut self, t: ToplevelSurface, m: Request, on: bool) {
        self.requests.push((t.wl_surface().clone(), m, on));
        if t.is_initial_configure_sent() {
            t.send_configure();
        }
    }
    pub fn refresh(&mut self) {
        self.popups.cleanup();
        self.resolve_unbound_xpopups();
        let wayland: Vec<_> = self
            .shell
            .toplevel_surfaces()
            .iter()
            .map(|t| {
                (
                    t.wl_surface().clone(),
                    Window::new_wayland_window(t.clone()),
                    Vec::new(),
                )
            })
            .collect();
        let x11: Vec<_> = self
            .xwindows
            .iter()
            .filter(|w| !w.x11.is_override_redirect())
            .map(|w| {
                let id = w.x11.window_id();
                let origin = w.x11.geometry().loc;
                let popups = self
                    .xpopups
                    .iter()
                    .filter(|p| p.parent == Some(id) && p.surface.is_alive())
                    .map(|p| (p.surface.clone(), p.x11.geometry().loc - origin))
                    .collect();
                (
                    w.surface.clone(),
                    Window::new_x11_window(w.x11.clone()),
                    popups,
                )
            })
            .collect();
        for (s, w, x11_popups) in wayland.into_iter().chain(x11) {
            let cursor = match (&self.cursor, self.hit) {
                (CursorImageStatus::Surface(c), Some((id, [x, y])))
                    if c.is_alive() && self.registry.id(&s) == Some(id) =>
                {
                    let hot = with_states(c, |a| {
                        a.data_map
                            .get::<smithay::input::pointer::CursorImageSurfaceData>()
                            .unwrap()
                            .lock()
                            .unwrap()
                            .hotspot
                    });
                    Some((
                        c,
                        smithay::utils::Point::from((x.round() as i32, y.round() as i32)) - hot,
                    ))
                }
                _ => None,
            };
            let dragged = match (&self.dragged, self.hit) {
                (Some(Some(d)), Some((id, [x, y])))
                    if d.is_alive() && self.registry.id(&s) == Some(id) =>
                {
                    Some((d, (x.round() as i32, y.round() as i32).into()))
                }
                _ => None,
            };
            let pid = || {
                use smithay::reexports::wayland_server::Resource;
                let pid = if let Some(x) = w.x11_surface() {
                    x.get_client_pid().ok().or_else(|| x.pid())
                } else {
                    s.client()
                        .and_then(|c| c.get_credentials(&self.display).ok())
                        .map(|c| c.pid as u32)
                };
                pid.filter(|p| *p > 0)
            };
            self.registry
                .refresh(&s, w.clone(), x11_popups, [dragged, cursor], pid)
        }
        self.requests.retain(|(s, m, on)| {
            if let Some(id) = self.registry.id(s) {
                self.registry.emit(Event::Requested(id, *m, *on));
                false
            } else {
                true
            }
        });
    }
    pub fn commands(&mut self) {
        while let Some(c) = self.registry.commands.pop_front() {
            let id = match c {
                Command::Key(code, down, time) => {
                    use smithay::{backend::input::KeyState, input::keyboard::FilterResult};
                    let state = if down {
                        KeyState::Pressed
                    } else {
                        KeyState::Released
                    };
                    self.seat.get_keyboard().unwrap().input::<(), _>(
                        self,
                        (u32::from(code) + 8).into(),
                        state,
                        SERIAL_COUNTER.next_serial(),
                        time,
                        |_, _, _| FilterResult::Forward,
                    );
                    continue;
                }
                Command::Copy(contents) => {
                    self.copy(contents);
                    continue;
                }
                Command::Paste(to) => {
                    self.read_clipboard(to);
                    continue;
                }
                Command::Focus(id) => {
                    for (&i, w) in &self.registry.windows {
                        w.shell.set_activated(Some(i) == id);
                        if let Some(t) = w.shell.toplevel() {
                            t.send_pending_configure();
                        }
                    }
                    let focus = id.and_then(|i| self.registry.windows.get(&i)).map(|w| {
                        if let Some(x) = w.shell.x11_surface() {
                            self.last_x11_toplevel = Some(x.window_id());
                        }
                        w.surface.clone()
                    });
                    self.seat.get_keyboard().unwrap().set_focus(
                        self,
                        focus,
                        SERIAL_COUNTER.next_serial(),
                    );
                    continue;
                }
                Command::Size(i, ..) | Command::Close(i) | Command::Respond(i, ..) => i,
            };
            let Some(w) = self.registry.windows.get_mut(&id) else {
                continue;
            };
            w.shell.underlying_surface().apply(c);
        }
    }
}
pub fn limit(n: i32, min: i32, max: i32) -> i32 {
    n.clamp(
        min.max(1),
        if max > 0 {
            max.max(min).max(1)
        } else {
            i32::MAX
        },
    )
}

use smithay::desktop::WindowSurface as ClientWindow;
trait ClientCommands {
    fn apply(&self, c: Command);
}
impl ClientCommands for ClientWindow {
    fn apply(&self, c: Command) {
        match self {
            Self::Wayland(t) => match c {
                Command::Size(_, x, y) => {
                    let size = constrained(t.wl_surface(), x, y);
                    t.with_pending_state(|a| a.size = Some(size));
                    t.send_configure();
                }
                Command::Close(_) => t.send_close(),
                Command::Respond(_, mode, on) => {
                    let flag = match mode {
                        Request::Fullscreen => xdg_toplevel::State::Fullscreen,
                        Request::Maximized => xdg_toplevel::State::Maximized,
                    };
                    t.with_pending_state(|a| {
                        if on {
                            a.states.set(flag)
                        } else {
                            a.states.unset(flag)
                        }
                    });
                    t.send_configure();
                }
                _ => {}
            },
            Self::X11(x) => match c {
                Command::Close(_) => {
                    let _ = x.close();
                }
                Command::Size(_, a, b) => {
                    let mut r = x.geometry();
                    r.size = crate::x11::constrained(x, a, b);
                    let _ = x.configure(r);
                }
                Command::Respond(_, mode, on) => {
                    let _ = match mode {
                        Request::Maximized => x.set_maximized(on),
                        Request::Fullscreen => x.set_fullscreen(on),
                    };
                }
                _ => {}
            },
        }
    }
}
impl DmabufHandler for Server {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dma
    }
    fn dmabuf_imported(&mut self, _: &DmabufGlobal, b: Dmabuf, n: ImportNotifier) {
        match Image::import(&self.gpu, &b) {
            Ok(image) => {
                if let Ok(buffer) = n.successful::<Self>() {
                    self.imports.insert(buffer, Arc::new(image));
                }
            }
            Err(e) => {
                eprintln!("DMA-BUF import: {e}");
                n.failed()
            }
        }
    }
}
delegate_dmabuf!(Server);
