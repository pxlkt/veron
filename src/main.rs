mod ambience;
mod avatar;
mod backend;
mod capture;
mod chrome;
mod clipboard;
mod compositor;
mod control;
mod dictation;
mod environment;
mod files;
mod gamepad;
mod geom;
mod glyph;
mod hold;
mod host;
mod icons;
mod input;
#[cfg(test)]
mod lag;
mod layout;
mod link;
mod lobby;
mod pace;
mod registry;
mod scene;
mod share;
#[cfg(test)]
mod smoke;
mod themes;
mod ui;
mod vr;
mod vulkan;
mod x11;
use anyhow::{Result, ensure};
use smithay::reexports::wayland_server::{Display, ListeningSocket};
use std::{
    os::{fd::AsRawFd, unix::process::CommandExt},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};
use vr::headset::{Headset, Standing};
fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1).peekable();
    if args.next_if(|a| a == dictation::worker::FLAG).is_some() {
        dictation::worker::run()
    }
    if args.next_if(|a| a == dictation::captions::FLAG).is_some() {
        dictation::captions::run()
    }
    if args.peek().is_some_and(|a| a == "--version") {
        println!("veron {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    const USAGE: &str = "usage: veron [--headless] [-- command ...]
       veron --attach | --status | --quit
       veron --install | --uninstall | --get-speech
       veron --version";
    if args.peek().is_some_and(|a| a == "--help") {
        println!("{USAGE}");
        return Ok(());
    }
    // Nothing else runs yet that could be reading the environment.
    unsafe { vr::name() }
    let script = args.peek().and_then(|a| match a.to_str()? {
        "--install" => Some(("scripts/steam-install.py", None)),
        "--uninstall" => Some(("scripts/steam-install.py", Some("--remove"))),
        "--get-speech" => Some(("scripts/speech.py", None)),
        _ => None,
    });
    if let Some((script, option)) = script {
        let mut python = Command::new("python3");
        return Err(python
            .arg("-B")
            .arg(files::at(script))
            .args(option)
            .exec()
            .into());
    }
    if let Some(request) = args.peek().and_then(|a| control::Request::of(a)) {
        return control::ask(&control::socket()?, request);
    }
    let headless = args.next_if(|a| a == "--headless").is_some();
    ensure!(
        args.peek().is_none() || args.next().unwrap() == "--",
        "{USAGE}"
    );
    let running = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let flag = running.clone();
    ctrlc::set_handler(move || flag.store(false, std::sync::atomic::Ordering::Relaxed))?;
    // Runs made for looking at without a headset may be many.
    let control = (!headless)
        .then(|| control::Control::listen(control::socket()?))
        .transpose()?;
    let steamvr = |gpu| Headset::new(vr::Library::STEAMVR, gpu, Default::default());
    let mut app = App::new((!headless).then_some(steamvr))?;
    app.server.initial_size = Some(layout::DEFAULT);
    app.server.clipboard.host = clipboard::host::Host::connect()
        .map_err(|e| eprintln!("host clipboard: {e:#}"))
        .ok();
    let xdisplay = app.x11().map_err(|e| eprintln!("XWayland: {e}")).ok();
    if let Some(x) = &xdisplay {
        println!("DISPLAY={x}")
    }
    let name = app.socket.socket_name().unwrap();
    println!("WAYLAND_DISPLAY={}", name.to_string_lossy());
    app.server.registry.desktop.shell.services =
        ui::shell::services::Services::start(name, xdisplay.as_deref())
            .map_err(|e| eprintln!("desktop services: {e}"))
            .ok();
    app.server.registry.desktop.shell.ambience = Some(Default::default());
    if let Some(path) = files::config("pinned.json") {
        app.server.registry.desktop.shell.pins = ui::shell::pins::Pins::load(path)
    }
    if let Some(path) = files::config("taskbar.json") {
        app.server.registry.desktop.shell.now.load(path)
    }
    if let Some(path) = files::config("dictation.json") {
        app.server.registry.desktop.shell.dictation.load(path)
    }
    if let Some(path) = files::config("game.json") {
        app.server.registry.desktop.shell.game.load(path)
    }
    if let Some(path) = files::config("theater.json") {
        app.server.registry.desktop.shell.theater.volume.load(path)
    }
    let lobby = &mut app.server.registry.desktop.shell.lobby.link;
    lobby.display = Some(name.into());
    if let Some(path) = files::config("lobby.json") {
        lobby.load(path)
    }
    let dressing = &mut app.server.registry.desktop.shell.dressing;
    if let Some(path) = files::config("avatar.json") {
        dressing.closet.load(path, files::user("avatars"))
    }
    dressing.album.dir = Some(files::cache("avatars"));
    app.server.registry.desktop.shell.gpu = Some(app.backend.gpu.clone());
    app.server.registry.desktop.shell.dictation.spawn = Some(dictation::worker::spawn);
    if let Some(h) = &app.backend.headset {
        let controllers = h.controllers.pad();
        app.server.registry.desktop.shell.game.open = Some(Box::new(move || {
            let device = gamepad::uinput::Device::new()?;
            gamepad::player::Player::start(Box::new(device), controllers.clone())
        }))
    }
    let mut child = args
        .next()
        .map(|cmd| {
            let mut child = Command::new(cmd);
            child.env_remove("DISPLAY").env_remove(vr::NAME);
            if let Some(x) = &xdisplay {
                child.env("DISPLAY", x);
            }
            child
                .args(args)
                .env("WAYLAND_DISPLAY", name)
                .env_remove("WAYLAND_SOCKET")
                .spawn()
        })
        .transpose()?;
    let start = Instant::now();
    let mut pace = pace::Pace::default();
    let mut screen = pace::ScreenPace::default();
    while running.load(std::sync::atomic::Ordering::Relaxed) {
        let tick = Instant::now();
        for (request, reply) in control.iter().flat_map(|c| c.requests()) {
            match request {
                control::Request::Attach => app.attach(),
                control::Request::Quit => {
                    running.store(false, std::sync::atomic::Ordering::Relaxed)
                }
                control::Request::Status => {}
            }
            let _ = reply.send(match request {
                control::Request::Quit => "quitting".into(),
                _ => control::answer(&app.standing()),
            });
        }
        app.frame(start.elapsed().as_millis() as _)?;
        if app.server.registry.desktop.shell.quitting {
            break;
        }
        if let Some(c) = &mut child
            && c.try_wait()?.is_some()
        {
            child = None;
        }
        app.wait_between_ticks(start, tick, &mut pace, &mut screen, headless)?;
    }
    Ok(())
}

/// A frame while nobody sees them: apps keep running, and the GPU rests.
const AWAY: Duration = Duration::from_millis(100);

struct App {
    /// Whether the user was in it last frame.
    present: bool,
    backend: backend::Backend,
    display: Display<compositor::Server>,
    events: smithay::reexports::calloop::EventLoop<'static, compositor::Server>,
    server: compositor::Server,
    socket: ListeningSocket,
    pointer: input::Pointer,
}
impl App {
    /// `headset` makes the way into VR. Without one the app runs headless.
    fn new(headset: Option<impl FnOnce(Arc<vulkan::Gpu>) -> Headset>) -> Result<Self> {
        icons::register_font();
        let backend = backend::Backend::new(headset)?;
        let display = Display::new()?;
        let events = smithay::reexports::calloop::EventLoop::try_new()?;
        let server =
            compositor::Server::new(&display.handle(), backend.gpu.clone(), events.handle())?;
        let socket = ListeningSocket::bind_auto(host::SOCKET, 0..32)?;
        Ok(Self {
            present: false,
            backend,
            display,
            events,
            server,
            socket,
            pointer: Default::default(),
        })
    }
    fn x11(&self) -> Result<String> {
        x11::start(&self.display.handle(), self.events.handle())
    }
    /// The user wants to be in the headset.
    fn attach(&mut self) {
        if let Some(h) = &mut self.backend.headset {
            h.ask()
        }
    }
    fn beat(&self) -> Option<pace::Beat> {
        self.backend.headset.as_ref()?.beat()
    }
    fn standing(&self) -> Standing {
        let headless = || Standing::Out("this veron is headless".into());
        (self.backend.headset.as_ref()).map_or_else(headless, Headset::standing)
    }
    /// One frame with whatever the hands do, if there are any. Coming and
    /// going is no more to the apps than hands that rest.
    fn frame(&mut self, time: u32) -> Result<()> {
        let game = self.server.registry.desktop.shell.game.playing();
        let sample = (self.backend.headset.as_mut()).and_then(|h| h.poll(game));
        if let Some(beat) = self.beat() {
            self.server.follow(beat.period)
        }
        let left = std::mem::replace(&mut self.present, sample.is_some()) && sample.is_none();
        self.tick(time, |server, pointer| {
            if left {
                // Nothing stays held or listening while they are away.
                ui::shell::away(&mut server.registry.desktop)
            }
            if let Some(s) = sample.or(left.then(Default::default)) {
                pointer.deliver(server, s, time)
            }
            Ok(())
        })
    }
    fn tick(
        &mut self,
        time: u32,
        input: impl FnOnce(&mut compositor::Server, &mut input::Pointer) -> Result<()>,
    ) -> Result<()> {
        while let Some(stream) = self.socket.accept()? {
            self.display
                .handle()
                .insert_client(stream, Arc::new(compositor::Connection::default()))?;
        }
        let s = &mut self.server;
        self.events.dispatch(Duration::ZERO, s)?;
        self.display.dispatch_clients(s)?;
        s.refresh();
        let sky = self.backend.wants_real();
        let headset = &mut self.backend.headset;
        let d = &mut s.registry.desktop;
        d.shell.head = headset.as_ref().and_then(Headset::head);
        let floor = headset.as_ref().and_then(Headset::floor);
        d.shell.porthole.anchor(floor);
        let wanted = d.shell.porthole.showing(d.now) || sky;
        d.shell.porthole.live = headset.as_mut().is_some_and(|h| h.passthrough(wanted));
        // The hands act on the frame they were shown, the last one, and
        // this frame already shows what they did: nothing held trails its
        // hand by a frame.
        input(s, &mut self.pointer)?;
        // Advances the frame clock and presents the windows for it.
        ui::shell::update(&mut s.registry, time);
        ui::prepare(&mut s.registry);
        s.commands();
        s.share_clipboard();
        let controllers = self.backend.headset.as_ref().map(|h| &h.controllers);
        ui::shell::services::feedback(&mut s.registry, controllers);
        self.backend.render(&s.registry, &s.imports)?;
        for (id, size, told) in self.backend.told() {
            ui::shell::share::told(&mut s.registry, id, size, told)
        }
        // The scene just described is the one a screenshot is of.
        if let Some(corners) = s.registry.desktop.shell.screenshot.request.take() {
            self.backend.capture(corners)
        }
        if let Some(image) = self.backend.developed() {
            ui::shell::screenshot::developed(&mut s.registry, "Screenshot", image)
        }
        if std::mem::take(&mut s.registry.desktop.shell.camera.request) {
            self.backend.photograph(&s.registry)
        }
        if let Some(photo) = self.backend.photo() {
            ui::shell::screenshot::developed(&mut s.registry, "Photo", photo)
        }
        s.finish_frame(time);
        self.display.flush_clients()?;
        Ok(())
    }
    /// Send the theater screen's held frame callbacks right after refreshing
    /// the game pad so the client wakes up with fresh controller input.
    fn release_screen(
        &mut self,
        start: Instant,
        screen: &mut pace::ScreenPace,
        period: Duration,
    ) -> Result<()> {
        self.server.registry.desktop.shell.game.refresh_pad();
        let now = Instant::now();
        self.server.finish_screen(start.elapsed().as_millis() as _);
        self.display.flush_clients()?;
        screen.on_sent(now, period);
        Ok(())
    }
    /// Wait until the next compositor tick while waking promptly for Wayland
    /// commits, DMA-BUF writer fences, and the theater screen's scheduled frame
    /// callback.
    fn wait_between_ticks(
        &mut self,
        start: Instant,
        tick: Instant,
        pace: &mut pace::Pace,
        screen: &mut pace::ScreenPace,
        headless: bool,
    ) -> Result<()> {
        let done = Instant::now();
        let active = headless || self.present;
        let plan = if active {
            pace.plan(tick, done, self.beat())
        } else {
            pace::Plan {
                next_tick: tick + AWAY,
                current_beat: None,
                target_beat: None,
                period: pace::FRAME,
                lead: Duration::ZERO,
            }
        };
        let screen_id = self
            .server
            .registry
            .desktop
            .shell
            .theater
            .screen
            .filter(|_| self.server.registry.desktop.shell.theater.active());
        let hold = !headless && self.present && plan.target_beat.is_some() && screen_id.is_some();
        let changed = screen.sync(screen_id.filter(|_| hold));
        self.server.hold_screen_callbacks = hold;
        if !hold || changed {
            if !hold {
                screen.reset();
            }
            if self.server.has_screen_callbacks() {
                self.server.finish_screen(start.elapsed().as_millis() as _);
                self.display.flush_clients()?;
            }
            self.server.screen_commit = None;
            std::thread::sleep(plan.next_tick.saturating_duration_since(Instant::now()));
            return Ok(());
        }
        if let Some((at, has_buf, has_cb)) = self.server.screen_commit.take() {
            screen.on_commit(at, has_buf, has_cb, &plan);
        }
        if self.server.has_screen_callbacks() {
            let now = Instant::now();
            screen.ensure_scheduled(now, &plan);
            if screen.due(now) {
                self.release_screen(start, screen, plan.period)?;
            }
        }
        loop {
            let now = Instant::now();
            if now >= plan.next_tick {
                return Ok(());
            }
            let mut deadline = plan.next_tick;
            if self.server.has_screen_callbacks()
                && let Some(rel) = screen.next_release()
            {
                deadline = deadline.min(rel);
            }
            let wait = deadline.saturating_duration_since(now);
            let mut fds = [
                libc::pollfd {
                    fd: self.display.backend().poll_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: self.events.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            let ts = libc::timespec {
                tv_sec: wait.as_secs() as libc::time_t,
                tv_nsec: wait.subsec_nanos() as libc::c_long,
            };
            // SAFETY: both fds live for the duration of `self` and `ts` is valid.
            let rc = unsafe { libc::ppoll(fds.as_mut_ptr(), 2, &ts, std::ptr::null()) };
            if rc < 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() != std::io::ErrorKind::Interrupted {
                    return Err(err.into());
                }
            } else if rc > 0 {
                if fds[1].revents != 0 {
                    self.events.dispatch(Duration::ZERO, &mut self.server)?;
                }
                if fds[0].revents != 0 {
                    self.display.dispatch_clients(&mut self.server)?;
                }
                self.display.flush_clients()?;
                if let Some((at, has_buf, has_cb)) = self.server.screen_commit.take() {
                    // Late commit or fence before the beat: compose just the
                    // theater screen so this beat still gets a new picture.
                    if has_buf
                        && let Some(cur) = plan.current_beat
                        && screen.needs_catchup(cur, plan.period)
                        && at + pace::CATCHUP_CUTOFF < cur
                        && self.beat().is_none_or(|b| b.at + plan.period / 2 < cur)
                    {
                        self.server.refresh();
                        if self
                            .backend
                            .catch_up(&self.server.registry, &self.server.imports)?
                        {
                            screen.mark_satisfied(cur);
                        }
                    }
                    screen.on_commit(at, has_buf, has_cb, &plan);
                }
            }
            if self.server.has_screen_callbacks() {
                let now = Instant::now();
                screen.ensure_scheduled(now, &plan);
                if screen.due(now) {
                    self.release_screen(start, screen, plan.period)?;
                }
            }
        }
    }
}
