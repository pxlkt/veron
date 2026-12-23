//! Everything around the windows: taskbar, launcher, keyboard, notifications,
//! control panel and theater. Each surface is one module that draws a
//! `Canvas`; this module owns what they share: which panel is open, pointer
//! routing, and the per-frame update.
pub mod activity;
#[cfg(test)]
mod art;
pub mod camera;
mod canvas;
mod control;
pub mod dressing;
mod elsewhere;
pub mod game;
pub mod games;
mod grab;
mod keyboard;
mod launcher;
pub mod lobby;
pub mod me;
mod notifications;
pub mod now;
pub mod pins;
pub mod porthole;
mod radial;
pub mod screenshot;
pub mod services;
pub mod share;
pub mod splash;
pub mod steps;
mod tags;
mod talk;
mod taskbar;
pub mod theater;
mod voice;
#[cfg(test)]
mod web;
use super::{anim::*, highlight::HOVER_FADE, *};
use crate::glyph::Glyph;
use crate::{
    environment::Environment,
    registry::{Command, Event, Mode},
};
use canvas::*;
pub use services::Cue;
use services::{Message, Request, Services};
pub use taskbar::icon_of;

/// How far the surroundings darken around an open panel.
const DIM_SKY: f32 = 0.48;
const DIM_WINDOWS: f32 = 0.55;
/// The launcher has no background of its own, so the windows behind its
/// icons dim further.
const DIM_BEHIND_LAUNCHER: f32 = 0.8;
/// A panel rises this far as it opens.
const PANEL_RISE: f32 = 0.06;
/// Panels float just behind the taskbar and this far above its top edge.
const PANEL_BEHIND: f32 = 0.035;
const PANEL_GAP: f32 = 0.045;
const TURNS: f32 = 2.2;
/// How soon it turns that fast.
const SPINS: f32 = 12.;
/// The stick turns past the first of these to the side, and is at rest below
/// the other.
const PUSH: [f32; 2] = [0.5, 0.3];
/// Holding the face button this long brings the desktop round.
const FACE_HOLD: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Panel {
    Launcher,
    Keyboard,
    Notifications,
    Control,
    Theater,
    Share,
    /// Watching together, without theater's panel beside it.
    Lobby,
    /// Whether to leave theater, which leaves the lobby too.
    Leave,
    /// What was selected on the now bar.
    Activity,
    /// Our avatar and what it has on.
    Dressing,
}
impl Panel {
    const ALL: [Self; 10] = [
        Self::Launcher,
        Self::Keyboard,
        Self::Notifications,
        Self::Control,
        Self::Theater,
        Self::Share,
        Self::Lobby,
        Self::Leave,
        Self::Activity,
        Self::Dressing,
    ];
    /// Its surface's key.
    pub fn key(self) -> &'static str {
        match self {
            Self::Launcher => "launcher",
            Self::Keyboard => "keyboard",
            Self::Notifications => "notifications",
            Self::Control => "control",
            Self::Theater => "theater",
            Self::Share => "share",
            Self::Lobby => "lobby",
            Self::Leave => "leave",
            Self::Activity => "activity",
            Self::Dressing => "dressing",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Btn {
    Open(Panel),
    /// Anywhere bare on the taskbar: a grip there moves it.
    Grip,
    /// Anywhere bare on a panel: a grip there moves the taskbar it is
    /// attached to.
    Surface(Panel),
    /// Anywhere bare on the keyboard that stands on its own.
    Apart,
    /// Close that keyboard.
    PutAway,
    /// An app in the launcher's catalog.
    App(usize),
    /// An icon on the taskbar.
    Entry(usize),
    /// One of the launcher's tabs.
    Launcher(launcher::Tab),
    /// A game's cover, by its place in the row.
    Game(usize),
    /// Play the chosen game.
    Play,
    /// A page of the launcher.
    Page(i32),
    Search,
    Key(char),
    Code(u16),
    Shift,
    Symbols,
    Tilt,
    Clear,
    Scroll(i32),
    Desktop(Environment),
    Recenter,
    /// Dictation on or off: the A button.
    Voice,
    /// Backspace or Enter on the dictation caption.
    Caption(voice::Key),
    Dnd,
    /// A page of the control panel.
    Settings(control::Page),
    /// Show this capture card.
    Capture(usize),
    /// Game mode's explainer has been read.
    Explained,
    /// The window into the real world, opened or closed.
    Passthrough,
    Porthole(porthole::Part),
    Brightness(i32),
    Answer(Id, bool),
    Tab(theater::Tab),
    /// Have theater's picker show this.
    Side(theater::Side),
    Scene(theater::Scene),
    /// A seat of the room, by its place in the room's plan.
    Seat(usize),
    /// Take this along of what lies in the room, or put it back.
    Item(usize),
    TimeOfDay(theater::TimeOfDay),
    Size(i32),
    /// Have what is on the screen louder or quieter.
    Volume(i32),
    Curve,
    Lights,
    Glow,
    /// For the player with this id.
    Media(u32, services::MediaAction),
    Call(services::CallAction),
    /// Show more of this, from the now bar.
    Activity(activity::Part),
    /// Let an app show what goes on in it below the taskbar, or not.
    Source(now::Source),
    /// Write "colon three" as :3 in dictation, or not.
    Smileys,
    /// Start dictated sentences with a capital, or not.
    Capitals,
    Cinema,
    Exit,
    /// Take the window off theater's screen, in a lobby.
    TakeOut,
    Lobby(lobby::Act),
    Camera(camera::Act),
    /// In the Dressing Room.
    Dress(dressing::Act),
    /// End veron, after asking.
    Quit,
    Close(Id),
    /// This small window and theater's screen trade places.
    Swap(Id),
    /// It goes into its icon on the taskbar.
    Minimize(Id),
    /// Show this window to the app that asks for one.
    Pick(share::What),
    /// Show it none.
    Decline,
    /// Stop showing a window to an app, by the number of its request.
    Unshare(u32),
    /// Move an app open on the host desktop here, from its notice.
    MoveHere(u64),
}
impl Btn {
    /// Handles are held, not pressed, so they never light up.
    fn lights(self) -> bool {
        !matches!(
            self,
            Self::Grip
                | Self::Surface(_)
                | Self::Apart
                | Self::Porthole(porthole::Part::Body)
                | Self::Camera(camera::Act::Body)
        )
    }
}
/// Turning and facing the user move the world and everything in it; both ease.
#[derive(Default)]
struct View {
    heading: Option<Tween>,
    center: Option<[Tween; 3]>,
    /// Azimuth and tilt of the lean.
    lean: Option<[Tween; 2]>,
    /// How much the stick turns the user now, to the right, and how fast they
    /// turn from it.
    turns: f32,
    spin: f32,
    /// The stick does something else until it rests.
    latched: bool,
    /// When the face button went down, until it has acted or come up.
    facing: Option<f32>,
}
#[derive(Default)]
pub struct Shell {
    pub services: Option<Services>,
    /// What rooms are heard to do. Tests have none.
    pub ambience: Option<crate::ambience::Ambience>,
    /// What everyone does to the water of the room they are in, if it has any.
    pub splash: Option<crate::environment::splash::Splash>,
    pub steps: steps::Steps,
    /// What is on the screen makes sound.
    heard: bool,
    pub head: Option<Matrix>,
    /// The user has quit veron.
    pub quitting: bool,
    pub theater: theater::Theater,
    pub game: game::Game,
    open: Option<Panel>,
    panels: [Tween; Panel::ALL.len()],
    /// 0 to 1 while a panel is open.
    pub dim: f32,
    /// How much windows and their chrome dim, by which panel is open.
    hush: f32,
    view: View,
    pressed: bool,
    /// The taskbar, the separate keyboard, the porthole or the camera in the
    /// hand.
    grab: Option<grab::Grab>,
    /// How far the taskbar, with all that is attached to it, has been moved
    /// from its home in the world.
    dock: Glide,
    elsewhere: elsewhere::Watch,
    bar: taskbar::State,
    pub now: now::State,
    pub activity: activity::State,
    pub share: share::State,
    pub lobby: lobby::State,
    pub dressing: dressing::State,
    pub me: me::State,
    /// What avatars are drawn with. Without it, as in most tests, nobody is seen.
    pub gpu: Option<Arc<crate::vulkan::Gpu>>,
    launcher: launcher::State,
    pub pins: pins::Pins,
    keyboard: keyboard::State,
    pub porthole: porthole::Porthole,
    pub camera: camera::State,
    notifications: notifications::Inbox,
    control: control::State,
    pub dictation: crate::dictation::Dictation,
    voice: voice::State,
    radial: radial::State,
    pub screenshot: screenshot::State,
    /// What the panorama shows now: the desktop's or the theater's.
    pub environment: Environment,
    /// Brightness of the environment.
    pub shade: f32,
}
impl Shell {
    /// How much of the light an open panel leaves.
    pub fn dimmed(&self) -> f32 {
        1. - DIM_SKY * self.dim
    }
    fn show(&mut self, now: f32, p: Option<Panel>) {
        if p == Some(Panel::Control) && self.open != p {
            self.control.page = Default::default()
        }
        if p == Some(Panel::Dressing) && self.open != p {
            self.dressing.enter()
        }
        if p == Some(Panel::Theater) && self.open != p {
            self.theater.side = theater::Side::Scenes
        }
        self.open = p;
        for (panel, tween) in Panel::ALL.into_iter().zip(&mut self.panels) {
            tween.toggle(now, p == Some(panel), PANEL, Ease::Out)
        }
        if p == Some(Panel::Notifications) {
            self.notifications.read()
        }
        if p.is_some() {
            self.notifications.dismiss(now)
        }
        if p != Some(Panel::Launcher) {
            self.launcher.search = false
        }
        (self.lobby.field, self.lobby.who) = (None, None)
    }
    /// Whether a panel is there to be used. The keyboard is there beside one
    /// that asks for something to be typed, unless another is out.
    fn up(&self, p: Panel) -> bool {
        let types =
            p == Panel::Keyboard && self.lobby.field.is_some() && !self.keyboard.apart.open();
        self.open == Some(p) || types
    }
    /// Whether a panel has the pointer to itself: while it is open, the apps
    /// and the room behind it do not feel the lasers, wherever they are. The
    /// keyboard types into what is behind it, so it leaves them the pointer.
    pub fn holds(&self) -> bool {
        self.open.is_some_and(|p| p != Panel::Keyboard)
    }
    fn motion(&self, p: Panel) -> &Tween {
        &self.panels[p as usize]
    }
    fn progress(&self, now: f32, p: Panel) -> f32 {
        self.motion(p).value(now)
    }
    /// Windows and their chrome keep this much of their opacity.
    pub fn veil(&self) -> f32 {
        1. - self.hush
    }
    pub fn send(&self, request: Request) {
        if let Some(s) = &self.services {
            s.send(request)
        }
    }
    /// Straight ahead of the taskbar's place, `y` above eye level when it
    /// is at home and leaning back by `tilt` degrees. Whatever stands here
    /// is attached to the taskbar.
    fn anchor(&self, d: &Desktop, y: f32, depth: f32, tilt: f32) -> Matrix {
        self.stand(d, 0., y, depth, tilt)
    }
    /// As `anchor`, `yaw` round to the side.
    fn stand(&self, d: &Desktop, yaw: f32, y: f32, depth: f32, tilt: f32) -> Matrix {
        let at = Pose(self.dock.at(d.now)).then(stance(yaw, y, depth, tilt));
        d.layout.room(at)
    }
    /// Where a panel of `height` mockup pixels stands above the taskbar.
    fn above(&self, d: &Desktop, p: Panel, height: f32, tilt: f32) -> Matrix {
        let half = height * UNIT * tilt.to_radians().cos() / 2.;
        self.anchor(
            d,
            taskbar::TOP + PANEL_GAP + half - PANEL_RISE * (1. - self.progress(d.now, p)),
            taskbar::DEPTH + PANEL_BEHIND,
            tilt,
        )
    }
    fn poll(&mut self, now: f32) {
        while let Some(message) = self.services.as_ref().and_then(Services::receive) {
            self.told(now, message)
        }
    }
    /// What the companion says.
    fn told(&mut self, now: f32, message: Message) {
        match message {
            Message::Apps { items } => {
                crate::icons::refresh();
                self.launcher.apps = items
            }
            Message::Notification(notice) => {
                let silent = self.control.dnd || self.open.is_some();
                self.notifications.push(notice, now, silent)
            }
            Message::Media { items } => self.now.players = items,
            Message::Call(call) => self.now.call = call,
            Message::Threads(threads) => self.now.threads = threads,
            Message::Thread(reading) => self.activity.told(reading),
            Message::Cinema(cinema) => self.theater.cinema = cinema,
            Message::Heard { on } => self.heard = on,
            Message::Games { items, categories } => self.launcher.games.list(items, categories),
            Message::Captures { items } => self.control.captures = items,
            Message::Game(progress) => games::progress(self, now, progress),
            Message::Share(ask) => self.share.ask(ask),
            Message::Unshare { id } => self.share.over(id),
        }
    }
}
/// A place on the upright cylinder round the world's middle, `y` above eye
/// level, facing the middle and leaning back by `tilt` degrees.
fn stance(yaw: f32, y: f32, depth: f32, tilt: f32) -> Matrix {
    let ((s, c), (st, ct)) = (yaw.sin_cos(), tilt.to_radians().sin_cos());
    [
        [c, s * st, -s * ct, depth * s],
        [0., ct, st, y],
        [s, -c * st, c * ct, -depth * c],
    ]
}
pub fn update(r: &mut Registry, time: u32) {
    let now = time as f32 / 1000.;
    let since = (now - std::mem::replace(&mut r.desktop.now, now)).clamp(0., 0.05);
    r.desktop.layout.settle(since);
    r.desktop.shell.poll(now);
    let events: Vec<_> = r.events().collect();
    for event in events {
        match event {
            Event::Mapped(id, _) => {
                r.arrange();
                r.desktop
                    .cues
                    .push((Cue::Open, 1, r.windows[&id].transform));
                r.command(Command::Focus(Some(id)));
                games::opened(r, id)
            }
            Event::Unmapped(id) => {
                if !games::closed(r, id) {
                    theater::unmapped(r, id)
                }
            }
            Event::Requested(id, Mode::Fullscreen, on) => theater::request(r, id, on),
            Event::Requested(id, Mode::Maximized, on) => {
                r.command(Command::Respond(id, Mode::Maximized, on));
                if on {
                    let [w, h] = OUTPUT;
                    r.request_size(id, w, h)
                }
            }
            _ => {}
        }
    }
    let d = &mut r.desktop;
    d.layout.head = d.shell.head;
    let view = &mut d.shell.view;
    if let Some(turn) = view.heading {
        d.layout.heading = wrap(turn.value(now));
        if turn.settled(now) {
            view.heading = None
        }
    }
    view.spin += (view.turns * TURNS - view.spin) * (1. - (-since * SPINS).exp());
    if view.turns == 0. && view.spin.abs() < 0.01 {
        view.spin = 0.
    }
    if view.spin != 0. {
        // The world turns the other way, round whoever looks at it.
        view.heading = None;
        let head = d.layout.head.filter(|_| view.center.is_none());
        let round = head.map_or(d.layout.center, |h| Pose(h).origin());
        d.layout.turn(-view.spin * since, round)
    }
    if let Some(center) = view.center {
        d.layout.center = center.map(|t| t.value(now));
        if center.iter().all(|t| t.settled(now)) {
            view.center = None
        }
    }
    if let Some([azimuth, tilt]) = view.lean {
        d.layout.lean = crate::layout::Lean {
            azimuth: wrap(azimuth.value(now)),
            tilt: tilt.value(now),
        };
        if azimuth.settled(now) && tilt.settled(now) {
            view.lean = None
        }
    }
    games::update(r);
    me::measure(&mut r.desktop);
    theater::update(r, since);
    dressing::update(&mut r.desktop, since);
    camera::update(&mut r.desktop, since);
    lobby::update(r, since);
    splash::update(&mut r.desktop, since);
    steps::update(&mut r.desktop, since);
    theater::ambience(&mut r.desktop);
    let body = lobby::body(&r.desktop);
    me::update(&mut r.desktop, &body, since);
    screenshot::update(r);
    game::update(&mut r.desktop);
    share::update(r);
    voice::update(r);
    let mut open: Vec<_> = (r.windows.iter())
        .map(|(id, w)| (*id, chrome::label(w).0))
        .collect();
    open.sort();
    r.desktop.highlights.update(now);
    let s = &mut r.desktop.shell;
    radial::update(s, now);
    elsewhere::update(s, now, &open);
    s.pins.refresh(now, &s.launcher.apps, &open);
    let radial = s.radial.show.value(now).clamp(0., 1.);
    // What opens over the now bar is a small thing, as its pill is.
    s.dim = (Panel::ALL.into_iter().zip(&s.panels))
        .filter(|(p, _)| *p != Panel::Activity)
        .map(|(_, m)| m.value(now))
        .fold(radial, f32::max);
    s.hush = (Panel::ALL.into_iter().zip(&s.panels))
        .map(|(p, m)| {
            let strength = match p {
                Panel::Activity => 0.,
                Panel::Launcher => DIM_BEHIND_LAUNCHER,
                _ => DIM_WINDOWS,
            };
            m.value(now) * strength
        })
        .fold(radial * DIM_WINDOWS, f32::max);
    s.keyboard.update(now, s.now.any());
    // What asks for something to be typed brings the keyboard along.
    let up = s.up(Panel::Keyboard);
    s.panels[Panel::Keyboard as usize].toggle(now, up, PANEL, Ease::Out);
    // The taskbar steps away in theater until X calls it back, and carries
    // the theater button while there.
    let in_theater = s.theater.active();
    s.bar
        .show
        .toggle(now, !in_theater || s.theater.menu, PANEL, Ease::Spring);
    s.bar.theater.toggle(now, in_theater, QUICK, Ease::Out);
    now::update(r);
    activity::update(&mut r.desktop);
    let s = &mut r.desktop.shell;
    let t = s.theater.amount(now);
    s.environment = if t > 0.5 {
        s.theater.environment
    } else {
        r.desktop.environment
    };
    porthole::update(&mut r.desktop);
    let s = &mut r.desktop.shell;
    s.shade = s.dimmed() * s.theater.house_lights(now) * s.control.brightness(now);
    r.arrange()
}
pub fn surfaces(r: &Registry) -> Vec<Spec> {
    let d = &r.desktop;
    let s = &d.shell;
    let mut out = vec![];
    if s.bar.show.value(d.now) > 0. {
        out.push(taskbar::draw(r));
        out.extend(now::draw(d))
    }
    for p in Panel::ALL {
        let a = s.progress(d.now, p);
        if a <= 0. {
            continue;
        }
        let mut spec = match p {
            Panel::Launcher => launcher::draw(d, a),
            Panel::Keyboard => keyboard::draw(d, a),
            Panel::Notifications => notifications::draw(d, a),
            Panel::Control => control::draw(d, a),
            Panel::Theater => theater::draw(r, a),
            Panel::Share => share::draw(r, a),
            Panel::Lobby => lobby::draw(d, a),
            Panel::Leave => lobby::ask(d, a),
            Panel::Activity => activity::draw(d, a),
            Panel::Dressing => dressing::draw(d, a),
        };
        // Beneath its buttons, the whole panel is a handle.
        spec.regions.insert(
            0,
            Region {
                rect: [0., 0., 1., 1.],
                radius: 0.,
                action: Action::Shell(Btn::Surface(p)),
            },
        );
        // On its way out it is no longer in the way.
        if !s.up(p) {
            spec.regions.clear();
            spec.solid = false
        }
        out.push(spec);
    }
    out.extend(keyboard::apart(d));
    out.extend(notifications::toast(d));
    out.extend(radial::draw(d));
    out.extend(voice::caption(d));
    out.extend(game::draw(d));
    // What only shows something lets the laser through.
    let shown = out.len();
    out.extend(screenshot::draw(d));
    out.extend(game::toast(d));
    tags::draw(d, &mut out);
    for spec in &mut out[shown..] {
        spec.solid = false
    }
    theater::extras(r, &mut out);
    out.extend(camera::draw(d));
    // Glass lights one region: the brightest lit target on the surface.
    for spec in &mut out {
        let lit = d.highlights.lit(d.now).find_map(|(lit, amount)| {
            let region = spec
                .regions
                .iter()
                .find(|region| matches!((region.action, lit), (Action::Shell(v), Lit::Shell(b)) if v == b))?;
            Some(Highlight {
                rect: region.rect,
                radius: region.radius,
                amount,
            })
        });
        spec.material = Material::Glass(lit)
    }
    out.extend(camera::extras(d));
    out.extend(porthole::draw(d));
    out.extend(pins::draw(d));
    out
}
pub(crate) fn click(r: &mut Registry, b: Btn) {
    let now = r.desktop.now;
    let (focused, head) = (r.focused(), aside(&r.desktop));
    r.desktop.highlights.press(Lit::Shell(b), now);
    let s = &mut r.desktop.shell;
    match b {
        Btn::Open(p) => {
            let next = (s.open != Some(p)).then_some(p);
            if next == Some(Panel::Launcher) {
                s.send(Request::Games {})
            }
            s.show(now, next)
        }
        Btn::App(i) => {
            if let Some(app) = s.launcher.apps.get(i).map(|a| a.id.clone())
                && !games::launch(s, now, &app)
            {
                elsewhere::launch(s, now, &app);
                s.launcher.reset();
                s.show(now, None)
            }
        }
        Btn::Entry(i) => {
            let Some(entry) = s.pins.entries.get(i).cloned() else {
                return;
            };
            if games::front(r, &entry.windows) {
                return;
            }
            let s = &mut r.desktop.shell;
            let minimized = |id| r.windows.get(&id).is_some_and(|w| w.minimized);
            match taskbar::Press::of(&entry, focused, minimized) {
                Some(taskbar::Press::Launch) => {
                    let app = entry.key.clone();
                    if !games::launch(s, now, &app) {
                        elsewhere::launch(s, now, &app)
                    }
                }
                // In theater its windows come down beside the screen, or go
                // from there. What is on the screen stays on it.
                Some(taskbar::Press::Minimize(ids)) if r.desktop.shell.theater.active() => {
                    if !theater::put_away(r, &ids) {
                        theater::pull(r, &ids)
                    }
                }
                Some(taskbar::Press::Show(ids)) if r.desktop.shell.theater.active() => {
                    theater::pull(r, &ids)
                }
                Some(taskbar::Press::Show(ids)) => {
                    for &id in &ids {
                        r.minimize(id, false)
                    }
                    r.command(Command::Focus(Some(ids[0])))
                }
                Some(taskbar::Press::Minimize(ids)) => {
                    for id in ids {
                        r.minimize(id, true)
                    }
                }
                None => {}
            }
        }
        Btn::Launcher(tab) => s.launcher.turn_to(tab),
        Btn::Game(i) => s.launcher.games.pick(now, i),
        Btn::Play => games::play(s),
        Btn::Page(n) => s.launcher.show(now, n),
        Btn::MoveHere(notice) => elsewhere::act(s, now, notice),
        Btn::Search => s.launcher.search = !s.launcher.search,
        Btn::Shift => s.keyboard.shift = !s.keyboard.shift,
        Btn::Symbols => s.keyboard.symbols = !s.keyboard.symbols,
        Btn::Tilt => s.keyboard.upright = !s.keyboard.upright,
        Btn::Key(_) | Btn::Code(_) => {
            if s.lobby.field.is_some() {
                s.keyboard.shift = false;
                s.lobby.key(b)
            } else if s.launcher.search {
                s.launcher.edit(b)
            } else {
                keyboard::type_key(r, b)
            }
        }
        Btn::Clear => s.notifications.clear(),
        Btn::Scroll(d) => s.notifications.scroll(d),
        Btn::Desktop(e) => r.desktop.environment = e,
        Btn::Voice => voice::toggle(&mut r.desktop),
        Btn::Caption(key) => voice::press(r, key),
        Btn::Settings(page) => s.control.page = page,
        Btn::Capture(i) => control::capture(r, i),
        Btn::Explained => s.game.explained(now),
        Btn::Dnd => s.control.dnd = !s.control.dnd,
        Btn::Passthrough => porthole::toggle(&mut r.desktop),
        Btn::Porthole(porthole::Part::Close) => porthole::close(&mut r.desktop),
        // Like a press on any window, it puts an open panel away.
        Btn::Porthole(_) => s.show(now, None),
        Btn::Brightness(d) => s.control.step(now, d),
        Btn::Recenter => recenter(&mut r.desktop),
        Btn::Answer(id, yes) => theater::answer(r, id, yes),
        Btn::Exit if s.lobby.together() => s.show(now, Some(Panel::Leave)),
        Btn::Exit => {
            games::quit(r);
            theater::exit(r)
        }
        Btn::TakeOut => theater::take_out(r),
        Btn::Lobby(act) => lobby::click(r, act),
        Btn::Camera(act) => camera::click(&mut r.desktop, act),
        Btn::Dress(act) => dressing::click(&mut r.desktop, act),
        // Together they sit in a room.
        Btn::Scene(theater::Scene::Ambient(_)) if s.lobby.together() => {}
        // The host has the seats, and says whether this one is free.
        // Back into their own, the host need not be asked.
        Btn::Seat(seat) if s.lobby.guest() && seat != s.theater.seat() => s.lobby.link.sit(seat),
        Btn::Quit => s.quitting |= s.control.quit(now),
        Btn::Tab(_)
        | Btn::Side(_)
        | Btn::Scene(_)
        | Btn::TimeOfDay(_)
        | Btn::Seat(_)
        | Btn::Item(_)
        | Btn::Size(_)
        | Btn::Curve
        | Btn::Volume(_)
        | Btn::Lights
        | Btn::Glow => s.theater.click(now, b, head),
        Btn::Cinema => {
            if s.theater.cinema.unavailable.is_none() {
                s.send(Request::Cinema(!s.theater.cinema.active))
            }
        }
        Btn::Media(id, action) => s.send(Request::Media { id, action }),
        Btn::Call(action) => s.send(Request::Call(action)),
        Btn::Activity(part) => activity::press(s, now, part),
        Btn::Source(source) => now::press(s, source),
        Btn::Smileys | Btn::Capitals => {
            let mut style = s.dictation.style();
            let value = match b {
                Btn::Smileys => &mut style.smileys,
                _ => &mut style.capitals,
            };
            *value = !*value;
            s.dictation.restyle(style)
        }
        Btn::Pick(what) => share::pick(r, what),
        Btn::Decline => s.show(now, None),
        Btn::Unshare(id) => share::stop(s, id),
        Btn::Close(id) => r.command(Command::Close(id)),
        Btn::Swap(id) => theater::swap(r, id),
        Btn::Minimize(id) => {
            theater::put_away(r, &[id]);
        }
        Btn::PutAway => keyboard::put_away(&mut r.desktop),
        Btn::Grip | Btn::Surface(_) | Btn::Apart => {}
    }
}
/// The user has left the headset: what they would not want going on without
/// them stops. The apps carry on.
pub fn away(d: &mut Desktop) {
    voice::hush(d)
}
/// The time as the system's locale writes it, on a clock of 12 or 24 hours.
fn clock_time() -> String {
    static TWELVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let twelve = *TWELVE.get_or_init(|| {
        // Read apart from the process's own locale, which stays C.
        unsafe {
            let locale = libc::newlocale(libc::LC_TIME_MASK, c"".as_ptr(), std::ptr::null_mut());
            if locale.is_null() {
                return false;
            }
            let format = std::ffi::CStr::from_ptr(libc::nl_langinfo_l(libc::T_FMT, locale));
            let twelve = twelve_hours(&format.to_string_lossy());
            libc::freelocale(locale);
            twelve
        }
    });
    local_time(if twelve { "%-I:%M %p" } else { "%H:%M" })
}
/// Whether a locale's time format counts to 12.
fn twelve_hours(format: &str) -> bool {
    ["%r", "%I", "%l", "%-I"].iter().any(|v| format.contains(v))
}
/// Local time in a glib format.
fn local_time(format: &str) -> String {
    gdk_pixbuf::glib::DateTime::now_local()
        .and_then(|t| t.format(format))
        .map(|s| s.to_string())
        .unwrap_or_default()
}
/// Where the user's head is from the center point, or from where that is
/// going.
fn aside(d: &Desktop) -> [f32; 3] {
    let center = (d.shell.view.center.as_ref())
        .map_or(d.layout.center, |c| std::array::from_fn(|i| c[i].target()));
    (d.shell.head).map_or([0.; 3], |head| {
        std::array::from_fn(|i| head[i][3] - center[i])
    })
}
/// Face me: glide the world round to stand around the user: upright ahead
/// of a level gaze, and leaning back for one lying back until the place
/// windows open in is straight ahead of their eyes. What stands in it comes
/// along as it was arranged, and what would still be out of sight is
/// brought in front of them.
fn recenter(d: &mut Desktop) {
    let Some(to) = d.shell.head.and_then(crate::layout::Facing::toward) else {
        return;
    };
    let (now, l) = (d.now, &d.layout);
    let glide = |from: f32, to: f32| {
        let mut t = Tween::at(from);
        t.set(now, to, PANEL, Ease::InOut);
        t
    };
    let turn = |from: f32, to: f32| glide(from, from + wrap(to - from));
    d.shell.view.center = Some(std::array::from_fn(|i| glide(l.center[i], to.center[i])));
    d.shell.view.heading = Some(turn(l.heading, to.heading));
    // An upright desktop has no lean axis to turn: it takes the new one.
    let azimuth = if l.lean.tilt == 0. {
        Tween::at(to.lean.azimuth)
    } else {
        turn(l.lean.azimuth, to.lean.azimuth)
    };
    d.shell.view.lean = Some([azimuth, glide(l.lean.tilt, to.lean.tilt)]);
    d.shell.theater.face(now);
    d.layout.gather();
    grab::gather(&mut d.shell, now);
    porthole::face(d, to)
}
/// The same at once, for whoever sits down: the way they face is ahead from then
/// on, and all that stands round them turns as one. It leans as it did.
fn turn(d: &mut Desktop, to: crate::layout::Facing) {
    let (view, l) = (&mut d.shell.view, &mut d.layout);
    let by = wrap(to.heading - l.heading);
    (view.center, view.heading, view.lean) = (None, None, None);
    (l.center, l.heading) = (to.center, to.heading);
    l.lean.azimuth = wrap(l.lean.azimuth + by)
}
/// Face buttons and the stick, which act wherever the lasers point.
pub fn shortcuts(router: &Router, r: &mut Registry, sample: &Sample, clients: [Option<Client>; 2]) {
    let pressed = |action: crate::registry::Action| {
        sample.buttons[action as usize] && !router.buttons[action as usize]
    };
    // Y, held: face me. It acts once per hold. A tap sits down or stands up.
    let now = r.desktop.now;
    let view = &mut r.desktop.shell.view;
    let mut tapped = false;
    if pressed(crate::registry::Action::Face) {
        view.facing = Some(now)
    } else if !sample.buttons[crate::registry::Action::Face as usize] {
        tapped = view.facing.take().is_some()
    }
    if tapped && r.desktop.shell.theater.roams() {
        theater::sit_or_stand(r)
    }
    let view = &mut r.desktop.shell.view;
    if view.facing.is_some_and(|since| now - since >= FACE_HOLD) {
        view.facing = None;
        click(r, Btn::Recenter);
        if let Some(ray) = sample.poses[0] {
            r.desktop.cues.push((Cue::Press, 0, ray))
        }
    }
    // A jumps where there is nothing to dictate into.
    let s = &mut r.desktop.shell;
    let jumps = s.theater.roams() && !voice::listens(s);
    if pressed(crate::registry::Action::Voice) && jumps {
        let stands = r.desktop.layout.stands();
        s.theater.jump(now, s.head, stands)
    } else if pressed(crate::registry::Action::Voice) {
        click(r, Btn::Voice);
        if let Some(ray) = sample.poses[1] {
            r.desktop.cues.push((Cue::Press, 1, ray))
        }
    }
    // A B press that cancels a screenshot's countdown does not open the
    // radial menu. While the radial menu is open the stick points at its
    // wedges.
    let radial = !screenshot::input(router, &mut r.desktop, sample)
        && radial::input(router, r, sample, clients);
    let d = &mut r.desktop;
    let s = &mut d.shell;
    let [x, y] = sample.scroll;
    if x.abs() < PUSH[1] {
        s.view.latched = false
    } else if radial {
        s.view.latched = true
    }
    // While the launcher is open, up and down turn its pages or scroll its
    // games, and left and right move along those instead of turning the
    // world.
    let games = s.open == Some(Panel::Launcher) && s.launcher.tab == launcher::Tab::Games;
    if games {
        let push = match radial {
            true => [0., 0.],
            false if y.abs() > x.abs() => [0., y],
            false => [x, 0.],
        };
        s.launcher.games.stick(d.now, push);
        s.view.latched |= x.abs() >= PUSH[1]
    }
    if s.open == Some(Panel::Launcher) && !games && y.abs() > x.abs() {
        s.launcher.stick(d.now, y)
    } else {
        s.launcher.stick(d.now, 0.)
    }
    // In the Dressing Room they scroll what there is to wear, and turn who
    // wears it.
    if s.open == Some(Panel::Dressing) {
        let push = if radial { [0., 0.] } else { [x, y] };
        s.dressing.stick(d.now, push);
        s.view.latched |= x.abs() >= PUSH[1]
    }
    let up = s.open == Some(Panel::Activity) && !radial && y.abs() > x.abs();
    s.activity.stick(d.now, if up { y } else { 0. });
    // A scroll that drifts sideways is not a turn. What is held stays with
    // the hand while the world turns under it, which is how it is put to
    // the side facing the user.
    let begins = x.abs() > PUSH[0] && x.abs() > y.abs();
    let turns = x.abs() > PUSH[1] && !s.view.latched && (begins || s.view.turns != 0.);
    let far = ((x.abs() - PUSH[1]) / (1. - PUSH[1])).clamp(0., 1.);
    s.view.turns = if turns {
        x.signum() * far.powf(1.5)
    } else {
        0.
    };
    if pressed(crate::registry::Action::Taskbar) && s.theater.active() {
        if let Some(ray) = sample.poses[0] {
            d.cues.push((Cue::Press, 0, ray))
        }
        if s.theater.menu {
            s.theater.menu = false;
            s.show(d.now, None)
        } else {
            theater::call(d)
        }
    }
}
/// Pointer input on shell surfaces. Returns whether the shell consumed it.
pub fn route(
    router: &Router,
    r: &mut Registry,
    sample: &Sample,
    clients: [Option<Client>; 2],
) -> bool {
    let d = &mut r.desktop;
    let now = d.now;
    // Whatever is in the hand takes the pointer until it is let go.
    if d.shell.radial.engaged
        || pins::carry(d, sample)
        || grab::hold(d, sample)
        || porthole::sizing(d, sample)
    {
        return true;
    }
    if launcher::swipe(r, sample) {
        return true;
    }
    let d = &mut r.desktop;
    porthole::near(d, sample, clients);
    let s = &mut d.shell;
    if s.pressed {
        s.pressed = sample.buttons[0];
        let down = s.pressed;
        voice::hold(r, down);
        return true;
    }
    let grip = (0..2).find(|&i| sample.grips[i] && !router.grips[i]);
    let hand = grip.unwrap_or(router.hand());
    let Some(ray) = sample.poses[hand] else {
        return false;
    };
    // The first thing the laser meets has the pointer, whatever is behind.
    let touch = crate::ui::touch(&d.frame, ray)
        .filter(|t| t.distance < reach(clients, hand))
        .map(|t| {
            (
                t.action,
                (t.spec.pose, t.distance),
                grab::Handle::of(&t.spec.key),
            )
        });
    let hit = match touch {
        Some((Some(Action::Shell(b)), at, handle)) => Some((b, at, handle)),
        // A window's controls, which are not the shell's.
        Some((Some(Action::Chrome(..)), ..)) => return false,
        // A surface with nothing to press there: it stops the laser, and
        // what is behind it is not pressed through it.
        Some((None, ..)) => return true,
        None => None,
    };
    let down = sample.buttons[0] && !router.buttons[0];
    d.highlights.hover = hit.map(|h| h.0).filter(|b| b.lights()).map(Lit::Shell);
    let Some((b, (pose, length), handle)) = hit else {
        // A press beside a panel closes it, and does no more.
        if down && s.open.is_some() {
            s.show(now, None);
            s.pressed = true;
            return true;
        }
        return false;
    };
    if grip.is_some() {
        // A grip lifts an app icon, and otherwise moves what it is on.
        if !pins::lift(d, b, hand, ray)
            && let Some(handle) = handle
        {
            grab::take(d, handle, hand, ray, length)
        }
    } else if down {
        if b.lights() {
            d.cues.push((Cue::Press, hand, pose))
        }
        // On the launcher's grid a press may become a swipe, so its app or
        // game takes it when the trigger comes up without moving.
        let grid = matches!(
            b,
            Btn::App(_) | Btn::Game(_) | Btn::Surface(Panel::Launcher)
        );
        let target = (b != Btn::Surface(Panel::Launcher)).then_some(b);
        if !(grid && launcher::press(d, hand, ray, target)) {
            if b == Btn::Porthole(porthole::Part::Corner) {
                porthole::resize(d, hand, ray)
            } else {
                d.shell.pressed = true;
            }
            click(r, b)
        }
    }
    true
}
/// Fill the launcher with stand-in apps, for a test's pictures.
#[cfg(test)]
pub fn stock(d: &mut Desktop, count: usize) {
    d.shell.launcher.apps = tests::apps(count)
}
/// The companion says this Steam game is being played.
#[cfg(test)]
pub fn playing(d: &mut Desktop, id: u32) {
    let phase = services::Phase::Running;
    let progress = services::Progress {
        id,
        phase,
        ..Default::default()
    };
    games::progress(&mut d.shell, d.now, progress)
}
#[cfg(test)]
mod tests {
    #[test]
    fn the_clock_counts_as_the_locale_does() {
        assert!(twelve_hours("%r") && twelve_hours("%I:%M:%S %p"));
        assert!(!twelve_hours("%T") && !twelve_hours("%H:%M:%S"));
        assert!((4..=8).contains(&clock_time().len()), "{}", clock_time());
    }
    use super::*;
    use services::Notice;
    pub fn apps(count: usize) -> Vec<services::App> {
        (0..count)
            .map(|i| services::App {
                id: format!("{i}.desktop"),
                name: format!("App {i}"),
                icon: "folder".into(),
                ..Default::default()
            })
            .collect()
    }
    fn notice() -> Notice {
        Notice {
            app: "Messages".into(),
            message: "Testing the inbox".into(),
            time: "12:30".into(),
            ..Default::default()
        }
    }
    #[test]
    fn transitions_reverse_and_dismiss() {
        let mut d = Desktop::default();
        d.shell.show(0., Some(Panel::Launcher));
        let a = d.shell.progress(0.08, Panel::Launcher);
        assert!(a > 0. && a < 1.);
        d.shell.show(0.08, Some(Panel::Keyboard));
        assert_eq!(d.shell.progress(0.08, Panel::Launcher), a);
        assert_eq!(d.shell.progress(1., Panel::Launcher), 0.);
        assert_eq!(d.shell.progress(1., Panel::Keyboard), 1.);
        d.shell.notifications.push(notice(), 1., false);
        d.shell.show(1., None);
        d.now = 1.2;
        assert!(notifications::toast(&d).is_some());
        d.now = 6.;
        assert!(notifications::toast(&d).is_none());
        assert!(d.shell.notifications.unread);
        d.shell.show(6., Some(Panel::Notifications));
        assert!(!d.shell.notifications.unread);
    }
    #[test]
    fn environment_and_keys_are_scoped() {
        let mut r = Registry::default();
        click(
            &mut r,
            Btn::Scene(theater::Scene::Ambient(Environment::Black)),
        );
        assert_eq!(r.desktop.environment, Environment::Sclimmer);
        click(&mut r, Btn::Open(Panel::Launcher));
        click(&mut r, Btn::Search);
        click(&mut r, Btn::Key('a'));
        assert!(r.commands.is_empty());
        assert_eq!(r.desktop.shell.launcher.query, "a");
        click(&mut r, Btn::Open(Panel::Keyboard));
        click(&mut r, Btn::Key('A'));
        let codes: Vec<_> = r
            .commands
            .into_iter()
            .map(|v| match v {
                Command::Key(k, on, _) => (k, on),
                _ => panic!(),
            })
            .collect();
        assert_eq!(codes, [(42, true), (30, true), (30, false), (42, false)])
    }
    #[test]
    fn dictation_types_and_captions() {
        use crate::dictation::Message;
        let mut r = Registry::default();
        update(&mut r, 0);
        let session = &mut r.desktop.shell.dictation.session;
        session.phase = crate::dictation::Phase::Listening;
        session.handle(Message::Final {
            text: "Hi yo".into(),
        });
        update(&mut r, 16);
        update(&mut r, 400);
        let keys: Vec<_> = std::mem::take(&mut r.commands)
            .into_iter()
            .filter_map(|c| match c {
                Command::Key(k, true, _) => Some(k),
                _ => None,
            })
            .collect();
        // Shift, h, i, space, y, o.
        assert_eq!(keys, [42, 35, 23, keyboard::SPACE, 21, 24]);
        assert!(voice::caption(&r.desktop).is_some());
        // In theater it is there too, and gives way to a panel.
        r.desktop.shell.theater.begin(0.4, 1);
        r.desktop.shell.theater.menu = true;
        update(&mut r, 800);
        assert!(voice::caption(&r.desktop).is_some());
        click(&mut r, Btn::Open(Panel::Theater));
        for time in [810, 1100] {
            update(&mut r, time)
        }
        assert!(voice::caption(&r.desktop).is_none());
        click(&mut r, Btn::Open(Panel::Theater));
        r.desktop.shell.theater = Default::default();
        // A failure turns it off and is told as a notice.
        r.desktop.shell.dictation.session.phase = Default::default();
        voice::toggle(&mut r.desktop);
        update(&mut r, 1200);
        update(&mut r, 1700);
        assert!(voice::caption(&r.desktop).is_none());
        assert!(notifications::toast(&r.desktop).is_some())
    }
    /// A surface in the frame, by its key.
    fn surface(r: &Registry, key: &str) -> (Matrix, [f32; 2]) {
        let spec = r.desktop.frame.iter().find(|s| s.key == key);
        spec.map(|s| (s.pose, s.size)).expect(key)
    }
    fn apart(a: Matrix, b: Matrix) -> f32 {
        let (a, b) = (Pose(a).origin(), Pose(b).origin());
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
    }
    #[test]
    fn the_taskbar_is_dragged_from_anywhere_bare_and_takes_only_its_panels() {
        let mut r = Registry::default();
        let mut router = Router::default();
        click(&mut r, Btn::Open(Panel::Control));
        let mut time = 0;
        frames(&mut r, &mut router, &Sample::default(), &mut time, 14);
        let world = r.desktop.layout.frame();
        let (bar, [w, h]) = surface(&r, "taskbar");
        // Bare glass left of the tools, the gap beside the launcher, the
        // very edge, the clock, and anywhere on an open panel.
        let (panel, _) = surface(&r, "control");
        for (from, x, y) in [
            (bar, -0.12, 0.),
            (bar, 69. / (w / UNIT) - 0.5, 0.3),
            (bar, 0.2, 0.49),
            (bar, 0.43, 0.),
            (panel, 0.1, 0.2),
        ] {
            let (bar, _) = surface(&r, "taskbar");
            let (panel, size) = surface(&r, "control");
            let on = if from == panel { size } else { [w, h] };
            let from = if on == size { panel } else { bar };
            let at = Pose(from).translate_local(x * on[0], y * on[1], 0.3);
            let mut sample = Sample {
                poses: [Some(at), None],
                grips: [true, false],
                ..Default::default()
            };
            frames(&mut r, &mut router, &sample, &mut time, 1);
            assert_eq!(r.desktop.cues.last().unwrap().0, Cue::Pickup, "{x} {y}");
            // The hand goes right and up: so does the taskbar, one to one,
            // and hardly turns for so little.
            let moved = Pose(at).translate_local(0.02, 0.02, 0.);
            let by: [f32; 3] = std::array::from_fn(|i| moved[i][3] - at[i][3]);
            sample.poses[0] = Some(moved);
            frames(&mut r, &mut router, &sample, &mut time, 12);
            for (was, key) in [(bar, "taskbar"), (panel, "control")] {
                let (is, _) = surface(&r, key);
                for i in 0..3 {
                    assert!((is[i][3] - was[i][3] - by[i]).abs() < 0.01, "{key} {is:?}");
                    assert!((0..3).all(|k| (is[i][k] - was[i][k]).abs() < 0.02));
                }
            }
            sample.grips[0] = false;
            frames(&mut r, &mut router, &sample, &mut time, 1);
            assert_eq!(r.desktop.cues.last().unwrap().0, Cue::Place);
            frames(&mut r, &mut router, &sample, &mut time, 14);
        }
        // The world, and the windows that stand in it, stayed put.
        assert_eq!(r.desktop.layout.frame(), world);
        // A trigger on bare glass still does nothing.
        let (bar, [w, _]) = surface(&r, "taskbar");
        let at = Pose(bar).translate_local(-0.12 * w, 0., 0.3);
        let mut sample = Sample {
            poses: [None, Some(at)],
            ..Default::default()
        };
        sample.buttons[0] = true;
        frames(&mut r, &mut router, &sample, &mut time, 2);
        assert_eq!(r.desktop.shell.open, Some(Panel::Control));
        assert!(apart(surface(&r, "taskbar").0, bar) < 1e-5);
    }
    #[test]
    fn the_taskbar_goes_anywhere_and_face_me_finds_it() {
        let mut r = Registry::default();
        let mut router = Router::default();
        let mut time = 0;
        frames(&mut r, &mut router, &Sample::default(), &mut time, 14);
        let [x, y, z] = r.desktop.layout.center;
        r.desktop.shell.head = Some([[1., 0., 0., x], [0., 1., 0., y], [0., 0., 1., z]]);
        let (home, [w, _]) = surface(&r, "taskbar");
        let grab = |r: &Registry| {
            let (bar, _) = surface(r, "taskbar");
            Pose(bar).translate_local(-0.12 * w, 0., 0.3)
        };
        // Carry it by turning the hand, pushed away with the stick.
        let mut drag = |r: &mut Registry, turn: f32, push: f32| {
            let from = grab(r);
            let mut sample = Sample {
                poses: [Some(from), None],
                grips: [true, false],
                ..Default::default()
            };
            frames(r, &mut router, &sample, &mut time, 1);
            sample.scroll[1] = push;
            sample.poses[0] = Some(Pose(from).about(Pose(from).origin(), [0., 1., 0.], turn));
            frames(r, &mut router, &sample, &mut time, 12);
            sample.grips[0] = false;
            sample.scroll[1] = 0.;
            frames(r, &mut router, &sample, &mut time, 14);
            click(r, Btn::Recenter);
            let left = surface(r, "taskbar").0;
            frames(r, &mut router, &Sample::default(), &mut time, 14);
            left
        };
        // A little to the left: that is where he wants it.
        let left = drag(&mut r, 0.4, 0.);
        assert!(apart(left, home) > 0.1);
        assert!(apart(surface(&r, "taskbar").0, left) < 1e-4);
        // Far round to the side, or across the room, it comes home.
        for (turn, push) in [(1.5, 0.), (0., -1.), (0., -1.), (0., -1.)] {
            for _ in 0..3 {
                drag(&mut r, turn, push);
            }
            let at = Pose(surface(&r, "taskbar").0).origin();
            let out: f32 = [at[0] - x, at[1] - y, at[2] - z]
                .map(|v| v * v)
                .iter()
                .sum();
            assert!(out.sqrt() < 2.1, "{at:?}");
            let way = |p: [f32; 3]| [p[0] - x, p[1] - y, p[2] - z];
            let (p, q) = (way(at), way(Pose(home).origin()));
            let len = |v| crate::geom::dot(v, v).sqrt();
            let off = (crate::geom::dot(p, q) / (len(p) * len(q))).min(1.).acos();
            assert!(off < grab::ASTRAY + 0.01, "{off}");
        }
    }
    #[test]
    fn the_radial_menu_opens_a_keyboard_that_moves_by_itself() {
        let mut r = Registry::default();
        let mut router = Router::default();
        let mut time = 0;
        frames(&mut r, &mut router, &Sample::default(), &mut time, 14);
        let (bar, _) = surface(&r, "taskbar");
        // Lying back, facing left of the way the world does.
        let (s, c) = 50f32.to_radians().sin_cos();
        let lying = [[0., s, c, 0.3], [0., c, -s, 0.6], [-1., 0., 0., 0.1]];
        r.desktop.shell.head = Some(lying);
        keyboard::toggle_apart(&mut r.desktop);
        frames(&mut r, &mut router, &Sample::default(), &mut time, 14);
        // In front of the eyes and below the gaze, within reach.
        let (keys, _) = surface(&r, keyboard::APART);
        let seen = Pose(keys).within(lying);
        assert!(seen[0][3].abs() < 1e-3, "{seen:?}");
        assert!((-0.9..-0.4).contains(&seen[1][3]), "{seen:?}");
        assert!((-0.8..-0.2).contains(&seen[2][3]), "{seen:?}");
        assert!(seen[2][2] > 0.3, "it faces them");
        // It types like the other, and the taskbar's own is not open.
        assert_eq!(r.desktop.shell.open, None);
        // A grip between its keys, or on one, moves it and nothing else.
        for (x, y) in [(0., 0.186), (0.02, 0.)] {
            let (keys, _) = surface(&r, keyboard::APART);
            let from = Pose(keys).translate_local(x, y, 0.3);
            let mut sample = Sample {
                poses: [Some(from), None],
                grips: [true, false],
                ..Default::default()
            };
            frames(&mut r, &mut router, &sample, &mut time, 1);
            sample.poses[0] = Some(Pose(from).translate_local(0.04, 0.03, 0.));
            frames(&mut r, &mut router, &sample, &mut time, 12);
            let (held, _) = surface(&r, keyboard::APART);
            assert!((apart(keys, held) - 0.05).abs() < 0.01);
            assert!(Pose(keys).turn_to(held).1 < 0.05);
            sample.grips[0] = false;
            frames(&mut r, &mut router, &sample, &mut time, 14);
            let (after, _) = surface(&r, keyboard::APART);
            assert!(Pose(after).within(lying)[2][2] > 0.3, "it faces them");
        }
        assert!(apart(surface(&r, "taskbar").0, bar) < 1e-5);
        // The taskbar's opens as well, and has nothing to do with it.
        click(&mut r, Btn::Open(Panel::Keyboard));
        frames(&mut r, &mut router, &Sample::default(), &mut time, 14);
        assert!(apart(surface(&r, "keyboard").0, surface(&r, keyboard::APART).0) > 0.1);
        // It is put away from the menu again, or with its own button.
        keyboard::toggle_apart(&mut r.desktop);
        frames(&mut r, &mut router, &Sample::default(), &mut time, 14);
        assert!(r.desktop.frame.iter().all(|s| s.key != keyboard::APART));
        keyboard::toggle_apart(&mut r.desktop);
        click(&mut r, Btn::PutAway);
        assert!(!r.desktop.shell.keyboard.apart.open());
    }
    #[test]
    fn a_grip_pins_reorders_and_unpins() {
        let mut r = Registry::default();
        let mut router = Router::default();
        r.desktop.shell.launcher.apps = apps(3);
        let mut time = 0;
        // A second of frames, with the grip at `ray` held or not.
        let mut hold = |r: &mut Registry, ray: Matrix, grip: bool| {
            let sample = Sample {
                poses: [Some(ray), None],
                grips: [grip, false],
                ..Default::default()
            };
            for _ in 0..10 {
                time += 100;
                update(r, time);
                prepare(r);
                router.deliver(r, &sample, time, [None; 2]);
            }
        };
        let pinned = |r: &Registry| -> Vec<String> {
            let entries = r.desktop.shell.pins.entries.iter();
            entries
                .filter(|e| e.pinned)
                .map(|e| e.key.clone())
                .collect()
        };
        let at = |m: Matrix| Pose(m).translate_local(0., 0., 0.3);
        click(&mut r, Btn::Open(Panel::Launcher));
        let far = at(Pose(taskbar::pose(&r.desktop)).translate_local(0., 1.5, 0.));
        hold(&mut r, far, false);
        // From the launcher onto the empty taskbar.
        let icon = at(launcher::home(&r.desktop, 1).unwrap());
        hold(&mut r, icon, true);
        assert_eq!(r.desktop.cues.last().unwrap().0, Cue::Pickup);
        assert_eq!(r.desktop.shell.pins.lifted(), Some("1.desktop"));
        assert!(r.desktop.frame.iter().any(|p| p.key == "carried"));
        let bar = taskbar::aim(&r.desktop, 1, 0.);
        hold(&mut r, bar, true);
        // It stays as wide as what an empty one says until the icon is there.
        let wide = |r: &Registry| r.desktop.shell.pins.span.value(r.desktop.now);
        assert_eq!(wide(&r), taskbar::strip(0, true));
        hold(&mut r, bar, false);
        assert_eq!(wide(&r), taskbar::PITCH);
        assert_eq!(r.desktop.cues.last().unwrap().0, Cue::Place);
        assert_eq!(pinned(&r), ["1.desktop"]);
        assert!(r.desktop.frame.iter().all(|p| p.key != "carried"));
        // Let go anywhere else and it goes home.
        let icon = at(launcher::home(&r.desktop, 2).unwrap());
        hold(&mut r, icon, true);
        hold(&mut r, far, true);
        hold(&mut r, far, false);
        assert_eq!(pinned(&r), ["1.desktop"]);
        // A second one, dropped after the first.
        hold(&mut r, icon, true);
        let slot = taskbar::aim(&r.desktop, 2, 1.);
        hold(&mut r, slot, true);
        let slot = taskbar::aim(&r.desktop, 2, 1.);
        hold(&mut r, slot, false);
        assert_eq!(pinned(&r), ["1.desktop", "2.desktop"]);
        // Slide the first past the second.
        let slot = taskbar::aim(&r.desktop, 2, 0.);
        hold(&mut r, slot, true);
        assert_eq!(r.desktop.shell.pins.lifted(), None);
        let slot = taskbar::aim(&r.desktop, 2, 1.);
        hold(&mut r, slot, true);
        let slot = taskbar::aim(&r.desktop, 2, 1.);
        hold(&mut r, slot, false);
        assert_eq!(pinned(&r), ["2.desktop", "1.desktop"]);
        // Drag one off the bar.
        let slot = taskbar::aim(&r.desktop, 2, 0.);
        hold(&mut r, slot, true);
        hold(&mut r, far, true);
        hold(&mut r, far, false);
        assert_eq!(pinned(&r), ["1.desktop"]);
        // A trigger click still just opens it.
        assert!(r.desktop.shell.pins.entries[0].windows.is_empty());
        click(&mut r, Btn::Entry(0));
        assert_eq!(pinned(&r), ["1.desktop"])
    }
    /// Frames of `sample`, `count` of them 50 ms apart.
    fn frames(r: &mut Registry, router: &mut Router, sample: &Sample, time: &mut u32, count: u32) {
        for _ in 0..count {
            *time += 50;
            update(r, *time);
            prepare(r);
            router.deliver(r, sample, *time, [None; 2]);
        }
    }
    #[test]
    fn taskbar_clicks_launch_focus_and_minimize() {
        use taskbar::Press;
        let entry = |windows: &[Id]| pins::Entry {
            key: "chat.desktop".into(),
            icon: String::new(),
            app: true,
            windows: windows.to_vec(),
            pinned: true,
        };
        let none = |_| false;
        assert_eq!(Press::of(&entry(&[]), None, none), Some(Press::Launch));
        assert_eq!(
            Press::of(&entry(&[3]), None, none),
            Some(Press::Show(vec![3]))
        );
        assert_eq!(
            Press::of(&entry(&[3]), Some(4), none),
            Some(Press::Show(vec![3]))
        );
        assert_eq!(
            Press::of(&entry(&[3, 5]), Some(5), none),
            Some(Press::Minimize(vec![3, 5]))
        );
        // Minimized, they come back even though one still has focus, and a
        // window coming back is the one focused.
        assert_eq!(
            Press::of(&entry(&[3]), Some(3), |_| true),
            Some(Press::Show(vec![3]))
        );
        assert_eq!(
            Press::of(&entry(&[3, 5]), None, |id| id == 5),
            Some(Press::Show(vec![5, 3]))
        );
        let window = pins::Entry {
            app: false,
            ..entry(&[])
        };
        assert_eq!(Press::of(&window, None, none), None);
        // A launch from the taskbar is watched for its window.
        let mut r = Registry::default();
        r.desktop.shell.launcher.apps = apps(1);
        r.desktop.shell.pins.place("0.desktop", 0);
        update(&mut r, 0);
        click(&mut r, Btn::Entry(0));
        assert_eq!(r.desktop.shell.elsewhere.watching(), ["0.desktop"]);
    }
    #[test]
    fn launcher_pages_slide_up_and_down_under_a_trigger_drag() {
        let mut r = Registry::default();
        let mut router = Router::default();
        r.desktop.shell.launcher.apps = apps(45);
        click(&mut r, Btn::Open(Panel::Launcher));
        let mut time = 0;
        frames(&mut r, &mut router, &Sample::default(), &mut time, 12);
        let on = |r: &Registry, app| {
            Pose(launcher::home(&r.desktop, app).unwrap()).translate_local(0., 0., 0.3)
        };
        let ray = on(&r, 7);
        let mut sample = Sample {
            poses: [None, Some(ray)],
            ..Default::default()
        };
        sample.buttons[0] = true;
        frames(&mut r, &mut router, &sample, &mut time, 1);
        assert_eq!(r.desktop.cues.last().unwrap().0, Cue::Press);
        // Drag up by a third of a page: the pages follow the hand.
        sample.poses[1] = Some(Pose(ray).translate_local(0., 0.16, 0.));
        frames(&mut r, &mut router, &sample, &mut time, 2);
        let slide = r.desktop.shell.launcher.position(r.desktop.now);
        assert!(slide > 0.2 && slide < 0.5, "{slide}");
        assert!(launcher::home(&r.desktop, 7).is_some(), "still in view");
        sample.buttons[0] = false;
        frames(&mut r, &mut router, &sample, &mut time, 1);
        assert_eq!(r.desktop.shell.launcher.page(), 1);
        // Nothing was launched by the drag, and the slide settles.
        assert!(r.desktop.shell.elsewhere.watching().is_empty());
        frames(&mut r, &mut router, &sample, &mut time, 10);
        assert_eq!(r.desktop.shell.launcher.position(r.desktop.now), 1.);
        // A press that stays put, give or take a shaky hand, opens the app
        // on the page now in view.
        let ray = on(&r, 22);
        sample.poses[1] = Some(ray);
        sample.buttons[0] = true;
        frames(&mut r, &mut router, &sample, &mut time, 1);
        sample.poses[1] = Some(Pose(ray).translate_local(0.008, -0.008, 0.));
        frames(&mut r, &mut router, &sample, &mut time, 1);
        sample.buttons[0] = false;
        frames(&mut r, &mut router, &sample, &mut time, 1);
        assert_eq!(r.desktop.shell.elsewhere.watching(), ["22.desktop"]);
        assert_eq!(r.desktop.shell.open, None);
    }
    #[test]
    fn an_open_panel_has_the_pointer_to_itself() {
        let mut s = Shell::default();
        assert!(!s.holds());
        for p in Panel::ALL {
            s.show(0., Some(p));
            assert_eq!(s.holds(), p != Panel::Keyboard, "{}", p.key())
        }
        s.show(0., None);
        // In theater an app is used with the taskbar there.
        s.theater.begin(0., 1);
        s.theater.menu = true;
        assert!(!s.holds())
    }
    #[test]
    fn rearm_turn_and_separate_face_buttons() {
        use crate::registry::Action;
        let mut r = Registry::default();
        let mut router = Router::default();
        let (mut sample, mut time) = (Sample::default(), 0);
        sample.scroll[0] = 1.;
        sample.buttons[Action::Voice as usize] = true;
        sample.buttons[Action::Radial as usize] = true;
        router.deliver(&mut r, &sample, 0, [None; 2]);
        // A is dictation, which says so when it cannot run.
        assert!(r.desktop.shell.dictation.session.problem.take().is_some());
        assert!(!r.desktop.shell.theater.menu);
        // It turns for as long as the stick is held, and no longer.
        let mut run = |r: &mut Registry, router: &mut Router, sample: &Sample, frames| {
            for _ in 0..frames {
                time += 10;
                router.deliver(r, sample, time, [None; 2]);
                update(r, time)
            }
            r.desktop.layout.heading
        };
        let one = run(&mut r, &mut router, &sample, 50);
        let two = run(&mut r, &mut router, &sample, 50);
        assert!(one < -0.5, "{one}");
        assert!((two - one + TURNS * 0.5).abs() < 0.02, "{one} {two}");
        // Holding A does not toggle again.
        assert!(r.desktop.shell.dictation.session.problem.is_none());
        sample.scroll[0] = 0.;
        let rest = run(&mut r, &mut router, &sample, 100);
        assert!((rest - two).abs() < 0.3);
        assert_eq!(run(&mut r, &mut router, &sample, 10), rest);
        let now = r.desktop.now;
        r.desktop.shell.theater.begin(now, 123);
        sample.scroll[0] = -1.;
        sample.buttons[Action::Taskbar as usize] = true;
        assert!(run(&mut r, &mut router, &sample, 20) > rest + 0.2);
        assert!(r.desktop.shell.theater.menu);
        // Scrolling with a little sideways drift does not turn.
        sample.scroll = [0., 0.];
        let rest = run(&mut r, &mut router, &sample, 100);
        sample.scroll = [0.75, 0.9];
        assert_eq!(run(&mut r, &mut router, &sample, 20), rest)
    }
    #[test]
    fn the_stick_picks_games_and_does_not_turn_the_world() {
        let mut r = Registry::default();
        let mut router = Router::default();
        r.desktop
            .shell
            .launcher
            .games
            .list(games::stand_ins(4), vec![]);
        click(&mut r, Btn::Open(Panel::Launcher));
        click(&mut r, Btn::Launcher(launcher::Tab::Games));
        let mut time = 0;
        let mut sample = Sample::default();
        sample.scroll[0] = 1.;
        frames(&mut r, &mut router, &sample, &mut time, 1);
        assert_eq!(r.desktop.shell.launcher.games.chosen(), 1);
        // Closing the launcher with the stick still held turns nothing.
        click(&mut r, Btn::Open(Panel::Launcher));
        frames(&mut r, &mut router, &sample, &mut time, 5);
        assert_eq!(r.desktop.layout.heading, 0.);
    }
    #[test]
    fn recenter_glides_to_the_head() {
        let mut r = Registry::default();
        update(&mut r, 0);
        r.desktop.shell.head = Some([[1., 0., 0., 2.], [0., 1., 0., 1.7], [0., 0., 1., 1.]]);
        click(&mut r, Btn::Recenter);
        update(&mut r, 250);
        let x = r.desktop.layout.center[0];
        assert!(x > 0. && x < 2.);
        update(&mut r, 600);
        assert_eq!(r.desktop.layout.center, [2., 1.7, 1.]);
    }
    #[test]
    fn holding_face_leans_the_desktop_back_and_stands_it_up_again() {
        use crate::registry::Action;
        let mut r = Registry::default();
        let mut router = Router::default();
        let mut time = 0;
        // Frames for `seconds` with the face button held or not.
        let mut run = |r: &mut Registry, held: bool, seconds: f32| {
            let mut sample = Sample::default();
            sample.buttons[Action::Face as usize] = held;
            for _ in 0..(seconds * 50.) as u32 {
                time += 20;
                update(r, time);
                router.deliver(r, &sample, time, [None; 2]);
            }
        };
        // Lying back: looking 60° up from a pillow.
        let (s, c) = 60f32.to_radians().sin_cos();
        let lying = [[1., 0., 0., 0.3], [0., c, -s, 0.6], [0., s, c, 0.1]];
        r.desktop.shell.head = Some(lying);
        // A tap does nothing.
        run(&mut r, true, 0.3);
        run(&mut r, false, 0.1);
        assert!(r.desktop.shell.view.lean.is_none());
        assert_eq!(r.desktop.layout.lean.tilt, 0.);
        run(&mut r, true, 0.6);
        let tilt = r.desktop.layout.lean.tilt;
        assert!(tilt > 0. && tilt < 1., "easing, at {tilt}");
        // Still holding: it acts once, and lands with the place windows
        // open in on the gaze: leaning that much farther than the head.
        run(&mut r, true, 1.);
        let l = &r.desktop.layout;
        let lean = 60f32.to_radians() - crate::layout::HOME_RISE;
        assert!((l.lean.tilt - lean).abs() < 1e-5 && lean > 1.2);
        assert_eq!(l.center, [0.3, 0.6, 0.1]);
        assert!(r.desktop.shell.view.lean.is_none());
        let front = crate::layout::around(0., crate::layout::HOME_RISE, crate::layout::HOME);
        let window = Pose(l.room(front)).within(lying);
        assert!(window[0][3].abs() < 1e-4 && window[1][3].abs() < 1e-4);
        // The taskbar comes along, a little below the gaze as the head
        // sees it, and nearer than the windows.
        let bar = Pose(taskbar::pose(&r.desktop)).within(lying);
        let below = (-bar[1][3]).atan2(-bar[2][3]);
        assert!(
            (0.4..0.6).contains(&below) && bar[0][3].abs() < 1e-4,
            "{bar:?}"
        );
        assert!(bar[2][3] < -0.5 && bar[2][3] > window[2][3]);
        // Sitting up and holding again stands everything upright.
        r.desktop.shell.head = Some([[1., 0., 0., 0.], [0., 1., 0., 1.5], [0., 0., 1., 0.]]);
        run(&mut r, false, 0.1);
        run(&mut r, true, 1.2);
        assert_eq!(r.desktop.layout.lean.tilt, 0.);
        assert_eq!(r.desktop.layout.center, [0., 1.5, 0.]);
        // The Recenter tile is the same thing.
        r.desktop.shell.head = Some(lying);
        click(&mut r, Btn::Recenter);
        run(&mut r, false, 0.6);
        assert!((r.desktop.layout.lean.tilt - lean).abs() < 1e-5);
    }
    #[test]
    #[ignore = "Vulkan"]
    fn hover_takes_the_shape_it_lights() -> Result<()> {
        let mut r = Registry::default();
        let gpu = Gpu::new()?;
        let mut renderer = Renderer::default();
        let mut sky = Texture::new(&gpu, [64, 32])?;
        sky.environment(Environment::Sclimmer, 0., false)?;
        let bg = Backdrop {
            sky: &sky,
            windows: Default::default(),
            generation: 1,
        };
        r.desktop.shell.launcher.apps = apps(3);
        r.desktop.shell.pins.place("1.desktop", 0);
        let moving = Notice {
            id: 1 << 40,
            app: "Discord".into(),
            icon: "discord".into(),
            message: "Discord is open on your desktop".into(),
            note: "Closes it on your desktop".into(),
            action: Some(Btn::MoveHere(1 << 40)),
            ..Default::default()
        };
        r.desktop.shell.notifications.push(moving, 0., true);
        for (time, lit, panel, key) in [
            (1000, Btn::Open(Panel::Launcher), None, "taskbar"),
            (2000, Btn::Entry(0), None, "taskbar"),
            (3000, Btn::Key('g'), Some(Panel::Keyboard), "keyboard"),
            (
                4000,
                Btn::Desktop(Environment::Black),
                Some(Panel::Control),
                "control",
            ),
            (5000, Btn::Page(0), Some(Panel::Launcher), "launcher"),
            (
                6000,
                Btn::MoveHere(1 << 40),
                Some(Panel::Notifications),
                "notifications",
            ),
        ] {
            r.desktop.shell.show(r.desktop.now, panel);
            r.desktop.shell.control.page = control::Page::Environment;
            r.desktop.highlights.hover = Some(Lit::Shell(lit));
            update(&mut r, time - 900);
            update(&mut r, time);
            prepare(&mut r);
            let spec = r.desktop.frame.iter().find(|s| s.key == key).unwrap();
            let Material::Glass(Some(light)) = spec.material else {
                panic!("{lit:?} is not lit")
            };
            assert!(light.radius > 0., "{lit:?} is square");
            renderer.render(&r, &gpu, &bg)?;
            let surface = renderer.0.get_mut(key).unwrap();
            let data = surface.texture.pixels()?;
            crate::ui::dump(&format!("hover-{time}-{key}"), surface.texture.size, &data)?;
        }
        Ok(())
    }
    /// What the eye sees of the radial menu and of a screenshot's
    /// countdown, through the screenshot camera itself.
    #[test]
    #[ignore = "Vulkan"]
    fn radial_and_countdown_in_view() -> Result<()> {
        use crate::{
            capture::{Crop, Shot},
            environment::{FILM, Sky},
            scene::{View, tests::solid, tests::world},
        };
        let mut r = Registry::default();
        let gpu = Gpu::new()?;
        let mut renderer = Renderer::default();
        let mut sky = Texture::new(&gpu, [1024, 512])?;
        sky.environment(Environment::Lanterns, 3., false)?;
        let bg = Backdrop {
            sky: &sky,
            windows: Default::default(),
            generation: 1,
        };
        let [x, y, z] = crate::geom::CENTER;
        let head = [[1., 0., 0., x], [0., 1., 0., y + 0.1], [0., 0., 1., z]];
        r.desktop.shell.head = Some(head);
        let view = View {
            pose: head,
            fov: [-1., 1., 0.75, -0.75],
        };
        let film = solid(&gpu, FILM, [0; 4])?;
        let lanterns = Sky {
            room: None,
            environment: Environment::Lanterns,
            previous: Environment::Lanterns,
            fade: 1.,
            shade: 1.,
            glow: None,
            real: false,
            seconds: 3.,
            frame: [[1., 0., 0., 0.], [0., 1., 0., y], [0., 0., 1., 0.]],
        };
        let look = |renderer: &mut Renderer,
                    r: &mut Registry,
                    name: &str,
                    crop: Crop|
         -> Result<Vec<u8>> {
            prepare(r);
            renderer.render(r, &gpu, &bg)?;
            let scene = world(lanterns, &film, renderer.quads(r).collect());
            let mut shot = Shot::take(&gpu, &scene, &view, &crop)?;
            let image = loop {
                if let Some(image) = shot.developed()? {
                    break image;
                }
            };
            crate::ui::dump(name, image.size, &image.rgba)?;
            Ok(image.rgba)
        };
        // The radial menu over the middle of the view, Screenshot lit.
        r.desktop
            .shell
            .radial
            .preview(1., Pose(head).translate_local(0., 0., -0.6));
        update(&mut r, 1100);
        // The hovered wedge's glow has faded in.
        update(&mut r, 1500);
        let near = Crop {
            tangents: [-0.3, 0.3, 0.3, -0.3],
            size: [600, 600],
        };
        look(&mut renderer, &mut r, "radial-in-view", near)?;
        let radial = renderer.0.get_mut("radial").unwrap();
        let data = radial.texture.pixels()?;
        crate::ui::dump("radial", radial.texture.size, &data)?;
        r.desktop.shell.radial = Default::default();
        // The countdown at its second number, all of the view.
        update(&mut r, 2000);
        screenshot::start(&mut r.desktop);
        update(&mut r, 3400);
        let whole = Crop {
            tangents: view.fov,
            size: [1200, 900],
        };
        let rgba = look(&mut renderer, &mut r, "countdown-in-view", whole)?;
        // White brackets at the frame's corner, a white numeral in the middle.
        let px = |[x, y]: [usize; 2]| &rgba[(y * 1200 + x) * 4..][..3];
        let white = |p: &[u8]| p.iter().all(|v| *v > 225);
        let corner = (0..40).any(|d| {
            white(px([600 - 372 + d, 450 - 240])) || white(px([600 - 372, 450 - 240 + d]))
        });
        assert!(corner, "no bracket at the top left");
        let numeral = (0..200).any(|i| white(px([540 + i % 120, 400 + i / 2])));
        assert!(numeral, "no number");
        Ok(())
    }
    #[test]
    #[ignore = "Vulkan"]
    fn shell_readback() -> Result<()> {
        crate::icons::register_font();
        let mut r = Registry::default();
        let gpu = Gpu::new()?;
        let mut renderer = Renderer::default();
        let mut sky = Texture::new(&gpu, [64, 32])?;
        sky.environment(Environment::Sclimmer, 0., false)?;
        let bg = Backdrop {
            sky: &sky,
            windows: Default::default(),
            generation: 1,
        };
        let s = &mut r.desktop.shell;
        s.launcher.apps = apps(23);
        s.pins.place("4.desktop", 0);
        s.pins.place("9.desktop", 1);
        s.notifications.push(notice(), 0., false);
        s.theater.cinema.unavailable = Some("Install swh-plugins".into());
        update(&mut r, 0);
        let mut pass = |r: &mut Registry, panel, key: &str, time| -> Result<()> {
            r.desktop.shell.show(r.desktop.now, panel);
            update(r, time);
            prepare(r);
            renderer.render(r, &gpu, &bg)?;
            for name in ["taskbar", key] {
                let surface = renderer.0.get_mut(name).unwrap();
                assert!(surface.seen && surface.revision.is_some(), "{name}");
                let data = surface.texture.pixels()?;
                assert!(data.as_chunks::<4>().0.iter().any(|p| p[3] > 200), "{name}");
                if let Ok(dir) = std::env::var("VERON_UI_DUMP") {
                    let [w, h] = surface.texture.size;
                    std::fs::write(format!("{dir}/{time}.{name}-{w}x{h}.rgba"), data)?;
                }
            }
            Ok(())
        };
        pass(&mut r, None, "toast", 1000)?;
        pass(&mut r, Some(Panel::Launcher), "launcher", 2000)?;
        let ray = Pose(launcher::home(&r.desktop, 3).unwrap()).translate_local(0., 0., 0.3);
        assert!(pins::lift(&mut r.desktop, Btn::App(3), 1, ray));
        pass(&mut r, Some(Panel::Launcher), "carried", 2500)?;
        r.desktop.shell.pins = Default::default();
        click(&mut r, Btn::Search);
        pass(&mut r, Some(Panel::Launcher), "launcher", 3000)?;
        click(&mut r, Btn::Launcher(launcher::Tab::Games));
        let (items, categories) = games::sample();
        r.desktop.shell.launcher.games.list(items, categories);
        pass(&mut r, Some(Panel::Launcher), "launcher", 3500)?;
        click(&mut r, Btn::Game(2));
        pass(&mut r, Some(Panel::Launcher), "launcher", 3580)?;
        let unsynced = services::Progress {
            id: r.desktop.shell.launcher.games.id(2),
            trouble: services::Trouble::Unsynced,
            note: "Steam couldn't sync the saves".into(),
            ..Default::default()
        };
        games::progress(&mut r.desktop.shell, 3.6, unsynced);
        pass(&mut r, Some(Panel::Launcher), "launcher", 3900)?;
        click(&mut r, Btn::Game(10));
        pass(&mut r, Some(Panel::Launcher), "launcher", 3990)?;
        for (i, time) in [(1., 3991), (3., 3992)] {
            r.desktop.shell.launcher.games.scroll_to(i * 330.);
            pass(&mut r, Some(Panel::Launcher), "launcher", time)?
        }
        pass(&mut r, Some(Panel::Keyboard), "keyboard", 4000)?;
        click(&mut r, Btn::Voice);
        pass(&mut r, Some(Panel::Control), "control", 5000)?;
        for (i, page) in control::Page::ALL.into_iter().enumerate() {
            click(&mut r, Btn::Settings(page));
            pass(&mut r, Some(Panel::Control), "control", 5010 + i as u32)?
        }
        click(&mut r, Btn::Settings(control::Page::Home));
        click(&mut r, Btn::Dnd);
        pass(&mut r, Some(Panel::Control), "control", 5030)?;
        click(&mut r, Btn::Dnd);
        let session = &mut r.desktop.shell.dictation.session;
        session.phase = crate::dictation::Phase::Listening;
        session.level = 0.7;
        session.heard =
            "When I was young, there was an amazing publication called The Whole Earth Catalog"
                .into();
        r.desktop.shell.show(5., None);
        update(&mut r, 5100);
        pass(&mut r, None, "caption", 5500)?;
        r.desktop.shell.dictation.session.phase = Default::default();
        let over = Pose(taskbar::pose(&r.desktop)).translate_local(0., 0.6, 0.);
        r.desktop.shell.radial.preview(5.5, over);
        update(&mut r, 5800);
        pass(&mut r, None, "radial", 5900)?;
        r.desktop.shell.radial = Default::default();
        now::tests::stage(&mut r.desktop);
        update(&mut r, 5910);
        pass(&mut r, None, "now.player.2", 5950)?;
        pass(&mut r, None, "now.call", 5960)?;
        pass(&mut r, None, "now.threads", 5970)?;
        for (part, time) in [
            (activity::Part::Thread(1), 5971),
            (activity::Part::Call, 5973),
            (activity::Part::Player(2), 5975),
        ] {
            click(&mut r, Btn::Activity(part));
            if time == 5971 {
                let reading = activity::tests::reading("Penthouse bedroom");
                r.desktop.shell.activity.told(reading);
                activity::tests::wait(&mut r, 5970)
            }
            pass(&mut r, Some(Panel::Activity), "activity", time)?;
            if time == 5971 {
                // The first of it, too.
                r.desktop.shell.activity.stick(5.9, -1.);
                (0..90).for_each(|i| r.desktop.shell.activity.stick(6. + i as f32 / 90., -1.));
                pass(&mut r, Some(Panel::Activity), "activity", 5972)?
            }
        }
        r.desktop.shell.now.call.deafened = true;
        pass(&mut r, None, "now.call", 5980)?;
        use services::Status::*;
        for (statuses, time) in [
            ([Approval, Preparing, Woke], 5985),
            ([Failed, Waiting, Waiting], 5987),
        ] {
            for (thread, status) in r.desktop.shell.now.threads.items.iter_mut().zip(statuses) {
                thread.status = status
            }
            pass(&mut r, None, "now.threads", time)?
        }
        r.desktop.shell.now = Default::default();
        pass(&mut r, Some(Panel::Notifications), "notifications", 6000)?;
        r.desktop.shell.theater.begin(6., 0);
        r.desktop.shell.theater.menu = true;
        pass(&mut r, Some(Panel::Theater), "theater", 7000)?;
        click(
            &mut r,
            Btn::Scene(theater::Scene::Room(crate::environment::World::Penthouse)),
        );
        pass(&mut r, Some(Panel::Theater), "theater", 7500)?;
        click(&mut r, Btn::Tab(theater::Tab::Ambient));
        click(
            &mut r,
            Btn::Scene(theater::Scene::Ambient(Environment::Black)),
        );
        pass(&mut r, Some(Panel::Theater), "theater", 8000)?;
        use crate::gamepad::Layer;
        r.desktop.shell.game.preview(8., Layer::Base);
        pass(&mut r, None, "game", 8500)?;
        r.desktop.shell.game.preview(8.5, Layer::Alternate);
        pass(&mut r, None, "game", 9000)
    }
}
