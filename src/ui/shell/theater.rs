//! Theater mode: a fullscreen window becomes a big screen, everything else
//! steps away and the room goes dark. Its panel picks the environment and
//! the screen's size, curve, lights and glow, and has the lobby's card.
use super::*;
use crate::{
    environment::{
        Room, World,
        walk::{self, Walk},
    },
    layout::{Facing, Lean},
};
/// The screen hangs this far away and this far above the center point.
const DEPTH: f32 = 3.2;
const RISE: f32 = 0.34;
/// Screen width, and how much each Size step changes it.
const WIDTH: f32 = 5.5;
const STEP: f32 = 0.45;
const SIZES: std::ops::RangeInclusive<i32> = -3..=5;
/// A curved screen spans this many degrees of a cylinder.
const ARC: f32 = 50.;
const ENTER: f32 = 2.;
const EXIT: f32 = 1.3;
const ASK_IN: f32 = 0.35;
const ASK_OUT: f32 = 0.2;
const CURVE_TIME: f32 = 0.8;
const GLOW_TIME: f32 = 0.6;
/// The other windows sink down and back as they fade.
const SINK: [f32; 2] = [0.12, 0.4];
/// House lights: how much of the environment is left with them down or up.
const LIGHTS_DOWN: f32 = 0.36;
const LIGHTS_UP: f32 = 0.78;
const GLOW: f32 = 0.55;
/// The glow reaches this far past the screen's edges.
const GLOW_REACH: f32 = 1.5;
/// Mini windows stand in an arc behind the taskbar, their titles just over
/// its top edge as the user sees it, their bottoms level,
/// this wide and this far apart along the arc. Apps lay themselves out at
/// `MINI_SIZE`, to be about as large to the eye as on the desktop.
pub const MINI_WIDTH: f32 = 0.8;
const MINI_PITCH: f32 = 0.83;
pub const MINI_SIZE: [i32; 2] = [1024, 640];
const MINI_BOTTOM: f32 = taskbar::TOP + 0.015;
const MINI_BEHIND: f32 = 0.3;
const MINI_TILT: f32 = 16.;
/// The pill under one, in mockup pixels.
const MINI_PILL: f32 = 260.;
/// A window pulled down from the desktop flies to its spot this long.
const PULL: f32 = 0.6;
/// Changing seats is a blink: this long, and dark at this share of it, when
/// the room is swapped. Nobody is carried through the room.
const BLINK: f32 = 0.36;
const SHUT: f32 = 0.4;
/// Who walks into another part of a room has the film follow them there: it
/// goes dark on one screen and comes on on the other.
const CARRY: f32 = 0.6;
/// The panel: the picker, the ticket and the lobby's card side by side. A
/// guest has no picker.
const HEIGHT: f32 = lobby::HEIGHT;
const PICKER: f32 = 206.;
const TICKET: f32 = 236.;
const GAP: f32 = 10.;
const TILT: f32 = 10.;
/// A seat someone else has, in the color of the screen on the plan.
const TAKEN: [f64; 4] = [1., 0.85, 0.6, 0.6];
/// One's own, for as long as one walks about.
const LEFT: [f64; 4] = [1., 1., 1., 0.55];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Tab {
    #[default]
    Rooms,
    Ambient,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Scene {
    Ambient(Environment),
    Room(World),
}
/// Where the screen's light lands on the panorama, in its UV space.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
#[cfg_attr(test, derive(serde::Serialize))]
pub struct Glow {
    pub center: [f32; 2],
    pub extent: [f32; 2],
    pub amount: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum TimeOfDay {
    Day,
    Sunset,
    Night,
}
impl TimeOfDay {
    fn phase(self) -> f32 {
        self as u8 as f32
    }
}
pub struct Theater {
    daylight: Tween,
    /// There is a theater, if only on its way out.
    pub open: bool,
    /// The window on its screen. In a lobby there may be none.
    pub screen: Option<Id>,
    pub prompt: Option<Id>,
    asking: Tween,
    transition: Tween,
    /// Theater's own environment. The desktop's returns on exit.
    pub environment: Environment,
    room: World,
    /// The seat taken in the room, the one before it, and the blink between
    /// them, 0 to 1.
    seat: [Seated; 2],
    blink: Tween,
    /// The part of the room the film is on in and the one it was on in before,
    /// and how far it has got from there, 0 to 1.
    film: [usize; 2],
    carried: Tween,
    /// Where the left stick pushes, right and forward, and whether it is for
    /// walking until it rests again.
    push: [f32; 2],
    strides: Option<bool>,
    /// How much of the way from the center point to their head whoever is
    /// seated still has: facing them brings the center point there.
    aside: Tween,
    immersion: Tween,
    tab: Tab,
    /// The taskbar has been called back with X.
    pub menu: bool,
    size: i32,
    zoom: Tween,
    curve: bool,
    bend: Tween,
    lights: bool,
    house: Tween,
    glow: bool,
    spill: Tween,
    pub glowing: Option<Glow>,
    pub cinema: services::Cinema,
    /// Mini windows: opened while in theater, or pulled down into it from
    /// the desktop.
    pub mini: Vec<Mini>,
    trade: Option<Trade>,
}
/// Windows flying between the screen and the places beside it: two that change
/// places, or one if there is nothing to change with.
struct Trade {
    /// Each window, where it was and how wide.
    from: Vec<(Id, Matrix, f32)>,
    along: Tween,
}
/// A seat, and where the head of whoever took it was from the center point.
/// The room stands so that the seat's eyes are theirs: someone who sits lower
/// than the desktop would else look at the chairs in front. Once they have got
/// up it stands so for wherever they have walked, and the seat is still theirs.
#[derive(Clone, Copy, Debug)]
struct Seated {
    seat: usize,
    head: [f32; 3],
    walk: Option<Walk>,
}
pub struct Mini {
    pub id: Id,
    /// The size it has on the desktop, which it gets back.
    normal: [i32; 2],
    /// It came from the layout, and goes back to its spot there.
    pulled: bool,
    /// 0 at its spot on the desktop, 1 above the taskbar.
    down: Tween,
}
impl Default for Theater {
    fn default() -> Self {
        Self {
            open: false,
            screen: None,
            prompt: None,
            asking: Tween::default(),
            transition: Tween::default(),
            environment: Environment::default(),
            room: World::Cinema,
            daylight: Tween::at(TimeOfDay::Sunset.phase()),
            seat: [Seated {
                seat: World::Cinema.plan().home,
                head: [0.; 3],
                walk: None,
            }; 2],
            blink: Tween::at(1.),
            film: [0; 2],
            carried: Tween::at(1.),
            push: [0.; 2],
            strides: None,
            aside: Tween::at(1.),
            immersion: Tween::at(1.),
            tab: Tab::Rooms,
            menu: false,
            size: 0,
            zoom: Tween::default(),
            curve: false,
            bend: Tween::default(),
            lights: false,
            house: Tween::default(),
            glow: true,
            spill: Tween::at(1.),
            glowing: None,
            cinema: Default::default(),
            mini: vec![],
            trade: None,
        }
    }
}
impl Theater {
    /// 0 on the desktop, 1 in theater.
    pub fn amount(&self, now: f32) -> f32 {
        self.transition.value(now)
    }
    /// Entering or in theater, as opposed to leaving it.
    pub fn active(&self) -> bool {
        self.transition.target() > 0.
    }
    /// Only watching: in theater with the taskbar away. The picture has the
    /// room to itself then, and a laser that strays over it, its windows or
    /// the real world does nothing until X calls the taskbar.
    pub fn watching(&self) -> bool {
        self.active() && !self.menu
    }
    /// The room round the viewer, for a desktop that `stands` round them. It
    /// leans back with the desktop, or stays level, as it does for whoever
    /// walks.
    pub fn world(&self, now: f32, mut stands: Facing) -> Option<Room> {
        let amount = self.amount(now) * self.immersion.value(now);
        let (seat, blink) = self.seated(now);
        let plan = self.room.plan();
        if plan.parts[plan.seats[seat.seat].part].level {
            stands.lean = Lean::default()
        }
        let mut viewer = self.room.seat_frame(seat.seat);
        if let Some(walk) = seat.walk {
            stands.lean.tilt *= 1. - walk.risen();
            for (row, v) in viewer.iter_mut().zip(walk.at) {
                row[3] = v
            }
        }
        let aside = self.aside.value(now);
        for (center, by) in stands.center.iter_mut().zip(seat.head) {
            *center += by * aside
        }
        (amount > 0.).then_some(Room {
            world: self.room,
            part: self.film(now).0,
            time: if self.room.has_daylight() {
                self.daylight.value(now)
            } else {
                0.
            },
            amount,
            frame: Pose(stands.frame()).then(Pose(viewer).inverse()),
            blink,
        })
    }
    /// The seat the room is seen from, and how dark it is in between two.
    fn seated(&self, now: f32) -> (Seated, f32) {
        let t = self.blink.value(now);
        if t < SHUT {
            (self.seat[1], t / SHUT)
        } else {
            (self.seat[0], (1. - t) / (1. - SHUT))
        }
    }
    /// Whoever has their head at `head` from the center point takes `seat`.
    fn sit(&mut self, now: f32, seat: usize, head: [f32; 3]) {
        // The one before is seen until it is dark.
        let mut before = self.seated(now).0;
        let aside = self.aside.value(now);
        before.head = before.head.map(|v| v * aside);
        self.aside = Tween::at(1.);
        let walk = None;
        self.seat = [Seated { seat, head, walk }, before]
    }
    /// The part of the room the film is on in, and how much of it is gone from
    /// the screen there, on its way from another.
    fn film(&self, now: f32) -> (usize, f32) {
        let k = self.carried.value(now);
        let part = self.film[(k < 0.5) as usize];
        (part, 1. - (1. - 2. * k).abs())
    }
    /// The part of the room they are in.
    pub fn part(&self, now: f32) -> usize {
        let plan = self.room.plan();
        let seated = self.seated(now).0;
        match seated.walk {
            Some(walk) => plan.part(walk.at, self.film[0]),
            None => plan.seats[seated.seat].part,
        }
    }
    /// Go where a stick pushes, right and forward, for `since` seconds, and have the film follow.
    pub(super) fn stroll(
        &mut self,
        now: f32,
        since: f32,
        push: [f32; 2],
        head: Option<Matrix>,
        stands: Facing,
    ) {
        let ground = &self.room.plan().ground;
        let shown = self.active() && self.immersion.target() > 0.;
        let there = shown && self.amount(now) * self.immersion.value(now) == 1.;
        if self.seat[0].walk.is_none()
            && there
            && walk::pushed(push)
            && self.blink.value(now) == 1.
        {
            let seat = self.room.seat_frame(self.seat[0].seat);
            self.seat[0].walk = Some(Walk::begin(ground, seat))
        }
        if shown
            && let Some(head) = head
            && let Some(room) = self.world(now, stands)
            && let Some(walk) = &mut self.seat[0].walk
        {
            let head = Pose(head).within(room.frame);
            let [x, _, z] = Pose(head).origin();
            let aside = [x - walk.at[0], z - walk.at[2]];
            walk.update(ground, walk::push(push, head), aside, since)
        }
        let part = self.part(now);
        if part != self.film[0] {
            self.film = [part, self.film(now).0];
            self.carried = Tween::at(1.);
            // While a seat is changed the room is dark anyway.
            if self.blink.value(now) == 1. {
                self.carried = Tween::default();
                self.carried.set(now, 1., CARRY, Ease::InOut)
            }
        }
    }
    /// The world comes round to the user, and its center point to their head.
    pub fn face(&mut self, now: f32) {
        self.aside.set(now, 0., anim::PANEL, Ease::InOut)
    }
    /// Layout windows that theater keeps out of sight and reach.
    pub fn hides(&self, id: Id) -> bool {
        self.open && self.screen != Some(id) && !self.is_mini(id)
    }
    pub fn is_mini(&self, id: Id) -> bool {
        self.mini.iter().any(|m| m.id == id)
    }
    /// Mini windows the layout does not hold: those opened in theater.
    pub fn floating(&self) -> Vec<Id> {
        (self.mini.iter())
            .filter(|m| !m.pulled)
            .map(|m| m.id)
            .collect()
    }
    /// Start turning window `id` into the screen.
    pub fn begin(&mut self, now: f32, id: Id) {
        self.open = true;
        self.screen = Some(id);
        self.menu = false;
        self.transition.toggle(now, true, ENTER, Ease::InOut)
    }
    fn width(&self, now: f32) -> f32 {
        WIDTH + self.zoom.value(now) * STEP
    }
    /// The room as the host of a lobby has it, for guests.
    pub fn room(&self) -> crate::lobby::wire::Room {
        crate::lobby::wire::Room {
            world: (self.immersion.target() > 0.).then_some(self.room),
            environment: self.environment,
            time: self.daylight.target(),
            lights: self.lights,
            glow: self.glow,
            curve: self.curve,
            size: self.size,
        }
    }
    /// Have the room as the host has it.
    pub fn follow(&mut self, now: f32, to: crate::lobby::wire::Room, head: [f32; 3]) {
        let is = self.room();
        let time = to.time.clamp(0., 2.);
        let scene = match to.world {
            Some(room) => Scene::Room(room),
            None => Scene::Ambient(to.environment),
        };
        for (differs, b) in [
            (
                is.world != to.world || to.world.is_none() && is.environment != to.environment,
                Btn::Scene(scene),
            ),
            (is.lights != to.lights, Btn::Lights),
            (is.glow != to.glow, Btn::Glow),
            (is.curve != to.curve, Btn::Curve),
            (
                is.size != to.size,
                Btn::Size(to.size.saturating_sub(is.size)),
            ),
        ] {
            if differs {
                self.click(now, b, head)
            }
        }
        if is.time != time {
            self.daylight.set(now, time, 1.5, Ease::InOut)
        }
    }
    pub fn seat(&self) -> usize {
        self.seat[0].seat
    }
    /// Where the eyes of someone in this seat are, in the room.
    pub fn world_seat(&self, seat: usize) -> Option<Matrix> {
        (seat < self.room.plan().seats.len()).then(|| self.room.seat_frame(seat))
    }
    pub fn house_lights(&self, now: f32) -> f32 {
        let left = LIGHTS_DOWN + (LIGHTS_UP - LIGHTS_DOWN) * self.house.value(now);
        1. - self.amount(now) * (1. - left)
    }
    /// `head` is where the user's is from the center point.
    pub fn click(&mut self, now: f32, b: Btn, head: [f32; 3]) {
        match b {
            Btn::Tab(tab) => self.tab = tab,
            Btn::Scene(Scene::Ambient(e)) => {
                self.environment = e;
                self.immersion.toggle(now, false, CURVE_TIME, Ease::InOut)
            }
            Btn::Scene(Scene::Room(room)) => {
                if self.room != room {
                    let plan = room.plan();
                    for seated in &mut self.seat {
                        (seated.seat, seated.walk) = (plan.home, None)
                    }
                    self.film = [plan.seats[plan.home].part; 2];
                    self.carried = Tween::at(1.)
                }
                self.room = room;
                self.immersion.toggle(now, true, CURVE_TIME, Ease::InOut)
            }
            Btn::TimeOfDay(time) => self.daylight.set(now, time.phase(), 1.5, Ease::InOut),
            Btn::Seat(seat) if seat < self.room.plan().seats.len() => {
                if seat != self.seat[0].seat || self.seat[0].walk.is_some() {
                    self.sit(now, seat, head);
                    self.blink = Tween::default();
                    self.blink.set(now, 1., BLINK, Ease::InOut)
                }
            }
            Btn::Size(n) => {
                self.size = (self.size + n).clamp(*SIZES.start(), *SIZES.end());
                self.zoom
                    .set(now, self.size as f32, anim::PANEL, Ease::Spring)
            }
            Btn::Curve => {
                self.curve = !self.curve;
                self.bend.toggle(now, self.curve, CURVE_TIME, Ease::InOut)
            }
            Btn::Lights => {
                self.lights = !self.lights;
                self.house.toggle(now, self.lights, GLOW_TIME, Ease::Out)
            }
            Btn::Glow => {
                self.glow = !self.glow;
                self.spill.toggle(now, self.glow, GLOW_TIME, Ease::Out)
            }
            _ => {}
        }
    }
}
/// A client asks to be fullscreen or no longer. For a game that is its own
/// business: it is on the screen either way.
pub fn request(r: &mut Registry, id: Id, on: bool) {
    if games::game_of(r, id).is_some() {
        r.command(Command::Respond(id, Mode::Fullscreen, on));
        // One that was put beside the screen stays there.
        if on && !r.desktop.shell.theater.is_mini(id) {
            games::show(r, id)
        }
        return;
    }
    let now = r.desktop.now;
    let t = &mut r.desktop.shell.theater;
    if !on {
        if t.screen == Some(id) {
            exit(r)
        } else {
            if t.prompt == Some(id) {
                t.asking.toggle(now, false, ASK_OUT, Ease::Out)
            }
            r.command(Command::Respond(id, Mode::Fullscreen, false))
        }
    } else if t.screen == Some(id) && t.active() {
        r.command(Command::Respond(id, Mode::Fullscreen, true))
    } else if t.active() && t.screen.is_none() {
        // Nothing is on the screen, so there is nothing to ask.
        if t.is_mini(id) {
            swap(r, id)
        } else {
            show(r, id)
        }
    } else if t.open {
        fill(r, id)
    } else {
        let old = t.prompt.replace(id);
        t.asking.toggle(now, true, ASK_IN, Ease::Spring);
        if let Some(other) = old
            && other != id
        {
            fill(r, other)
        }
    }
}
/// Fullscreen without theater: the app fills its own window.
fn fill(r: &mut Registry, id: Id) {
    r.command(Command::Respond(id, Mode::Fullscreen, true))
}
pub fn answer(r: &mut Registry, id: Id, yes: bool) {
    let Some(w) = r.windows.get(&id) else { return };
    let (now, head) = (r.desktop.now, aside(&r.desktop));
    let s = &mut r.desktop.shell;
    s.theater.asking.toggle(now, false, ASK_OUT, Ease::Out);
    if !yes {
        return fill(r, id);
    }
    s.show(now, None);
    if s.theater.amount(now) == 0. {
        let seat = s.theater.seat[0].seat;
        s.theater.sit(now, seat, head);
        s.theater.seat[1] = s.theater.seat[0]
    }
    s.theater.begin(now, id);
    s.send(Request::Screen { pid: w.pid });
    r.desktop.cues.push((Cue::TheaterEnter, 1, w.transform));
    r.command(Command::Respond(id, Mode::Fullscreen, true));
    r.command(Command::Focus(Some(id)));
    r.request_size(id, OUTPUT[0], OUTPUT[1])
}
/// Put a window on the screen without asking, in theater already or not. What
/// was on the screen takes its place on the desktop again.
pub fn show(r: &mut Registry, id: Id) {
    let now = r.desktop.now;
    let d = &mut r.desktop;
    let t = &mut d.shell.theater;
    // Opened in theater, it was to stand beside the screen.
    if let Some(i) = t.mini.iter().position(|m| m.id == id) {
        let m = t.mini.remove(i);
        if !m.pulled {
            d.layout.set_size(id, m.normal)
        }
    }
    // Those beside it may be on their way out, if theater was ending.
    let mut sizes = vec![];
    for m in &mut t.mini {
        m.down.set(now, 1., PULL, Ease::InOut);
        sizes.push((m.id, MINI_SIZE))
    }
    sizes.retain(|(id, _)| games::game_of(r, *id).is_none());
    let t = &r.desktop.shell.theater;
    let asked = t.prompt.filter(|p| *p != id);
    let before = t.screen.filter(|s| *s != id && r.windows.contains_key(s));
    // A game's other windows wait where they are.
    let before = before.filter(|&b| games::game_of(r, b).is_none());
    let d = &mut r.desktop;
    if let Some((before, size)) = before.and_then(|b| Some((b, d.layout.logical_size(b)?))) {
        r.command(Command::Respond(before, Mode::Fullscreen, false));
        sizes.push((before, size))
    }
    if let Some(asked) = asked {
        fill(r, asked)
    }
    for (id, [w, h]) in sizes {
        r.request_size(id, w, h)
    }
    answer(r, id, true)
}
/// A window that stands beside the screen from now on, where it came from.
fn beside(r: &Registry, id: Id) -> Option<(Mini, (Id, Matrix, f32))> {
    let w = r.windows.get(&id)?;
    let size = w.geometry.size;
    let normal = r.desktop.layout.logical_size(id);
    let mini = Mini {
        id,
        normal: normal.unwrap_or([size.w, size.h]),
        pulled: true,
        down: Tween::at(1.),
    };
    Some((mini, (id, w.transform, size.w as f32 * M * w.scale)))
}
/// Give a window that was on the screen the size it has beside it.
fn shrink(r: &mut Registry, id: Id) {
    if games::game_of(r, id).is_none() {
        r.command(Command::Respond(id, Mode::Fullscreen, false));
        r.request_size(id, MINI_SIZE[0], MINI_SIZE[1])
    }
}
fn fly(now: f32, from: Vec<(Id, Matrix, f32)>) -> Option<Trade> {
    let mut along = Tween::default();
    along.set(now, 1., PULL, Ease::InOut);
    Some(Trade { from, along })
}
/// Take the window off the screen and put it beside. Only a lobby goes on
/// watching an empty screen.
pub fn take_out(r: &mut Registry) {
    let t = &r.desktop.shell.theater;
    let screen = t.screen.filter(|_| t.active());
    let Some((mini, from)) = screen.and_then(|id| beside(r, id)) else {
        return;
    };
    let id = mini.id;
    let t = &mut r.desktop.shell.theater;
    t.mini.push(mini);
    t.trade = fly(r.desktop.now, vec![from]);
    clear(r);
    shrink(r, id);
    // What it has become stands where a panel would be.
    r.desktop.shell.show(r.desktop.now, None);
    r.arrange()
}
/// Nothing is on the screen from now on. The taskbar comes, for whatever is
/// next.
fn clear(r: &mut Registry) {
    let s = &mut r.desktop.shell;
    s.theater.screen = None;
    s.theater.menu = true;
    s.theater.cinema.active = false;
    s.send(Request::Screen { pid: None })
}
/// What was on the screen is gone. In a lobby the others stay, and so does
/// theater.
pub fn emptied(r: &mut Registry) {
    let s = &r.desktop.shell;
    if s.lobby.together() && s.theater.active() {
        clear(r)
    } else {
        exit(r)
    }
}
/// The screen and mini window `id` trade places, or it goes on a screen that
/// is empty. A game keeps its size and mode beside the screen, which are its
/// own business.
pub fn swap(r: &mut Registry, id: Id) {
    let now = r.desktop.now;
    let t = &r.desktop.shell.theater;
    let Some(i) = t.mini.iter().position(|m| m.id == id) else {
        return;
    };
    if !t.active() {
        return;
    }
    let (Some(pid), Some((_, from))) = (r.windows.get(&id).map(|w| w.pid), beside(r, id)) else {
        return;
    };
    let before = t.screen.and_then(|before| beside(r, before));
    let mut from = vec![from];
    let d = &mut r.desktop;
    let t = &mut d.shell.theater;
    let came = t.mini.remove(i);
    let before = before.map(|(mini, was)| {
        from.push(was);
        let id = mini.id;
        t.mini.insert(i, mini);
        id
    });
    t.screen = Some(id);
    t.trade = fly(now, from);
    // Opened in theater, it has had no place on the desktop.
    if !came.pulled {
        d.layout.set_size(id, came.normal)
    }
    d.shell.send(Request::Screen { pid });
    if let Some(before) = before {
        shrink(r, before)
    }
    r.command(Command::Respond(id, Mode::Fullscreen, true));
    r.request_size(id, OUTPUT[0], OUTPUT[1]);
    r.command(Command::Focus(Some(id)));
    games::seated(r, id);
    r.arrange()
}
/// A window that opened in theater: it stands above the taskbar, laid out
/// small. `size` is the size it opened at.
pub fn opened(r: &mut Registry, id: Id, size: [i32; 2]) {
    r.desktop.shell.theater.mini.push(Mini {
        id,
        normal: size,
        pulled: false,
        down: Tween::at(1.),
    });
    r.request_size(id, MINI_SIZE[0], MINI_SIZE[1])
}
/// Bring an app's windows open on the desktop down into theater beside the
/// screen, and focus the first of them, or the screen if that is all the
/// app has.
pub fn pull(r: &mut Registry, ids: &[Id]) {
    let now = r.desktop.now;
    let t = &r.desktop.shell.theater;
    let coming: Vec<Id> = (ids.iter().copied())
        .filter(|&id| t.screen != Some(id) && !t.is_mini(id))
        .collect();
    let Some(first) = (ids.iter().copied())
        .find(|&id| t.screen != Some(id))
        .or(t.screen)
    else {
        return;
    };
    for &id in &coming {
        let Some(normal) = r.desktop.layout.logical_size(id) else {
            continue;
        };
        r.minimize(id, false);
        let mut down = Tween::default();
        down.set(now, 1., PULL, Ease::InOut);
        r.desktop.shell.theater.mini.push(Mini {
            id,
            normal,
            pulled: true,
            down,
        });
        r.request_size(id, MINI_SIZE[0], MINI_SIZE[1])
    }
    r.command(Command::Focus(Some(first)));
    r.arrange()
}
pub fn exit(r: &mut Registry) {
    let now = r.desktop.now;
    let s = &mut r.desktop.shell;
    let screen = s.theater.screen;
    if !s.theater.active() {
        return;
    }
    s.show(now, None);
    s.theater.menu = false;
    s.theater.transition.toggle(now, false, EXIT, Ease::InOut);
    s.send(Request::Screen { pid: None });
    s.theater.cinema.active = false;
    let window = screen.and_then(|id| r.windows.get(&id));
    let at = window.map_or_else(|| hang(&r.desktop, 1.).pose, |w| w.transform);
    r.desktop.cues.push((Cue::TheaterExit, 1, at));
    // Mini windows get their own size back, and those pulled down from the
    // desktop fly back to their spots as the room comes back.
    let mut sizes = vec![];
    for m in &mut r.desktop.shell.theater.mini {
        if m.pulled {
            m.down.set(now, 0., EXIT, Ease::InOut)
        }
        sizes.push((m.id, m.normal))
    }
    for (id, [w, h]) in sizes {
        if games::game_of(r, id).is_none() {
            r.request_size(id, w, h)
        }
    }
    games::leave(r);
    let Some(id) = screen else { return };
    if games::game_of(r, id).is_some() {
        return;
    }
    // The layout still holds the size the window had before it went fullscreen.
    if let Some([w, h]) = r.desktop.layout.logical_size(id) {
        r.command(Command::Respond(id, Mode::Fullscreen, false));
        r.request_size(id, w, h)
    }
}
pub fn unmapped(r: &mut Registry, id: Id) {
    let now = r.desktop.now;
    let t = &mut r.desktop.shell.theater;
    t.mini.retain(|m| m.id != id);
    if t.prompt == Some(id) {
        t.asking.toggle(now, false, ASK_OUT, Ease::Out)
    }
    if t.screen == Some(id) {
        emptied(r)
    }
}
/// The left stick walks through the room, as long as nothing else wants it:
/// what a hand holds, a panel that it scrolls, or the window `over` which its
/// laser is. Whatever has it keeps it until it rests. This is what is left for
/// everything else.
pub fn stride(r: &mut Registry, mut sample: Sample, over: Option<Id>) -> Sample {
    let s = &mut r.desktop.shell;
    let busy = s.radial.engaged
        || sample.radial.contains(&true)
        || sample.grips.contains(&true)
        || matches!(s.open, Some(Panel::Launcher | Panel::Activity));
    let t = &mut s.theater;
    let [x, y] = sample.sticks[0];
    let push = [x, -y];
    t.push = [0.; 2];
    if !walk::pushed(push) {
        t.strides = None;
        return sample;
    }
    let room = t.active() && t.immersion.target() > 0.;
    if *t.strides.get_or_insert(room && !busy && over.is_none()) && room {
        t.push = push;
        sample.sticks[0] = [0.; 2];
        sample.scrolls()
    }
    sample
}
/// Finish transitions that have run out, and walk on.
pub fn update(r: &mut Registry, since: f32) {
    let s = &r.desktop.shell;
    if s.theater.screen.is_none() && !s.lobby.together() {
        // The lobby closed, and nobody is left to watch nothing.
        exit(r)
    }
    let d = &mut r.desktop;
    let t = &mut d.shell.theater;
    if t.asking.target() == 0. && t.asking.value(d.now) == 0. {
        t.prompt = None
    }
    t.trade.take_if(|t| t.along.value(d.now) >= 1.);
    t.stroll(d.now, since, t.push, d.shell.head, d.layout.stands());
    let t = &mut d.shell.theater;
    if t.open && !t.active() && t.amount(d.now) == 0. {
        (t.open, t.screen) = (false, None);
        // Windows opened in theater take their place on the desktop, and
        // those pulled down from it are back in theirs.
        for m in t.mini.drain(..) {
            if !m.pulled && r.windows.contains_key(&m.id) {
                d.layout.set_size(m.id, m.normal)
            }
        }
    }
}
/// How the screen hangs.
struct Hang {
    pose: Matrix,
    width: f32,
    /// How much it belongs to a room, and how dark that is.
    immersion: f32,
    blink: f32,
    /// How much of the film is, on its way to another screen.
    gone: f32,
}
/// For a picture this many times as wide as it is tall.
fn hang(d: &Desktop, aspect: f32) -> Hang {
    let (now, t, l) = (d.now, &d.shell.theater, &d.layout);
    // The screen belongs to the room. Moving the desktop moves only
    // the shelf and controls. Ambient mode retains the layout's screen.
    let immersion = t.immersion.value(now);
    let (part, gone) = t.film(now);
    let screen = t.room.plan().parts[part].screen;
    let [half_width, half_height] = screen.half;
    let (hall, blink) = match t.world(now, l.stands()) {
        Some(room) => (room.frame, 1. - (1. - room.blink * room.amount) * (1. - gone)),
        None => (l.frame(), 0.),
    };
    let ambient = l.room(stance(0., RISE, DEPTH, 0.));
    // Fit the picture inside the proscenium, including 4:3 films.
    let fit = 2. * half_width.min(half_height * aspect);
    Hang {
        pose: Pose(ambient).blend(Pose(hall).then(screen.pose()), immersion),
        width: t.width(now) + (fit - t.width(now)) * immersion,
        immersion,
        blink,
        gone: gone * immersion,
    }
}
/// Lay theater over the stage's arrangement: the screen flies out, the
/// rest sinks away, and windows opened in theater line up above the taskbar.
pub fn apply(r: &mut Registry) {
    let d = &mut r.desktop;
    let now = d.now;
    d.shell.theater.glowing = None;
    if !d.shell.theater.open {
        return;
    }
    let (s, l) = (&d.shell, &d.layout);
    let t = &s.theater;
    let a = t.amount(now);
    let shelf_alpha = s.bar.show.value(now).clamp(0., 1.) * (1. - s.dim);
    let mut glowing = None;
    for (&id, w) in &mut r.windows {
        let natural = w.geometry.size.w.max(1) as f32 * M;
        if t.screen == Some(id) {
            let aspect = w.geometry.size.w as f32 / w.geometry.size.h.max(1) as f32;
            let hung = hang(d, aspect);
            let immersion = hung.immersion;
            w.transform = Pose(w.transform).blend(hung.pose, a);
            let before = l.logical_size(id).map_or(natural, |v| v[0] as f32 * M);
            let width = before + (hung.width - before) * a;
            w.scale = width / natural;
            w.curve = t.bend.value(now) * a * (1. - immersion) * ARC / 360.;
            w.opacity *= 1. - hung.blink;
            if a * immersion > 0.5 {
                w.order = ZOrder::Room
            }
            let amount = GLOW * a * t.spill.value(now) * (1. - hung.gone);
            if amount > 0. {
                // The environment and its halo stand in the world's frame.
                let v = Pose(Pose(w.transform).within(l.frame())).origin();
                let distance = v[0].hypot(v[2]);
                let height = width * w.geometry.size.h as f32 / w.geometry.size.w.max(1) as f32;
                use std::f32::consts::{PI, TAU};
                glowing = Some(Glow {
                    center: [
                        0.5 + v[0].atan2(-v[2]) / TAU,
                        0.5 - v[1].atan2(distance) / PI,
                    ],
                    extent: [
                        (width / 2.).atan2(distance) / TAU * GLOW_REACH,
                        (height / 2.).atan2(distance) / PI * GLOW_REACH,
                    ],
                    amount,
                })
            }
        } else if let Some(i) = t.mini.iter().position(|m| m.id == id) {
            let m = &t.mini[i];
            let offset = i as f32 - (t.mini.len() as f32 - 1.) / 2.;
            let depth = taskbar::DEPTH + MINI_BEHIND;
            let height = w.geometry.size.h as f32 * M * MINI_WIDTH / natural;
            let shelf = s.stand(
                d,
                offset * MINI_PITCH / depth,
                MINI_BOTTOM + height / 2.,
                depth,
                MINI_TILT,
            );
            // From where the stage put it on the desktop, a pulled window
            // flies down, growing to its size above the taskbar. One opened
            // here is placed by nothing else.
            let k = m.down.value(now);
            w.transform = if m.pulled {
                Pose(w.transform).blend(shelf, k)
            } else {
                shelf
            };
            // The stage's own scale is the window's arrival and leaving.
            w.scale *= 1. + (MINI_WIDTH / natural - 1.) * k;
            w.opacity *= 1. - (1. - shelf_alpha) * k;
            w.order = ZOrder::Raised;
        } else {
            w.transform = Pose(w.transform).translate_local(0., -SINK[0] * a, -SINK[1] * a);
            w.opacity *= 1. - (a * 2.).min(1.)
        }
        let Some(trade) = &t.trade else { continue };
        if let Some((_, from, width)) = trade.from.iter().find(|v| v.0 == id) {
            let k = trade.along.value(now);
            let mix = |from: f32, to: f32| from + (to - from) * k;
            w.transform = Pose(*from).blend(w.transform, k);
            w.scale = mix(*width, natural * w.scale) / natural;
            w.curve *= k;
            w.opacity = mix(1., w.opacity);
            // Over the chairs, until it is where it goes.
            if k < 1. {
                w.order = ZOrder::Raised
            }
        }
    }
    d.shell.theater.glowing = glowing
}
/// A dark screen, while no window is on it or one is on its way.
fn blank(d: &Desktop) -> Option<Spec> {
    let t = &d.shell.theater;
    let coming = t.trade.as_ref().is_some_and(|t| t.from.len() == 1);
    if !t.open || t.screen.is_some() && !coming {
        return None;
    }
    let size = [160., 90.];
    let hung = hang(d, size[0] / size[1]);
    let mut c = Canvas::new(size[0], size[1]);
    c.fill([0., 0., size[0], size[1]], 0., [0., 0., 0., 1.]);
    let alpha = t.amount(d.now) * (1. - hung.blink);
    let mut spec = c.finish("blank", hung.pose, alpha);
    spec.scale = hung.width / (size[0] * UNIT);
    spec.solid = false;
    if hung.immersion > 0.5 {
        spec.order = ZOrder::Room
    }
    Some(spec)
}
/// The fullscreen prompt, the pills of windows opened in theater and an empty
/// screen.
pub fn extras(r: &Registry, out: &mut Vec<Spec>) {
    let d = &r.desktop;
    let t = &d.shell.theater;
    out.extend(blank(d));
    if let Some(id) = t.prompt
        && let Some(w) = r.windows.get(&id)
    {
        let (app, _) = chrome::label(w);
        let mut c = Canvas::new(310., 126.);
        c.fill([0., 0., 310., 126.], 20., GLASS);
        c.icon([16., 18., 28., 28.], &app, 1.);
        let title = format!("{app} wants to go fullscreen");
        c.line([54., 12., 245., 22.], title, 14., Ink::Bright);
        let note = "Theater mode takes over the view and the sound.";
        c.line([54., 33., 245., 18.], note, 11.5, Ink::Dim);
        c.button(
            [16., 72., 135., 38.],
            "Keep as window",
            Btn::Answer(id, false),
        );
        c.primary(
            [159., 72., 135., 38.],
            "Theater mode",
            Btn::Answer(id, true),
        );
        let a = t.asking.value(d.now);
        let pose = Pose(w.transform).translate_local(0., -0.03 * (1. - a), 0.035);
        let mut prompt = c.finish("fullscreen", pose, a);
        if t.asking.target() == 0. {
            prompt.regions.clear()
        }
        out.push(prompt)
    }
    for Mini { id, .. } in &t.mini {
        if let Some(w) = r.windows.get(id)
            && w.opacity > 0.
        {
            let (app, title) = chrome::label(w);
            let mut c = Canvas::new(MINI_PILL, 30.);
            c.fill([0., 0., MINI_PILL, 30.], 15., GLASS);
            c.icon([8., 5., 20., 20.], &app, 1.);
            c.line([36., 0., MINI_PILL - 108., 30.], title, 13., Ink::Bright);
            for (x, glyph, b) in [
                (64., Glyph::Seat, Btn::Swap(*id)),
                (32., Glyph::Close, Btn::Close(*id)),
            ] {
                let r = [MINI_PILL - x, 0., 30., 30.];
                c.fill(r, 15., HI);
                c.glyph(glyph, r, 17., Ink::Bright);
                c.hit(r, 15., b)
            }
            let below = w.geometry.size.h as f32 * M * w.scale / 2. + chrome::PILL_GAP / 2.;
            let pose = Pose(w.transform).translate_local(0., -below, 0.005);
            // It comes once its window is there.
            let there = (t.trade.as_ref()).map_or(1., |t| t.along.value(d.now).powi(4));
            let mut pill = c.finish(&format!("mini.{id}"), pose, w.opacity * there);
            pill.owner = Some(*id);
            out.push(pill)
        }
    }
}
pub fn draw(r: &Registry, a: f32) -> Spec {
    let d = &r.desktop;
    let s = &d.shell;
    let (t, m) = (&s.theater, &s.lobby);
    let pose = s.above(d, Panel::Theater, HEIGHT, TILT);
    if m.field.is_some() {
        let pose = s.above(d, Panel::Theater, lobby::TYPING[1], TILT);
        return lobby::typing(m).finish(Panel::Theater.key(), pose, a);
    }
    let guest = m.guest();
    let room = t.immersion.target() > 0.;
    let ticket_at = if guest { 0. } else { PICKER + GAP };
    // Without a room, a guest has nothing to choose.
    let card_at = if guest && !room {
        0.
    } else {
        ticket_at + TICKET + GAP
    };
    let out = m.out.value(d.now).clamp(0., 1.);
    // The last few pixels take it as long as all before them.
    let full = out > 0.98;
    let wide = match full {
        true => m.wide(d.now),
        false => lobby::BUTTON + (m.wide(d.now) - lobby::BUTTON) * out,
    };
    let mut c = Canvas::new(card_at + wide, HEIGHT);
    if !guest {
        picker(&mut c, t, d.now)
    }
    if card_at > 0. {
        c.fill([ticket_at, 0., TICKET, HEIGHT], 22., GLASS);
        if room {
            ticket(&mut c, t, m, ticket_at)
        } else {
            screen(&mut c, t, ticket_at + 14., d.now)
        }
    }
    if out < 0.5 {
        // It grows into the card.
        let r = [card_at, 0., wide, HEIGHT];
        c.fill(r, 22., GLASS);
        let clear = 1. - 2. * f64::from(out);
        c.glyph(
            Glyph::Group,
            [card_at, 0., lobby::BUTTON, HEIGHT],
            27.,
            Ink::Alpha(0.94 * clear),
        );
        c.hit(r, 22., Btn::Lobby(lobby::Act::Card))
    } else if !full {
        c.fill([card_at, 0., wide, HEIGHT], 22., GLASS)
    } else {
        lobby::card(&mut c, m, card_at, true, d.now)
    }
    c.finish(Panel::Theater.key(), pose, a)
}
/// Without a room: the screen's size and curve.
fn screen(c: &mut Canvas, t: &Theater, left: f32, now: f32) {
    let wide = TICKET - 28.;
    c.line([left, 11., wide, 16.], "Screen", 11.5, Ink::Dim);
    let size = format!("{:.1} m", WIDTH + t.size as f32 * STEP);
    control::step(c, [left, 40.], wide, "Size", &size, Btn::Size);
    let curve = if t.curve { "Curved" } else { "Flat" };
    let on = t.bend.value(now).clamp(0., 1.);
    control::tile(c, [left, 130.], wide, "Curve", curve, on, Btn::Curve)
}
/// Left: theater environments, as Rooms and Ambient tabs, and the light in
/// them.
fn picker(c: &mut Canvas, t: &Theater, now: f32) {
    c.fill([0., 0., PICKER, HEIGHT], 22., GLASS);
    // Below the rooms there is the time of day.
    let [step, height] = match t.tab {
        Tab::Rooms => [62., 42.],
        Tab::Ambient => [74., 52.],
    };
    let card = |i: usize| {
        [
            12. + (i % 2) as f32 * 94.,
            38. + (i / 2) as f32 * step,
            88.,
            height,
        ]
    };
    let name = |[x, y, w, h]: Rect| [x, y + h, w, 20.];
    for (i, (tab, label)) in [(Tab::Rooms, "Rooms"), (Tab::Ambient, "Ambient")]
        .into_iter()
        .enumerate()
    {
        let r = [10. + i as f32 * 70., 5., 66., 27.];
        if t.tab == tab {
            c.fill(r, 10., HI)
        }
        c.text(r, label, 13.);
        c.hit(r, 10., Btn::Tab(tab))
    }
    match t.tab {
        Tab::Ambient => {
            for (i, e) in Environment::ALL.into_iter().enumerate() {
                c.preview(card(i), e);
                if t.immersion.target() == 0. && t.environment == e {
                    c.ring(card(i))
                }
                c.text(name(card(i)), e.name(), 11.);
                c.hit(card(i), BUTTON_RADIUS, Btn::Scene(Scene::Ambient(e)))
            }
        }
        Tab::Rooms => {
            for (i, room) in World::ALL.into_iter().enumerate() {
                let [x, y, w, h] = card(i);
                c.room_preview(card(i), room);
                c.fill([x + w - 30., y + 6., 24., 15.], 5., GLASS);
                c.text([x + w - 30., y + 6., 24., 15.], "3D", 9.5);
                if t.immersion.target() > 0. && t.room == room {
                    c.ring(card(i))
                }
                c.text(name([x, y, w, h]), room.name(), 11.);
                c.hit(card(i), BUTTON_RADIUS, Btn::Scene(Scene::Room(room)))
            }
            if t.immersion.target() > 0. && t.room.has_daylight() {
                daylight(c, t)
            }
        }
    }
    for (i, (label, on, b)) in [
        ("Lights", &t.house, Btn::Lights),
        ("Glow", &t.spill, Btn::Glow),
    ]
    .into_iter()
    .enumerate()
    {
        let [x, y, w, h] = [12. + i as f32 * 94., HEIGHT - 44., 88., 32.];
        c.fill([x, y, w, h], BUTTON_RADIUS, HI);
        c.line([x + 9., y, 44., h], label, 11.5, Ink::Bright);
        c.switch(x + 51., y + 7., on.value(now).clamp(0., 1.));
        c.hit([x, y, w, h], BUTTON_RADIUS, b)
    }
}
/// The time of day, in a room that has windows.
fn daylight(c: &mut Canvas, t: &Theater) {
    let times = [
        (TimeOfDay::Day, "Day"),
        (TimeOfDay::Sunset, "Sunset"),
        (TimeOfDay::Night, "Night"),
    ];
    for (i, (time, label)) in times.into_iter().enumerate() {
        let r = [12. + i as f32 * 62., HEIGHT - 80., 58., 28.];
        let selected = t.daylight.target() == time.phase();
        c.fill(r, 10., if selected { WHITE } else { HI });
        let ink = if selected { Ink::Dark } else { Ink::Bright };
        c.label(r, label, 11.5, ink);
        c.hit(r, 10., Btn::TimeOfDay(time))
    }
}
/// In a room: its own plan, on which a seat is taken by pressing it. Seats that
/// others in the lobby have are not there to be taken. Whoever walks is a dot.
fn ticket(c: &mut Canvas, t: &Theater, m: &lobby::State, at: f32) {
    let area: Rect = [at + 27., 40., 194., HEIGHT - 54.];
    let plan = t.room.plan();
    let left = at + 14.;
    let title = format!("{} · Pick a seat", t.room.name());
    c.line([left, 11., 210., 16.], title, 11.5, Ink::Dim);
    let axis = |i: usize| plan.outline.iter().map(move |p| p[i]);
    let low: [f32; 2] = std::array::from_fn(|i| axis(i).fold(f32::INFINITY, f32::min));
    let high: [f32; 2] = std::array::from_fn(|i| axis(i).fold(f32::NEG_INFINITY, f32::max));
    let scale = (area[2] / (high[0] - low[0])).min(area[3] / (high[1] - low[1]));
    let spot = |[x, z]: [f32; 2]| {
        [
            area[0] + area[2] / 2. + (x - (low[0] + high[0]) / 2.) * scale,
            area[1] + (z - low[1]) * scale,
        ]
    };
    let on = |line: &[[f32; 2]]| line.iter().map(|&p| spot(p)).collect::<Vec<_>>();
    let walls = on(&plan.outline);
    c.shape(walls.clone(), [1., 1., 1., 0.04]);
    let mut path: Vec<_> = walls.into_iter().map(Seg::Line).collect();
    path.push(Seg::Close);
    c.stroke(path, 1.5, [1., 1., 1., 0.3]);
    for wall in &plan.inside {
        let line = wall.map(|end| Seg::Line(spot(end)));
        c.stroke(line.to_vec(), 1.5, [1., 1., 1., 0.3])
    }
    for (i, part) in plan.parts.iter().enumerate() {
        c.shape(on(&part.stage), HI);
        let screen = part.across.map(|end| Seg::Line(spot(end)));
        // The film is on one of them.
        let lit = if i == t.film[0] { 0.9 } else { 0.3 };
        c.stroke(screen.to_vec(), 2.5, [1., 0.85, 0.6, lit]);
        if let Some((name, at)) = part.label {
            let [x, y] = spot(at);
            c.label([x - 50., y - 8., 100., 16.], name, 11.5, Ink::Bright)
        }
    }
    let mut row = None;
    for (i, seat) in plan.seats.iter().enumerate() {
        let shape = on(&seat.shape);
        let of = |i: usize, pick: fn(f32, f32) -> f32| {
            shape.iter().map(|p| p[i]).reduce(pick).unwrap_or_default()
        };
        let [x, y] = [of(0, f32::min), of(1, f32::min)];
        let size = [of(0, f32::max) - x, of(1, f32::max) - y];
        let named = plan.parts[seat.part].label.is_some();
        if row.replace(seat.row) != Some(seat.row) && !named {
            let at = [area[0] - 16., y, 12., size[1]];
            c.label(at, seat.row.to_string(), 9.5, Ink::Dim)
        }
        let own = m.link.own();
        let taken = (m.link.members.iter()).any(|p| p.id != own && p.seat == i);
        let color = if t.seat[0].seat == i {
            // Theirs, though they have got up.
            if t.seat[0].walk.is_some() { LEFT } else { WHITE }
        } else if taken {
            TAKEN
        } else {
            [1., 1., 1., 0.24]
        };
        c.shape(shape, color);
        if !taken {
            c.hit([x, y, size[0], size[1]], 3., Btn::Seat(i))
        }
    }
    if let Some(walk) = t.seat[0].walk {
        let [x, y] = spot([walk.at[0], walk.at[2]]);
        c.fill([x - 6., y - 6., 12., 12.], 6., [1., 1., 1., 0.3]);
        c.fill([x - 3.5, y - 3.5, 7., 7.], 3.5, WHITE)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn face_me_keeps_the_picture_and_pointer_in_the_resting_view() {
        use crate::geom::Placement;
        let mut t = Theater::default();
        t.begin(0., 1);
        for world in World::ALL {
            t.click(3., Btn::Scene(Scene::Room(world)), [0.; 3]);
            let plan = world.plan();
            let screen = plan.parts[plan.seats[plan.home].part].screen;
            let head = Pose::aimed([0.17, 1.2, -0.1], 0.71, screen.angles[1]);
            let room = t.world(4., Facing::toward(head).unwrap()).unwrap();
            let picture = Pose(room.frame).then(screen.pose());
            let in_head = Pose(Pose(picture).within(head));
            let [x, y, z] = in_head.origin();
            assert!(
                x.abs() < 0.001 && z < -1. && (y / z).abs() < 0.3,
                "{world:?}"
            );
            assert!(in_head.axis(1)[1] > 0.999);
            let place = Placement::flat(picture, screen.half.map(|v| v * 2.));
            for [u, v] in [[0., 0.], [0.91, -0.83], [-0.94, 0.85]] {
                let [x, y, z] = in_head.apply([screen.half[0] * u, screen.half[1] * v, 0.]);
                let ray = Pose(head).then(Pose::aimed([0.; 3], x.atan2(-z), y.atan2(x.hypot(z))));
                let (_, hit) = place.hit(ray).unwrap();
                assert!((hit[0] / screen.half[0] - u).abs() < 0.001);
                assert!((hit[1] / screen.half[1] + v).abs() < 0.001);
            }
        }
    }
    #[test]
    fn in_bed_the_room_stays_level_and_its_screen_is_up() {
        let mut t = Theater::default();
        t.begin(0., 1);
        t.click(3., Btn::Scene(Scene::Room(World::Penthouse)), [0.; 3]);
        let plan = World::Penthouse.plan();
        assert!(plan.parts[plan.seats[7].part].level);
        t.click(3., Btn::Seat(7), [0.; 3]);
        let level = Facing::toward(Pose::aimed([0.; 3], 0., 0.)).unwrap();
        t.stroll(3.3, 0., [0.; 2], None, level);
        // Sitting up, looking ahead or already up at the screen, and lying.
        for pitch in [0., 0.6, 1.25] {
            let head = Pose::aimed([0.2, 0.9, 0.4], 0.8, pitch);
            let stands = Facing::toward(head).unwrap();
            let room = Pose(t.world(4., stands).unwrap().frame);
            let up = room.axis(1);
            assert!(near(up, [0., 1., 0.]), "{pitch}: {up:?}");
            // Its foot is where the user faces, and the screen over them.
            let ahead = Pose::aimed([0.2, 0.9, 0.4], 0.8, 0.);
            assert!(near(room.axis(2), Pose(ahead).axis(2)));
            let screen = room.then(plan.parts[t.film[0]].screen.pose());
            let [x, y, z] = Pose(Pose(screen).within(ahead)).origin();
            assert!(x.abs() < 1e-3 && y > 2. && (-1. ..0.).contains(&z));
        }
        // Another room leans back with who lies in it.
        t.click(5., Btn::Scene(Scene::Room(World::Cinema)), [0.; 3]);
        let stands = Facing::toward(Pose::aimed([0.; 3], 0., 1.2)).unwrap();
        assert!(Pose(t.world(6., stands).unwrap().frame).axis(1)[1] < 0.5)
    }
    #[test]
    fn a_seat_has_its_eyes_where_the_users_are() {
        // They sit lower than the desktop stands, and off to its side.
        let stands = Facing::toward(Pose::aimed([0.1, 1.4, 0.], 0.6, 0.)).unwrap();
        let lower = [0.05, -0.3, 0.1];
        let mut t = Theater::default();
        let home = t.seat[0].seat;
        t.sit(0., home, lower);
        t.begin(0., 1);
        let eyes = |t: &Theater, now: f32, seat: usize| {
            let room = t.world(now, stands).unwrap();
            let seat = Pose(room.frame).then(World::Cinema.seat_frame(seat));
            Pose(seat).origin()
        };
        let is = |by: [f32; 3]| std::array::from_fn(|i| stands.center[i] + by[i]);
        assert!(near(eyes(&t, 4., home), is(lower)));
        // They sit up, and take another seat: the room moves in the dark.
        t.click(4., Btn::Seat(3), [0., 0.1, 0.]);
        assert!(near(eyes(&t, 4., home), is(lower)));
        assert!(near(eyes(&t, 4. + BLINK, 3), is([0., 0.1, 0.])));
        // Faced, the desktop itself comes to their eyes.
        t.face(5.);
        assert!(near(eyes(&t, 6., 3), stands.center))
    }
    #[test]
    fn a_walk_goes_where_one_looks_and_the_film_comes_along() {
        let mut t = Theater::default();
        t.begin(0., 1);
        t.click(3., Btn::Scene(Scene::Room(World::Penthouse)), [0.; 3]);
        // From the living room's middle seat.
        let seat = 4;
        t.click(3., Btn::Seat(seat), [0.; 3]);
        // They lie back a little: the desktop leans, and the room no longer
        // does once they have got up.
        let head = Pose::aimed([0.1, 1.4, 0.2], 0.6, 0.3);
        let stands = Facing::toward(head).unwrap();
        let leans = |t: &Theater, now| Pose(t.world(now, stands).unwrap().frame).axis(1)[1];
        assert!(leans(&t, 5.) < 0.99);
        let plan = World::Penthouse.plan();
        let home = plan.seats[seat].part;
        t.stroll(3.3, 0., [0.; 2], Some(head), stands);
        assert_eq!((t.part(5.), t.film(5.)), (home, (home, 0.)));
        let mut now = 5.;
        let mut dark = 0f32;
        // Round the sofa's end, on the right, and out onto the deck.
        let push = |t: &Theater| match t.seat[0].walk {
            Some(w) if w.at[2] < 5.2 && w.at[0] < -2. => [0., -1.],
            _ => [1., 0.],
        };
        while t.film(now) != (0, 0.) {
            now += 0.011;
            assert!(now < 15., "{:?}", t.seat[0]);
            let was = t.film(now).0;
            t.stroll(now, 0.011, push(&t), Some(head), stands);
            if t.film(now).0 != was {
                // It changes places in the dark.
                assert!(t.film(now).1 > 0.9)
            }
            dark = dark.max(t.film(now).1);
        }
        assert!(dark > 0.9 && leans(&t, now) > 0.9999);
        // What they walk about in is still theirs, and they sit down in it.
        assert_eq!(t.seat(), seat);
        t.click(now, Btn::Seat(seat), [0.; 3]);
        // The film is there before it is light again.
        t.stroll(now + 0.3, 0.011, [0.; 2], Some(head), stands);
        now += 1.;
        assert_eq!((t.part(now), t.film(now)), (home, (home, 0.)));
        let eyes = Pose(t.world(now, stands).unwrap().frame).then(t.world_seat(seat).unwrap());
        assert!(near(Pose(eyes).origin(), stands.center))
    }
    #[test]
    fn the_left_stick_walks_only_when_nothing_else_has_it() {
        let mut r = Registry::default();
        let sample = |left: [f32; 2], right: [f32; 2]| {
            let mut s = Sample {
                sticks: [left, right],
                ..Default::default()
            };
            s.scrolls();
            s
        };
        let ahead = sample([0., -1.], [0.5, 0.]);
        // On the desktop it scrolls.
        assert_eq!(stride(&mut r, ahead, None).scroll, [0., -1.]);
        r.desktop.shell.theater.begin(0., 1);
        // It keeps what it had until it rests.
        assert_eq!(stride(&mut r, ahead, None).stick, Some(0));
        stride(&mut r, sample([0.; 2], [0.; 2]), None);
        let left = stride(&mut r, ahead, None);
        assert_eq!((left.scroll, left.stick), ([0.5, 0.], Some(1)));
        assert_eq!(r.desktop.shell.theater.push, [0., 1.]);
        // A window that its laser comes over does not stop who walks.
        assert_eq!(stride(&mut r, ahead, Some(1)).stick, Some(1));
        stride(&mut r, sample([0.; 2], [0.; 2]), Some(1));
        assert_eq!(r.desktop.shell.theater.push, [0.; 2]);
        assert_eq!(stride(&mut r, ahead, Some(1)).stick, Some(0))
    }
    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
    }
    #[test]
    fn penthouse_time_eases_and_survives_room_changes() {
        let mut t = Theater::default();
        t.begin(0., 1);
        let frame = Facing::toward(Pose::aimed([0.; 3], 0., 0.)).unwrap();
        let deck = Btn::Scene(Scene::Room(World::Penthouse));
        t.click(3., deck, [0.; 3]);
        assert_eq!(t.world(3., frame).unwrap().time, 1.);
        t.click(3., Btn::TimeOfDay(TimeOfDay::Night), [0.; 3]);
        let between = t.world(3.75, frame).unwrap().time;
        assert!(between > 1. && between < 2.);
        t.click(3.75, Btn::TimeOfDay(TimeOfDay::Day), [0.; 3]);
        assert_eq!(t.world(3.75, frame).unwrap().time, between);
        t.click(6., Btn::TimeOfDay(TimeOfDay::Night), [0.; 3]);
        t.click(8., Btn::Scene(Scene::Room(World::Cinema)), [0.; 3]);
        assert_eq!(t.world(8., frame).unwrap().time, 0.);
        for room in [World::Lake, World::Penthouse] {
            t.click(9., Btn::Scene(Scene::Room(room)), [0.; 3]);
            assert_eq!(t.world(9., frame).unwrap().time, 2.);
        }
    }
}
