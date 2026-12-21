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
mod layout;
mod link;
mod pace;
mod registry;
mod scene;
#[cfg(test)]
mod smoke;
mod ui;
mod vr;
mod vulkan;
mod x11;
use anyhow::{Result, ensure};
use smithay::reexports::wayland_server::{Display, ListeningSocket};
use std::{
    os::unix::process::CommandExt,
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
        "usage: veron [--headless] [-- command ...]\n       veron --attach | --status | --quit\n       veron --install | --uninstall | --get-speech"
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
        let next = if headless || app.present {
            pace.next(tick, Instant::now(), app.beat())
        } else {
            tick + AWAY
        };
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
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
        let headset = &mut self.backend.headset;
        let d = &mut s.registry.desktop;
        d.shell.head = headset.as_ref().and_then(Headset::head);
        let floor = headset.as_ref().and_then(Headset::floor);
        d.shell.porthole.anchor(floor);
        let wanted = d.shell.porthole.showing(d.now);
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
        // The scene just described is the one a screenshot is of.
        if let Some(corners) = s.registry.desktop.shell.screenshot.request.take() {
            self.backend.capture(corners)
        }
        if let Some(image) = self.backend.developed() {
            ui::shell::screenshot::developed(&mut s.registry, image)
        }
        s.finish_frame(time);
        self.display.flush_clients()?;
        Ok(())
    }
}
