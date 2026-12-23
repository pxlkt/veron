//! Theater mode: a fullscreen window becomes a big screen, everything else
//! steps away and the room goes dark. Its panel picks the environment and
//! the screen's size, curve, lights and glow, and has the lobby's card.
use super::*;
use crate::{
    avatar::figure::{Build, Stance, WAIST},
    environment::{
        Item, Room, Seat, World,
        walk::{self, Walk},
    },
    layout::Facing,
    lobby::voice::acoustics,
    vulkan::Mesh,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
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
/// The pill on a chair a hand points at, how far below the eyes of whoever
/// sits there it is, and from how far away it is there.
const SIT: [f32; 2] = [84., 36.];
/// The one on what can be taken along.
const TAKE: [f32; 2] = [144., 36.];
const OVER: f32 = 0.14;
const FARTHEST: f32 = 4.;
/// Whoever points at the picture, or this much of its size past it, does not
/// mean a chair that is in between.
const AROUND: f32 = 0.2;
/// The least a seat on the plan takes up to be pressed.
const PRESSED: f32 = 13.;
const CURVE_TIME: f32 = 0.8;
const GLOW_TIME: f32 = 0.6;
/// The other windows sink down and back as they fade.
const SINK: [f32; 2] = [0.12, 0.4];
/// House lights: how much of the environment is left with them down or up.
const LIGHTS_DOWN: f32 = 0.36;
const LIGHTS_UP: f32 = 0.78;
/// The volume has this many steps, each of as many percent.
const LOUDEST: i32 = 10;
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
const MINI_BOTTOM: f32 = taskbar::TOP + 0.035;
const MINI_BEHIND: f32 = 0.3;
const MINI_TILT: f32 = 16.;
/// The pill under one, in mockup pixels, and how far its middle is below the
/// window.
const MINI_PILL: f32 = 290.;
const MINI_DROP: f32 = 0.042;
/// A window pulled down from the desktop flies to its spot this long.
const PULL: f32 = 0.6;
/// A seat is left once they are this far from its edges, and one this near is
/// sat down in without pointing at it.
const LEAVES: f32 = 0.6;
const REACH: f32 = 0.8;
/// Changing seats is a blink: this long, and dark at this share of it, when
/// the room is swapped. Nobody is carried through the room.
const BLINK: f32 = 0.36;
const SHUT: f32 = 0.4;
/// Who falls into the water sees all color drain away, for as long as this. Then
/// a word comes up before them, over so long, and in the end they are back in
/// their seat.
const DRAIN: f32 = 0.5;
const WORD: [f32; 2] = [0.45, 0.35];
const LIES: f32 = 3.2;
/// The word's strip in mockup pixels, and how far from them it hangs.
const STRIP: [f32; 2] = [2600., 330.];
const BLOOD: [f64; 4] = [0.86, 0.09, 0.11, 1.];
const AWAY: f32 = 2.6;
/// Who walks into another part of a room has the film follow them there: it
/// goes dark on one screen and comes on on the other.
const CARRY: f32 = 0.6;
/// The panel: the picker, the lobby's card and who we are, side by side. The
/// seats of a room are behind the picker's button. A guest has nothing to pick
/// but a seat, so they have those in its place.
const HEIGHT: f32 = lobby::HEIGHT;
const PICKER: f32 = 236.;
/// Where its last row is.
const BOTTOM: f32 = HEIGHT - 44.;
/// What the picker has room for between its edges.
const INSET: f32 = 12.;
const INNER: f32 = PICKER - 2. * INSET;
const GAP: f32 = 10.;
const TILT: f32 = 10.;
/// A seat someone else has, in the color of the screen on the plan.
const TAKEN: [f64; 4] = [1., 0.85, 0.6, 0.6];
/// One's own, for as long as one walks about.
const LEFT: [f64; 4] = [1., 1., 1., 0.55];

/// What the picker shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Side {
    Scenes,
    /// The room's seats, or the screen's size and curve without a room.
    Seats,
    /// The settings of our own lobby.
    Host,
}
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
    /// How large the avatar is that they look out of, which everything in a
    /// room is seen from: they are in its place, with its eyes.
    pub build: Build,
    blink: Tween,
    /// They sit down, and once it is dark the world comes round to them.
    turns: bool,
    /// The part of the room the film is on in and the one it was on in before,
    /// and how far it has got from there, 0 to 1.
    film: [usize; 2],
    carried: Tween,
    /// How much of the way from the center point to their head whoever is
    /// seated still has: facing them brings the center point there.
    aside: Tween,
    /// Where the left stick pushes, right and forward, and whether it is for
    /// walking until it rests again.
    push: [f32; 2],
    strides: Option<bool>,
    /// They hold the stick down, to run.
    runs: bool,
    /// What of the room's items they have on: `World::items`.
    item: Option<usize>,
    /// How those look, and of which room they are.
    pub items: Vec<Arc<Mesh>>,
    stocked: Option<World>,
    /// How far the time that waves go by is ahead of the shell's own.
    tides: Option<f32>,
    /// Where their hands point.
    points: [Option<Matrix>; 2],
    immersion: Tween,
    tab: Tab,
    pub side: Side,
    /// The taskbar has been called back with X.
    pub menu: bool,
    /// Where the taskbar was moved to on the desktop, for after theater.
    desk: Matrix,
    size: i32,
    zoom: Tween,
    curve: bool,
    bend: Tween,
    lights: bool,
    house: Tween,
    glow: bool,
    /// Something plays, in a lobby for its host, and the room keeps quiet.
    plays: bool,
    spill: Tween,
    pub glowing: Option<Glow>,
    pub cinema: services::Cinema,
    /// How loud what is on the screen is, for us alone.
    pub volume: Volume,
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
/// In steps of a tenth. It is remembered.
pub struct Volume {
    steps: i32,
    path: Option<PathBuf>,
    /// What was last asked of the companion.
    told: u8,
}
#[derive(Serialize, Deserialize)]
struct Kept {
    volume: i32,
}
impl Default for Volume {
    fn default() -> Self {
        Self {
            steps: LOUDEST,
            path: None,
            told: 100,
        }
    }
}
impl Volume {
    pub fn load(&mut self, path: PathBuf) {
        let read = std::fs::read(&path).ok();
        let kept = read.and_then(|v| serde_json::from_slice::<Kept>(&v).ok());
        self.steps = kept.map_or(LOUDEST, |v| (v.volume / LOUDEST).clamp(0, LOUDEST));
        self.path = Some(path)
    }
    fn step(&mut self, by: i32) {
        self.steps = (self.steps + by).clamp(0, LOUDEST);
        if let Some(path) = &self.path {
            let volume = i32::from(self.percent());
            crate::files::save(path, &Kept { volume })
        }
    }
    pub fn percent(&self) -> u8 {
        (self.steps * LOUDEST) as u8
    }
}
/// A seat, and where the head of whoever took it was from the center point.
/// The room stands so that the seat's eyes are theirs: someone who sits lower
/// than the desktop would else look at the chairs in front. Once they have got
/// up it stands so for wherever they have walked, and the seat is still theirs
/// until they have left it.
#[derive(Clone, Copy, Debug)]
struct Seated {
    seat: usize,
    head: [f32; 3],
    walk: Option<Walk>,
    left: bool,
    /// Where the word hangs that they have before them once they fell.
    word: Option<Matrix>,
}
pub struct Mini {
    pub id: Id,
    /// The size it has on the desktop, which it gets back.
    normal: [i32; 2],
    /// It came from the layout, and goes back to its spot there.
    pulled: bool,
    /// 0 at its spot on the desktop, 1 above the taskbar.
    down: Tween,
    /// 1 once it has gone into its icon on the taskbar: minimized.
    away: Tween,
}
impl Mini {
    /// How much of its place beside the others it takes.
    fn takes(&self, now: f32) -> f32 {
        1. - self.away.value(now).clamp(0., 1.)
    }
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
                left: false,
                word: None,
            }; 2],
            build: Build::default(),
            blink: Tween::at(1.),
            turns: false,
            aside: Tween::at(1.),
            film: [0; 2],
            carried: Tween::at(1.),
            push: [0.; 2],
            strides: None,
            runs: false,
            item: None,
            items: vec![],
            stocked: None,
            tides: None,
            points: [None; 2],
            immersion: Tween::at(1.),
            tab: Tab::Rooms,
            side: Side::Scenes,
            menu: false,
            desk: Pose::IDENTITY,
            size: 0,
            zoom: Tween::default(),
            curve: false,
            bend: Tween::default(),
            lights: false,
            house: Tween::default(),
            glow: true,
            plays: false,
            spill: Tween::at(1.),
            glowing: None,
            cinema: Default::default(),
            volume: Volume::default(),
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
    /// is level even when that leans back.
    pub fn world(&self, now: f32, mut stands: Facing) -> Option<Room> {
        let amount = self.amount(now) * self.immersion.value(now);
        let (seat, blink) = self.seated(now);
        let eyes = Pose(self.room.seat_frame(seat.seat));
        let rest = &self.room.plan().seats[seat.seat].rest;
        let [x, y, z] = self.build.eyes_in(rest);
        let mut viewer = eyes.translate_local(x, y, z);
        if let Some(walk) = seat.walk {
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
            // Whoever is small is so because all else is large.
            frame: Pose(stands.upright())
                .then(Pose(Pose(viewer).inverse()).times(1. / self.build.small)),
            blink,
            drained: self.fallen(now, 0., DRAIN),
            tide: self.tide(now),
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
        let taken = Seated {
            seat,
            head,
            walk: None,
            left: false,
            word: None,
        };
        self.seat = [taken, before];
        self.item = None
    }
    /// The time that waves go by. Tests have the shell's.
    pub fn tide(&self, now: f32) -> f32 {
        now + self.tides.unwrap_or(0.)
    }
    /// We, while we are up.
    #[cfg(test)]
    pub(super) fn walk(&self) -> Option<&Walk> {
        self.seat[0].walk.as_ref()
    }
    pub(super) fn walks(&mut self) -> Option<&mut Walk> {
        self.seat[0].walk.as_mut()
    }
    pub fn item(&self) -> Option<usize> {
        self.item.filter(|_| self.active() && self.stood())
    }
    /// Have what can be taken along in the room to draw.
    fn stock(&mut self, gpu: Option<&Arc<Gpu>>) {
        let Some(gpu) = gpu.filter(|_| self.stocked != Some(self.room)) else {
            return;
        };
        self.stocked = Some(self.room);
        let items = self.room.items().iter();
        // Without them one still floats.
        self.items = items.filter_map(|i| self.room.item(gpu, i).ok()).collect()
    }
    /// How far whoever fell into the water has got with something that begins
    /// and takes this many seconds, from 0 to 1.
    fn fallen(&self, now: f32, begins: f32, takes: f32) -> f32 {
        let fell = self.seated(now).0.walk.and_then(|w| w.fell());
        fell.map_or(0., |t| Ease::InOut.at(((t - begins) / takes).clamp(0., 1.)))
    }
    /// Whoever has lain in the water for long enough is back where they came
    /// from: in their seat, or beside it if it is someone else's by now.
    fn wake(&mut self, now: f32, free: bool, head: [f32; 3]) {
        let Seated { seat, walk, .. } = self.seat[0];
        // Rounding, which the browser has another of, takes no frame more.
        if walk.and_then(|w| w.fell()).is_none_or(|t| t < LIES - 1e-4) {
            return;
        }
        self.sit(now, seat, head);
        self.turns = free;
        // Whoever still holds the stick does not go right back.
        self.strides = Some(false);
        if !free {
            let ground = &self.room.plan().ground;
            let tall = self.build.tall();
            self.seat[0].walk = Some(Walk::beside(ground, self.room.seat_frame(seat), tall));
            self.seat[0].left = true
        }
        self.blink = Tween::default();
        self.blink.set(now, 1., BLINK, Ease::InOut)
    }
    /// The room stands from now on so that their real `head` is where it is
    /// in it, which moves nothing. That is where they are, in the room.
    fn settle(&mut self, now: f32, head: Matrix, stands: Facing) -> Option<[f32; 3]> {
        let room = self.world(now, stands)?;
        let at = Pose(Pose(head).within(room.frame)).origin();
        let head = Pose(head).origin();
        self.seat[0].head = std::array::from_fn(|i| head[i] - stands.center[i]);
        self.aside = Tween::at(1.);
        Some(at)
    }
    /// Get up, once the room is there.
    fn rise(&mut self, now: f32, head: Option<Matrix>, stands: Facing) {
        let there = self.active() && self.amount(now) * self.immersion.value(now) == 1.;
        if self.stood() || !there || self.immersion.target() == 0. || self.blink.value(now) < 1. {
            return;
        }
        let seat = self.room.seat_frame(self.seat[0].seat);
        let from = head.and_then(|head| self.settle(now, head, stands));
        let from = from.unwrap_or(Pose(seat).origin());
        self.seat[0].walk = Some(Walk::begin(
            &self.room.plan().ground,
            seat,
            from,
            self.build.tall(),
        ))
    }
    /// They look out of another avatar.
    pub fn grow(&mut self, build: Build) {
        if self.build != build {
            self.build = build;
            for seated in &mut self.seat {
                if let Some(walk) = &mut seated.walk {
                    walk.grow(build.tall())
                }
            }
        }
    }
    /// As tall as whoever stands, however they hold their head now.
    fn stretch(&mut self, now: f32, head: Option<Matrix>, stands: Facing) {
        if self.seat[0]
            .walk
            .is_none_or(|w| w.jumps() || w.risen() < 1.)
        {
            return;
        }
        if let Some(at) = head.and_then(|head| self.settle(now, head, stands))
            && let Some(walk) = &mut self.seat[0].walk
        {
            walk.at = at
        }
    }
    /// Off the floor, or first out of the seat.
    pub fn jump(&mut self, now: f32, head: Option<Matrix>, stands: Facing) {
        match &mut self.seat[0].walk {
            Some(walk) => walk.jump(),
            None => self.rise(now, head, stands),
        }
    }
    pub fn jumps(&self) -> bool {
        self.seat[0].walk.is_some_and(|w| w.jumps() || w.floats())
    }
    /// In a room with the taskbar away, the buttons are for getting about.
    pub fn roams(&self) -> bool {
        self.watching() && self.immersion.target() > 0.
    }
    /// Whether they have got up from their seat.
    pub fn stood(&self) -> bool {
        self.seat[0].walk.is_some()
    }
    /// Whether they have walked away from their seat, so that it is anyone's.
    pub fn left(&self) -> bool {
        self.seat[0].left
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
        let plan = self.room.plan();
        let shown = self.active() && self.immersion.target() > 0.;
        if walk::pushed(push) {
            self.rise(now, head, stands)
        }
        if self.tides.is_none() && !cfg!(test) {
            self.tides = Some(crate::environment::tide() - now)
        }
        let (tide, items) = (self.tide(now), self.room.items());
        // Whose waist is lower sits higher out of the water.
        let buoy =
            (self.item.and_then(|i| items[i].floats)).map(|f| f + self.build.waist() - WAIST);
        let fast = if self.runs { walk::RUN } else { 1. };
        if shown
            && let Some(head) = head
            && let Some(room) = self.world(now, stands)
            && let Seated {
                seat,
                walk: Some(walk),
                left,
                word,
                ..
            } = &mut self.seat[0]
        {
            let real = head;
            let head = Pose(Pose(head).within(room.frame)).squared();
            let [x, _, z] = Pose(head).origin();
            let aside = [x - walk.at[0], z - walk.at[2]];
            let push = walk::push(push, head).map(|v| v * fast);
            (walk.tide, walk.buoy) = (tide, buoy);
            walk.update(&plan.ground, push, aside, since);
            let at = [walk.at[0] + aside[0], walk.at[2] + aside[1]];
            *left |= plan.seats[*seat].away(at) > LEAVES;
            if walk.fell().is_some() && word.is_none() {
                // Level before them, however they look, and there it stays.
                let [x, z] = walk::push([0., 1.], real);
                let [a, b, c] = Pose(real).origin();
                let at = [a + AWAY * x, b, c + AWAY * z];
                *word = Some(Pose::aimed(at, x.atan2(-z), 0.))
            }
        }
        let part = self.part(now);
        if part != self.film[0] {
            self.film = [part, self.film(now).0];
            self.carried = Tween::at(1.);
            // While a seat is changed the room is dark anyway, and in some the film
            // is on wherever one goes.
            if self.blink.value(now) == 1. && plan.parts[part].copies.is_empty() {
                self.carried = Tween::default();
                self.carried.set(now, 1., CARRY, Ease::InOut)
            }
        }
    }
    /// Whether they are in the dark on their way to a seat, which happens once
    /// for each: their head is the center point from now on.
    pub fn lands(&mut self, now: f32) -> bool {
        let lands = self.turns && self.blink.value(now) >= SHUT;
        if lands {
            self.turns = false;
            self.seat[0].head = [0.; 3];
            self.aside = Tween::at(1.)
        }
        lands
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
            plays: self.plays,
        }
    }
    /// Whoever watches together sits in a room: the last they were in.
    pub fn indoors(&mut self, now: f32, head: [f32; 3]) {
        if self.immersion.target() == 0. {
            self.click(now, Btn::Scene(Scene::Room(self.room)), head)
        }
    }
    /// Have the room as the host has it.
    pub fn follow(&mut self, now: f32, to: crate::lobby::wire::Room, head: [f32; 3]) {
        let is = self.room();
        self.plays = to.plays;
        let time = to.time.clamp(0., 2.);
        // One from before all lobbies were in a room may have none.
        let world = to.world.or(is.world).unwrap_or(self.room);
        for (differs, b) in [
            (is.world != Some(world), Btn::Scene(Scene::Room(world))),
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
    /// Whether this of what the room has goes round the waist.
    pub fn ring(&self, item: Option<usize>) -> bool {
        item.and_then(|i| self.room.items().get(i))
            .is_some_and(|i| i.floats.is_some())
    }
    /// How whoever has this seat holds themselves with their head at `head`
    /// from its eyes, while there is a room.
    pub fn stance(&self, seat: usize, body: &crate::lobby::wire::Body) -> Option<Stance> {
        let plan = self.room.plan();
        let there = self.immersion.target() > 0.;
        let taken = plan.seats.get(seat).filter(|_| there)?;
        let head = body.head.filter(|_| body.stands);
        Some(head.map_or(Stance::Seated(taken.rest), |head| {
            let [x, _, z] = Pose(self.room.seat_frame(seat)).apply(Pose(head).origin());
            let under = plan.ground.under([x, z]).map(|floor| taken.eye[1] - floor);
            // Their feet come along, drawn up a little.
            let over = |floor: f32| head[1][3] + floor - walk::STANDS;
            let hung = |over: f32| {
                let (air, up) = walk::hangs(over);
                let floor = walk::STANDS + over - head[1][3] - up;
                Stance::Standing { floor, air }
            };
            match under {
                Some(floor) if body.jumps && over(floor) > 0. => hung(over(floor)),
                Some(floor) => Stance::on(floor),
                None => hung(1.),
            }
        }))
    }
    /// Where the head would be, from the eyes of their seat, of someone as tall
    /// as people are who holds it like this in their place: what others are told, who
    /// see an avatar do as whoever is in it does. `stance` goes back from that.
    pub fn human(&self, [x, y, z]: [f32; 3]) -> [f32; 3] {
        let small = self.build.small;
        let there = self.immersion.target() > 0.;
        let seat = self.seat();
        let taken = &self.room.plan().seats[seat];
        if there && !self.stood() {
            let eyes = self.build.eyes_in(&taken.rest);
            return std::array::from_fn(|i| ([x, y, z][i] - eyes[i]) / small);
        }
        let floor = if there {
            let [x, _, z] = Pose(self.room.seat_frame(seat)).apply([x, y, z]);
            let under = self.room.plan().ground.under([x, z]);
            under.map(|floor| taken.eye[1] - floor)
        } else {
            Some(lobby::FLOOR)
        };
        [x, walk::human(y, floor, small, self.jumps()), z]
    }
    pub fn house_lights(&self, now: f32) -> f32 {
        let left = LIGHTS_DOWN + (LIGHTS_UP - LIGHTS_DOWN) * self.house.value(now);
        1. - self.amount(now) * (1. - left)
    }
    /// `head` is where the user's is from the center point.
    pub fn click(&mut self, now: f32, b: Btn, head: [f32; 3]) {
        match b {
            Btn::Tab(tab) => self.tab = tab,
            Btn::Side(side) => self.side = side,
            Btn::Scene(Scene::Ambient(e)) => {
                self.environment = e;
                self.immersion.toggle(now, false, CURVE_TIME, Ease::InOut)
            }
            Btn::Scene(Scene::Room(room)) => {
                if self.room != room {
                    let plan = room.plan();
                    for seated in &mut self.seat {
                        (seated.seat, seated.walk) = (plan.home, None);
                        (seated.left, seated.word) = (false, None)
                    }
                    self.film = [plan.seats[plan.home].part; 2];
                    self.carried = Tween::at(1.);
                    self.item = None
                }
                self.room = room;
                self.immersion.toggle(now, true, CURVE_TIME, Ease::InOut)
            }
            Btn::TimeOfDay(time) => self.daylight.set(now, time.phase(), 1.5, Ease::InOut),
            Btn::Seat(seat) if seat < self.room.plan().seats.len() => {
                if seat != self.seat[0].seat || self.stood() {
                    self.sit(now, seat, head);
                    self.turns = true;
                    self.blink = Tween::default();
                    self.blink.set(now, 1., BLINK, Ease::InOut)
                }
            }
            Btn::Item(item) if item < self.room.items().len() && self.stood() => {
                self.item = (self.item != Some(item)).then_some(item)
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
            Btn::Volume(by) => self.volume.step(by),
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
            // Others are still here to watch whatever is next.
            if t.active() && r.desktop.shell.lobby.together() {
                take_out(r)
            } else {
                exit(r)
            }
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
    if !s.theater.active() {
        s.theater.desk = s.dock.target()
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
    r.minimize(id, false);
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
        away: Tween::default(),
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
    s.theater.cinema.active = false;
    s.send(Request::Screen { pid: None });
    call(&mut r.desktop)
}
/// Have the taskbar, before whoever calls it and wherever they look.
pub fn call(d: &mut Desktop) {
    if d.shell.theater.menu {
        return;
    }
    d.shell.theater.menu = true;
    if let Some(to) = d.shell.head.and_then(Facing::toward) {
        let at = Pose(to.frame()).within(d.layout.frame());
        grab::bring(&mut d.shell, d.now, at)
    }
}
/// Sit down in the chair they stand at, or get up from the one they are in.
/// With no chair near, they stand as tall as they do.
pub fn sit_or_stand(r: &mut Registry) {
    let d = &mut r.desktop;
    let (now, head, stands) = (d.now, d.shell.head, d.layout.stands());
    let t = &mut d.shell.theater;
    let Some(walk) = t.seat[0].walk else {
        return t.rise(now, head, stands);
    };
    if walk.risen() < 1. || walk.jumps() {
        return;
    }
    let at = (t.world(now, stands).zip(head)).map_or(walk.at, |(room, head)| {
        Pose(Pose(head).within(room.frame)).origin()
    });
    let at = [at[0], at[2]];
    // What lies there to be taken comes first.
    let there = |item: &Item| {
        item.piles
            .iter()
            .any(|&[x, z, r]| (at[0] - x).hypot(at[1] - z) < r + REACH)
    };
    if let Some(i) = t.room.items().iter().position(there) {
        return click(r, Btn::Item(i));
    }
    let (plan, lobby) = (t.room.plan(), &d.shell.lobby);
    let near = (plan.seats.iter().enumerate())
        .map(|(i, seat)| (i, seat.away(at), seat.middle().0))
        .filter(|&(i, away, middle)| away < REACH && !lobby.taken(i) && !plan.between(at, middle))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    match near {
        Some((i, ..)) => click(r, Btn::Seat(i)),
        None => t.stretch(now, head, stands),
    }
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
    // It leaves from where it is, also when that is the taskbar.
    r.minimize(id, false);
    let t = &r.desktop.shell.theater;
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
        away: Tween::default(),
    });
    r.request_size(id, MINI_SIZE[0], MINI_SIZE[1])
}
/// Minimize windows that stand beside the screen: each goes into its icon on
/// the taskbar, and is minimized on the desktop too. Whether any did.
pub fn put_away(r: &mut Registry, ids: &[Id]) -> bool {
    let now = r.desktop.now;
    let mut any = false;
    for &id in ids {
        let t = &mut r.desktop.shell.theater;
        if let Some(m) = t.mini.iter_mut().find(|m| m.id == id) {
            m.away.set(now, 1., stage::MINIMIZE, Ease::InOut);
            r.minimize(id, true);
            any = true
        }
    }
    if any && r.focused().is_none() {
        r.command(Command::Focus(r.desktop.shell.theater.screen))
    }
    any
}
/// Bring one of them back.
fn bring_back(r: &mut Registry, id: Id) {
    let now = r.desktop.now;
    let t = &mut r.desktop.shell.theater;
    if let Some(m) = t.mini.iter_mut().find(|m| m.id == id) {
        m.away.set(now, 0., stage::MINIMIZE, Ease::InOut)
    }
    r.minimize(id, false)
}
/// Bring an app's windows open on the desktop down into theater beside the
/// screen, and those back that were minimized there. The first of them has
/// the focus, or the screen if that is all the app has.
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
    for &id in ids {
        if r.desktop.shell.theater.is_mini(id) {
            bring_back(r, id)
        }
    }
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
            away: Tween::default(),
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
    let desk = s.theater.desk;
    s.dock.set(now, desk, EXIT, Ease::InOut);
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
/// everything else. Where the hands point is kept, for the chairs.
pub fn stride(r: &mut Registry, mut sample: Sample, over: Option<Id>) -> Sample {
    let s = &mut r.desktop.shell;
    s.theater.points = sample.poses;
    // An open panel keeps the laser from what is behind it.
    let over = over.filter(|_| !s.holds());
    let busy = s.radial.engaged
        || sample.radial.contains(&true)
        || sample.grips.contains(&true)
        || matches!(
            s.open,
            Some(Panel::Launcher | Panel::Activity | Panel::Dressing)
        )
        // It has the sticks even while something else borrows them.
        || s.camera.flies();
    let t = &mut s.theater;
    let [x, y] = sample.sticks[0];
    let push = [x, -y];
    t.push = [0.; 2];
    t.runs = sample.buttons[crate::registry::Action::Run as usize] && t.roams();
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
    let loud = d.shell.theater.volume.percent();
    if std::mem::replace(&mut d.shell.theater.volume.told, loud) != loud {
        d.shell.send(Request::Volume(loud))
    }
    d.shell.theater.stock(d.shell.gpu.as_ref());
    let t = &mut d.shell.theater;
    if t.asking.target() == 0. && t.asking.value(d.now) == 0. {
        t.prompt = None
    }
    t.trade.take_if(|t| t.along.value(d.now) >= 1.);
    t.stroll(d.now, since, t.push, d.shell.head, d.layout.stands());
    let (head, free) = (aside(d), !d.shell.lobby.taken(d.shell.theater.seat()));
    let t = &mut d.shell.theater;
    t.wake(d.now, free, head);
    if let Some(to) = d.shell.head.and_then(Facing::toward)
        && t.lands(d.now)
    {
        super::turn(d, to)
    }
    let t = &mut d.shell.theater;
    if t.open && !t.active() && t.amount(d.now) == 0. {
        (t.open, t.screen) = (false, None);
        // Windows opened in theater take their place on the desktop, and
        // those pulled down from it are back in theirs.
        for m in t.mini.drain(..) {
            if let Some(w) = r.windows.get(&m.id).filter(|_| !m.pulled) {
                d.layout.set_size(m.id, m.normal);
                if w.minimized {
                    d.layout.hide(m.id)
                }
            }
        }
    }
}
/// Have the room heard by itself while nothing plays, wherever that is. In a
/// lobby it keeps quiet for all of them at once.
pub fn ambience(d: &mut Desktop) {
    let s = &mut d.shell;
    if !s.lobby.guest() {
        // A game says only by its sound that it runs, and a film without any only
        // by its player.
        s.theater.plays = s.heard || s.now.players.iter().any(|p| p.playing)
    }
    let t = &s.theater;
    let there = t.active() && t.immersion.target() > 0.;
    let place = acoustics::named(t.room, t.part(d.now)).filter(|_| there);
    let sound = place.and_then(acoustics::of);
    let bed = crate::ambience::Bed {
        name: sound.and_then(|s| s.ambience),
        // Whoever has it quiet wants it quiet.
        loud: if t.plays {
            0.
        } else {
            f32::from(t.volume.percent()) / 100.
        },
    };
    if let Some(ambience) = &mut s.ambience {
        ambience.tell(bed)
    }
    super::splash::sound(d)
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
        Some(room) => (
            room.frame,
            1. - (1. - room.blink * room.amount) * (1. - gone),
        ),
        None => (l.frame(), 0.),
    };
    let ambient = l.room(stance(0., RISE, DEPTH, 0.));
    // Fit the picture inside the proscenium, including 4:3 films.
    let fit = 2. * half_width.min(half_height * aspect);
    Hang {
        pose: Pose(ambient).blend(Pose(Pose(hall).then(screen.pose())).squared(), immersion),
        width: t.width(now) + (fit * Pose(hall).scale() - t.width(now)) * immersion,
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
                // The environment and its halo stand on the ground.
                let v = Pose(Pose(w.transform).within(l.ground())).origin();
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
            // The others close up when one is minimized.
            let takes = |m: &[Mini]| m.iter().map(|m| m.takes(now)).sum::<f32>();
            let offset = takes(&t.mini[..i]) + (m.takes(now) - takes(&t.mini)) / 2.;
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
            let away = m.away.value(now);
            if away > 0. {
                // Into its icon whole, where the desktop has only its pill go.
                let (to, wide) = taskbar::icon_of(d, id).unwrap_or((shelf, 0.));
                w.transform = Pose(w.transform).blend(to, away);
                w.scale = (MINI_WIDTH + (wide - MINI_WIDTH) * away) / natural;
                w.opacity = shelf_alpha * (1. - Ease::Out.at((away - 0.7) / 0.3))
            }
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
/// Its surface's key.
pub const BLANK: &str = "blank";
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
    let mut spec = c.finish(BLANK, hung.pose, alpha);
    spec.scale = hung.width / (size[0] * UNIT);
    spec.solid = false;
    if hung.immersion > 0.5 {
        spec.order = ZOrder::Room
    }
    Some(spec)
}
/// What whoever fell into the water reads, on a dark strip that ends far to
/// their sides.
pub fn word(t: &Theater, now: f32) -> Option<Spec> {
    let (seated, blink) = t.seated(now);
    let k = t.fallen(now, WORD[0], WORD[1]);
    let [w, h] = STRIP;
    let mut c = Canvas::new(w, h);
    // Its edges fade over a pixel or two, as nothing else smooths them.
    c.fill([4., 4., w - 8., h - 8.], 0., [0., 0., 0., 0.55]);
    c.shout([0., 0., w, h], "WASTED", 240., Ink::Color(BLOOD));
    let mut spec = c.finish("wasted", seated.word?, k * (1. - blink) * t.amount(now));
    // It settles as it comes.
    spec.scale = 1.12 - 0.12 * k;
    spec.order = ZOrder::Word;
    spec.solid = false;
    (k > 0.).then_some(spec)
}
/// The fullscreen prompt, the pills of windows opened in theater, an empty
/// screen and the word for a fall.
pub fn extras(r: &Registry, out: &mut Vec<Spec>) {
    let d = &r.desktop;
    let t = &d.shell.theater;
    out.extend(blank(d));
    out.extend(word(t, d.now));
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
    for m in &t.mini {
        let id = &m.id;
        if let Some(w) = r.windows.get(id)
            && w.opacity > 0.
        {
            // The same pill as on the desktop.
            let [wide, high] = chrome::PILL.map(|v| v as f32 / chrome::PILL[0] as f32 * MINI_PILL);
            let mut c = Canvas::new(wide, high);
            c.pill([0., 0., wide, high], chrome::label(w));
            for (control, r) in chrome::pill_buttons(wide) {
                let b = match control {
                    chrome::Control::Minimize => Btn::Minimize(*id),
                    chrome::Control::Theater => Btn::Swap(*id),
                    _ => Btn::Close(*id),
                };
                c.hit(r, r[3] / 2., b)
            }
            let below = w.geometry.size.h as f32 * M * w.scale / 2. + MINI_DROP;
            let pose = Pose(w.transform).translate_local(0., -below, 0.005);
            // It comes once its window is there, and goes before that does.
            let there = (t.trade.as_ref()).map_or(1., |t| t.along.value(d.now).powi(4));
            let there = there * m.takes(d.now).powi(4);
            let mut pill = c.finish(&format!("mini.{id}"), pose, w.opacity * there);
            pill.owner = Some(*id);
            if w.minimized {
                pill.regions.clear()
            }
            out.push(pill)
        }
    }
    chairs(r, out)
}
/// The chairs that hands point at can be sat in, once they have stood up or
/// the taskbar is out: while they watch, nothing comes up over the picture, and
/// a panel has the pointer to itself. What stands in front of the room is what
/// is meant, though a chair may be nearer.
fn chairs(r: &Registry, out: &mut Vec<Spec>) {
    let d = &r.desktop;
    let (t, m) = (&d.shell.theater, &d.shell.lobby);
    let free = !d.shell.holds() && (t.stood() || !t.watching());
    let Some(frame) = lobby::frame(d).filter(|_| free) else {
        return;
    };
    let viewer = Pose(d.shell.head.unwrap_or_else(|| lobby::own(d))).origin();
    let plan = t.room.plan();
    let seats = &plan.seats;
    // Whoever sits points out over their own chair.
    let own = (!t.stood()).then_some(t.seat[0].seat);
    let mut found = None;
    for ray in t.points.into_iter().flatten() {
        let within = Pose(ray).within(frame);
        let Some((i, distance)) = met(seats, own, within) else {
            continue;
        };
        let screen = &plan.parts[t.film[0]].screen;
        let [half_wide, half_high] = screen.half.map(|v| v * (1. + 2. * AROUND));
        let film = (Pose(within).ray_plane(screen.pose())).is_some_and(|(_, at)| {
            (at[0] as f32).abs() < half_wide && (at[1] as f32).abs() < half_high
        });
        let mut beside = r
            .windows
            .iter()
            .filter(|(id, _)| t.is_mini(**id) && r.reachable(**id));
        let other =
            touch(out, ray).is_some() || beside.any(|(_, w)| w.placement().hit(ray).is_some());
        // Not one in the next room.
        let from = Pose(within).origin();
        let hidden = plan.between([from[0], from[2]], seats[i].middle().0);
        if other || film || hidden || found == Some(i) || distance > FARTHEST || m.taken(i) {
            continue;
        }
        found = Some(i);
        // It stands over the cushion.
        let ([x, z], [wide, _]) = seats[i].middle();
        let at = [x, seats[i].eye[1] - seats[i].rest.cushion + OVER, z];
        let place = (frame, viewer, at, wide);
        out.push(pill(
            place,
            SIT,
            (Glyph::Seat, "Sit"),
            format!("chair.{i}"),
            Btn::Seat(i),
        ))
    }
    if t.stood() {
        piles(r, frame, viewer, out)
    }
}
/// The same over what lies there to be taken along, or to be put back to.
fn piles(r: &Registry, frame: Matrix, viewer: [f32; 3], out: &mut Vec<Spec>) {
    let d = &r.desktop;
    let t = &d.shell.theater;
    let ground = &t.room.plan().ground;
    for (i, item) in t.room.items().iter().enumerate() {
        let over = t.points.into_iter().flatten().find_map(|ray| {
            let within = Pose(ray).within(frame);
            let all = item.piles.iter().filter_map(|&[x, z, r]| {
                let floor = ground.floor([x + r + 0.1, z]);
                let sides = [[x - r, x + r], [floor, floor + item.high], [z - r, z + r]];
                Some(([x, z, r], through(sides, within)?))
            });
            let near = all.min_by(|a, b| a.1.total_cmp(&b.1))?;
            let beside = (r.windows.iter())
                .filter(|(id, _)| t.is_mini(**id) && r.reachable(**id))
                .any(|(_, w)| w.placement().hit(ray).is_some());
            (near.1 < FARTHEST && !beside && touch(out, ray).is_none()).then_some(near.0)
        });
        let Some([x, z, r]) = over else { continue };
        let (glyph, says) = if t.item == Some(i) {
            (Glyph::Close, &item.leave)
        } else {
            (Glyph::Plus, &item.take)
        };
        let at = [x, ground.floor([x + r + 0.1, z]) + item.high * 0.6, z];
        let place = (frame, viewer, at, 2. * r);
        out.push(pill(
            place,
            TAKE,
            (glyph, says),
            format!("item.{i}"),
            Btn::Item(i),
        ))
    }
}
/// A pill over something in the room that is so wide, toward whoever looks.
fn pill(
    (frame, viewer, at, wide): (Matrix, [f32; 3], [f32; 3], f32),
    [w, h]: [f32; 2],
    (glyph, says): (Glyph, &str),
    key: String,
    b: Btn,
) -> Spec {
    let up = Pose(frame).axis(1);
    let at = Pose(frame).apply(at);
    let to: [f32; 3] = std::array::from_fn(|i| viewer[i] - at[i]);
    let away = crate::geom::dot(to, to).sqrt();
    let near = (wide * Pose(frame).scale() / 2.).min(away / 2.) / away;
    let at = Pose::aimed(std::array::from_fn(|i| at[i] + to[i] * near), 0., 0.);
    let pose = Pose(at).facing(viewer, up);
    let mut c = Canvas::new(w, h);
    c.fill([0., 0., w, h], h / 2., GLASS);
    c.glyph(glyph, [14., 0., 20., h], 20., Ink::Bright);
    c.line([42., 0., w - 50., h], says, 15., Ink::Bright);
    // Only this is pressed, and not all of what it is over.
    c.hit([0., 0., w, h], h / 2., b);
    let mut pill = c.finish(&key, pose, 1.);
    pill.scale = tags::size(away);
    pill.solid = false;
    pill.order = ZOrder::Raised;
    pill
}
/// The first chair that a ray in the room meets below its shoulders, from
/// outside of it, and how far along it is. It goes through the one it is
/// pointed from.
fn met(seats: &[Seat], own: Option<usize>, ray: Matrix) -> Option<(usize, f32)> {
    let along = |seat: &Seat| {
        let (middle, size) = seat.middle();
        let floor = seat.eye[1] - seat.rest.feet;
        let reach = |at: f32, size: f32| [at - size / 2., at + size / 2.];
        let sides = [
            reach(middle[0], size[0]),
            [floor, seat.eye[1] - 0.25],
            reach(middle[1], size[1]),
        ];
        through(sides, ray)
    };
    let others = (seats.iter().enumerate()).filter(|(i, _)| Some(*i) != own);
    others
        .filter_map(|(i, seat)| Some((i, along(seat)?)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
}
/// How far along a ray a box between these is, if it is met from outside.
fn through(sides: [[f32; 2]; 3], ray: Matrix) -> Option<f32> {
    let (from, back) = (Pose(ray).origin(), Pose(ray).axis(2));
    let (mut enter, mut leave) = (0f32, f32::INFINITY);
    for (i, side) in sides.into_iter().enumerate() {
        let to = side.map(|v| (v - from[i]) / -back[i]);
        enter = enter.max(to[0].min(to[1]));
        leave = leave.min(to[0].max(to[1]))
    }
    (enter > 0. && enter < leave).then_some(enter)
}
/// Where the lobby's card begins, where our own does, and all of it.
const LOBBY: f32 = PICKER + GAP;
const OWN: f32 = LOBBY + lobby::CARD + GAP;
const SIZE: [f32; 2] = [OWN + dressing::CARD[0], HEIGHT];
/// The panel's place and size, and where on it our own card begins, unless
/// something is typed there.
pub fn own(d: &Desktop) -> Option<(Matrix, [f32; 2], f32)> {
    let s = &d.shell;
    let pose = s.above(d, Panel::Theater, HEIGHT, TILT);
    (s.lobby.field.is_none()).then_some((pose, SIZE, OWN))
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
    let mut c = Canvas::new(SIZE[0], SIZE[1]);
    c.fill([0., 0., PICKER, HEIGHT], 22., GLASS);
    let room = t.immersion.target() > 0.;
    match t.side {
        _ if m.guest() => {
            if room {
                ticket(&mut c, t, m)
            } else {
                c.line([14., 11., 170., 16.], "Screen", 11.5, Ink::Dim)
            }
            volume(&mut c, t, [INSET, BOTTOM, INNER, 32.]);
            corner(&mut c, s)
        }
        Side::Host if m.hosting().is_some() => {
            heading(&mut c, "Host Settings");
            lobby::host(&mut c, m, [INSET, 40.], INNER, d.now)
        }
        Side::Seats if room => ticket(&mut c, t, m),
        Side::Seats => screen(&mut c, t, d.now),
        _ => {
            picker(&mut c, t, m);
            corner(&mut c, s)
        }
    }
    lobby::card(&mut c, m, &s.dressing, LOBBY);
    dressing::card(&mut c, &s.dressing, OWN);
    c.finish(Panel::Theater.key(), pose, a)
}
/// The camera, in the corner of the picker.
fn corner(c: &mut Canvas, s: &Shell) {
    camera::button(c, &s.camera, [PICKER - INSET - 34., 5., 34., 27.])
}
/// What the picker has given way to, and the way back to it.
fn heading(c: &mut Canvas, title: &str) {
    let back = [8., 6., 26., 26.];
    c.glyph(Glyph::Left, back, 21., Ink::Bright);
    c.hit(back, 9., Btn::Side(Side::Scenes));
    c.line([40., 6., INNER - 28., 26.], title, 13., Ink::Bright)
}
/// Without a room: the screen's size and curve.
fn screen(c: &mut Canvas, t: &Theater, now: f32) {
    let (left, wide) = (INSET, INNER);
    heading(c, "Screen");
    let size = format!("{:.1} m", WIDTH + t.size as f32 * STEP);
    control::step(c, [left, 40.], wide, "Size", &size, Btn::Size);
    let curve = if t.curve { "Curved" } else { "Flat" };
    let on = t.bend.value(now).clamp(0., 1.);
    control::tile(c, [left, 130.], wide, "Curve", curve, on, Btn::Curve)
}
/// The `i`th of so many side by side, together as wide as the picker has room for.
fn row(i: usize, count: usize, y: f32, h: f32) -> Rect {
    let wide = (INNER - (count - 1) as f32 * 8.) / count as f32;
    [INSET + i as f32 * (wide + 8.), y, wide, h]
}
/// Theater environments, as Rooms and Ambient tabs, the way to the seats, and
/// to the settings of our own lobby, and the light.
fn picker(c: &mut Canvas, t: &Theater, m: &lobby::State) {
    let there = t.immersion.target() > 0.;
    let name = |[x, y, w, h]: Rect| [x - 4., y + h, w + 8., 20.];
    // Together one sits somewhere, so there is nothing but rooms then.
    let (chosen, count) = if m.together() {
        (Tab::Rooms, 1)
    } else {
        (t.tab, 2)
    };
    for (i, (tab, label)) in [(Tab::Rooms, "Rooms"), (Tab::Ambient, "Ambient")]
        .into_iter()
        .enumerate()
        .take(count)
    {
        let r = [10. + i as f32 * 70., 5., 66., 27.];
        if chosen == tab {
            c.fill(r, 10., HI)
        }
        c.text(r, label, 13.);
        c.hit(r, 10., Btn::Tab(tab))
    }
    match chosen {
        Tab::Ambient => {
            let card = |i: usize| row(i % 3, 3, 38. + (i / 3) as f32 * 68., 46.);
            for (i, e) in Environment::ALL.into_iter().enumerate() {
                c.preview(card(i), e);
                if !there && t.environment == e {
                    c.ring(card(i))
                }
                c.text(name(card(i)), e.name(), 11.);
                c.hit(card(i), BUTTON_RADIUS, Btn::Scene(Scene::Ambient(e)))
            }
        }
        Tab::Rooms => {
            let card = |i: usize| row(i % 2, 2, 38. + (i / 2) as f32 * 74., 52.);
            for (i, room) in World::ALL.into_iter().enumerate() {
                let [x, y, w, h] = card(i);
                c.room_preview(card(i), room);
                c.fill([x + w - 30., y + 6., 24., 15.], 5., GLASS);
                c.text([x + w - 30., y + 6., 24., 15.], "3D", 9.5);
                if there && t.room == room {
                    c.ring(card(i))
                }
                c.text(name([x, y, w, h]), room.name(), 11.);
                c.hit(card(i), BUTTON_RADIUS, Btn::Scene(Scene::Room(room)))
            }
            if there && t.room.has_daylight() {
                daylight(c, t)
            }
        }
    }
    let label = if there {
        "Change Seat"
    } else {
        "Change Screen"
    };
    let ways = [(label, Side::Seats), ("Host Settings", Side::Host)];
    let count = 1 + m.hosting().is_some() as usize;
    for (i, (label, side)) in ways.into_iter().take(count).enumerate() {
        let r = row(i, count, 190., 34.);
        c.fill(r, BUTTON_RADIUS, HI);
        c.label(r, label, 12.5, Ink::Bright);
        c.hit(r, BUTTON_RADIUS, Btn::Side(side))
    }
    let mut x = INSET;
    for (label, wide, on, b) in [
        ("Lights", 52., t.lights, Btn::Lights),
        ("Glow", 46., t.glow, Btn::Glow),
    ] {
        let r = [x, BOTTOM, wide, 32.];
        let (color, ink) = if on {
            (WHITE, Ink::Dark)
        } else {
            (HI, Ink::Bright)
        };
        c.fill(r, BUTTON_RADIUS, color);
        c.label(r, label, 12., ink);
        c.hit(r, BUTTON_RADIUS, b);
        x += wide + 6.
    }
    volume(c, t, [x, BOTTOM, INSET + INNER - x, 32.])
}
/// How loud what is on the screen is here.
fn volume(c: &mut Canvas, t: &Theater, r: Rect) {
    let [x, y, w, h] = r;
    c.fill(r, BUTTON_RADIUS, HI);
    let value = match t.volume.percent() {
        0 => "Off".into(),
        percent => format!("{percent}%"),
    };
    c.text([x + 28., y, w - 56., h], value, 12.);
    for (x, glyph, by) in [(x, Glyph::Quieter, -1), (x + w - 30., Glyph::Louder, 1)] {
        let r = [x, y, 30., h];
        c.glyph(glyph, r, 17., Ink::Bright);
        c.hit(r, BUTTON_RADIUS, Btn::Volume(by))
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
        let r = row(i, 3, HEIGHT - 82., 30.);
        let selected = t.daylight.target() == time.phase();
        c.fill(r, 10., if selected { WHITE } else { HI });
        let ink = if selected { Ink::Dark } else { Ink::Bright };
        c.label(r, label, 11.5, ink);
        c.hit(r, 10., Btn::TimeOfDay(time))
    }
}
/// In a room: its own plan, on which a seat is taken by pressing it. Seats that
/// others in the lobby have are not there to be taken. Whoever walks is a dot.
fn ticket(c: &mut Canvas, t: &Theater, m: &lobby::State) {
    let below = if m.guest() { 98. } else { 54. };
    let area: Rect = [27., 40., 194., HEIGHT - below];
    let plan = t.room.plan();
    if m.guest() {
        let title = format!("{} · Pick a seat", t.room.name());
        c.line([14., 11., 170., 16.], title, 11.5, Ink::Dim)
    } else {
        heading(c, "Change Seat")
    }
    let charts = || plan.parts.iter().filter_map(|p| p.chart.as_ref());
    let corners = || {
        let theirs = charts().flat_map(|c| c.outline.iter().map(|&p| plan.drawn(p)));
        plan.outline.iter().copied().chain(theirs)
    };
    let axis = |i: usize| corners().map(move |p| p[i]);
    let low: [f32; 2] = std::array::from_fn(|i| axis(i).fold(f32::INFINITY, f32::min));
    let high: [f32; 2] = std::array::from_fn(|i| axis(i).fold(f32::NEG_INFINITY, f32::max));
    let scale = (area[2] / (high[0] - low[0])).min(area[3] / (high[1] - low[1]));
    let spot = |at: [f32; 2]| {
        let [x, z] = plan.drawn(at);
        [
            area[0] + area[2] / 2. + (x - (low[0] + high[0]) / 2.) * scale,
            area[1] + (z - low[1]) * scale,
        ]
    };
    let on = |line: &[[f32; 2]]| line.iter().map(|&p| spot(p)).collect::<Vec<_>>();
    for outline in [&plan.outline]
        .into_iter()
        .chain(charts().map(|c| &c.outline))
    {
        let walls = on(outline);
        c.shape(walls.clone(), [1., 1., 1., 0.04]);
        let mut path: Vec<_> = walls.into_iter().map(Seg::Line).collect();
        path.push(Seg::Close);
        c.stroke(path, 1.5, [1., 1., 1., 0.3])
    }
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
        let taken = m.taken(i);
        let color = if t.seat[0].seat == i && !t.left() {
            // Theirs, though they have got up.
            if t.stood() { LEFT } else { WHITE }
        } else if taken {
            TAKEN
        } else {
            [1., 1., 1., 0.24]
        };
        c.shape(shape, color);
        if !taken {
            // A stool is small.
            let [w, h] = size.map(|v| v.max(PRESSED));
            let [x, y] = [x + (size[0] - w) / 2., y + (size[1] - h) / 2.];
            c.hit([x, y, w, h], 3., Btn::Seat(i))
        }
    }
    if let Some(walk) = t.seat[0].walk {
        // Whoever is farther off than the plan goes is at its edge.
        let [x, y] = spot([walk.at[0], walk.at[2]]);
        let x = x.clamp(area[0], area[0] + area[2]);
        let y = y.clamp(area[1], area[1] + area[3]);
        c.fill([x - 6., y - 6., 12., 12.], 6., [1., 1., 1., 0.3]);
        c.fill([x - 3.5, y - 3.5, 7., 7.], 3.5, WHITE)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_room_keeps_quiet_while_anything_plays() {
        use crate::ui::shell::services::Player;
        let mut r = Registry::default();
        let plays = |r: &mut Registry| {
            ambience(&mut r.desktop);
            r.desktop.shell.theater.room().plays
        };
        assert!(!plays(&mut r));
        r.desktop.shell.heard = true;
        assert!(plays(&mut r));
        r.desktop.shell.heard = false;
        r.desktop.shell.now.players = vec![Player {
            playing: true,
            ..Default::default()
        }];
        assert!(plays(&mut r));
        r.desktop.shell.now.players[0].playing = false;
        assert!(!plays(&mut r));
        // A host from before this does not say, and may well play something.
        let t = &r.desktop.shell.theater;
        let mut told = serde_json::to_value(t.room()).unwrap();
        told.as_object_mut().unwrap().remove("plays");
        let old: crate::lobby::wire::Room = serde_json::from_value(told).unwrap();
        assert!(old.plays);
        let t = &mut r.desktop.shell.theater;
        t.follow(0., old, [0.; 3]);
        assert!(t.room().plays)
    }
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
    fn rooms_stay_level_and_in_bed_the_screen_is_up() {
        let mut t = Theater::default();
        t.begin(0., 1);
        t.click(3., Btn::Scene(Scene::Room(World::Penthouse)), [0.; 3]);
        let plan = World::Penthouse.plan();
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
            assert!(x.abs() < 1e-3 && y > 1.8 && (-1. ..0.).contains(&z));
        }
        // So does any other room for who lies in it, while the desktop leans.
        let stands = Facing::toward(Pose::aimed([0.; 3], 0., 1.2)).unwrap();
        assert!(Pose(stands.frame()).axis(1)[1] < 0.5);
        for (i, world) in World::ALL.into_iter().enumerate() {
            let now = 5. + 3. * i as f32;
            t.click(now, Btn::Scene(Scene::Room(world)), [0.; 3]);
            let up = Pose(t.world(now + 2., stands).unwrap().frame).axis(1);
            assert!(near(up, [0., 1., 0.]), "{world:?}: {up:?}")
        }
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
        let head = Pose::aimed([0.1, 1.4, 0.2], 0.6, 0.3);
        let stands = Facing::toward(head).unwrap();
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
        assert!(dark > 0.9);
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
    #[test]
    fn the_left_stick_stands_them_up_and_a_seat_takes_them_back() {
        for world in World::ALL {
            let mut t = Theater::default();
            t.begin(0., 1);
            t.click(3., Btn::Scene(Scene::Room(world)), [0.; 3]);
            let (plan, home) = (world.plan(), t.seat());
            let head = Pose::aimed([0.; 3], 0., 0.);
            let stands = Facing::toward(head).unwrap();
            let mut now = 5.;
            let mut go = |t: &mut Theater, push, frames| {
                for _ in 0..frames {
                    now += 1. / 90.;
                    t.stroll(now, 1. / 90., push, Some(head), stands)
                }
                t.seat[0].walk.map(|w| w.at)
            };
            assert_eq!(
                go(&mut t, [0.; 2], 9),
                None,
                "a stick at rest walks nowhere"
            );
            let mut at = go(&mut t, [0., 1.], 90);
            // Every way for long, they stay in the room and on its floor. By the
            // lake that would be too long.
            let frames = if world == World::Lake { 60 } else { 900 };
            for push in [[1., 0.], [0., -1.], [-1., 0.], [0., 1.], [0.7, 0.7]] {
                let from = at;
                at = go(&mut t, push, frames);
                let [x, _, z] = at.unwrap();
                let clear = plan.ground.clear([x, z]).unwrap();
                let off = (clear[0] - x).hypot(clear[1] - z);
                assert!(off < 1e-3, "{world:?}: in a wall at {x} {z}");
                assert_ne!(at, from)
            }
            // Off the last step.
            let [x, y, z] = go(&mut t, [0.; 2], 60).unwrap();
            let up = y - plan.ground.floor([x, z]) - walk::STANDS;
            assert!(up.abs() < 0.01, "{world:?}: {y}");
            // Others see them stand on the same floor.
            let seat = world.seat_frame(home);
            let mut body = crate::lobby::wire::Body {
                head: Some(Pose(Pose::aimed([x, y, z], 0., 0.)).within(seat)),
                stands: true,
                ..Default::default()
            };
            let Some(Stance::Standing { floor, .. }) = t.stance(home, &body) else {
                panic!("they sit")
            };
            let below = plan.seats[home].eye[1] - plan.ground.floor([x, z]);
            assert!((floor - below).abs() < 1e-4);
            body.stands = false;
            assert!(matches!(t.stance(home, &body), Some(Stance::Seated(_))));
            // Their own seat takes them back.
            t.click(90., Btn::Seat(home), [0.; 3]);
            assert!(!t.stood())
        }
    }
    #[test]
    fn they_see_from_the_eyes_of_their_avatar_and_others_see_them_there() {
        use crate::avatar::{figure::Now, tests::sized_walker};
        use crate::ui::shell::lobby;
        for (k, hips) in [(0.5, true), (0.6, false), (1., true), (1.3, true)] {
            for world in World::ALL {
                let mut r = Registry::default();
                let d = &mut r.desktop;
                let t = &mut d.shell.theater;
                t.begin(0., 1);
                t.click(0., Btn::Scene(Scene::Room(world)), [0.; 3]);
                let plan = world.plan();
                let home = t.seat();
                let mut figure = sized_walker(k);
                figure.rig.hips = figure.rig.hips.filter(|_| hips);
                t.grow(figure.build());
                let small = figure.small();
                let real = d.layout.center;
                d.now = 5.;
                // How the figure is that others see, and how far its eyes are
                // from where we look from.
                let mut seen = |d: &mut Desktop, by: [f32; 3]| {
                    let at = std::array::from_fn(|i| real[i] + by[i]);
                    d.shell.head = Some(Pose::aimed(at, 0., 0.));
                    let (body, eyes) = (lobby::body(d), lobby::eyes(d).unwrap());
                    let t = &d.shell.theater;
                    let now = Now {
                        head: body.head.unwrap(),
                        hands: body.hands,
                        curls: body.curls,
                        holds: false,
                        stance: t.stance(home, &body).unwrap(),
                        ring: false,
                        mouth: [0.; 3],
                        expression: None,
                    };
                    for _ in 0..120 {
                        figure.step(&now, 1. / 90.)
                    }
                    let (a, b) = (Pose(eyes).origin(), Pose(figure.eyes()).origin());
                    let off = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt();
                    // One who sits only leans as far as their back lets them.
                    let most = if body.stands || by == [0.; 3] {
                        0.02
                    } else {
                        0.08 * small.max(1.)
                    };
                    assert!(off < most, "{world:?} {k} {by:?}: {a:?} and {b:?}");
                    Pose(world.seat_frame(home)).apply(a)
                };
                let sat = seen(d, [0.; 3]);
                // Whoever leans ahead gets as far as they are large.
                let leant = seen(d, [0., -0.02, -0.1]);
                let far = (sat[0] - leant[0]).hypot(sat[2] - leant[2]);
                assert!((far - 0.1 * small).abs() < 2e-3, "{far}");
                let (head, stands) = (d.shell.head, d.layout.stands());
                d.shell.theater.rise(d.now, head, stands);
                for _ in 0..200 {
                    d.now += 1. / 90.;
                    let t = &mut d.shell.theater;
                    t.stroll(d.now, 1. / 90., [0.; 2], head, stands)
                }
                // They are as tall as it is, and crouch as low.
                for down in [0., 0.4] {
                    let [x, y, z] = seen(d, [0., -0.02 - down, -0.1]);
                    let up = y - plan.ground.floor([x, z]);
                    let is = small * (walk::STANDS - down);
                    assert!((up - is).abs() < 0.01, "{world:?} {k}: {up}, not {is}")
                }
            }
        }
    }
    #[test]
    fn what_lies_there_is_taken_along_and_stays_in_its_room() {
        let mut r = Registry::default();
        r.desktop.shell.head = Some(Pose::aimed([0.; 3], 0., 0.));
        let t = &mut r.desktop.shell.theater;
        t.begin(0., 1);
        t.click(0., Btn::Scene(Scene::Room(World::WavePool)), [0.; 3]);
        // Whoever sits takes nothing.
        t.click(4., Btn::Item(0), [0.; 3]);
        assert_eq!(t.item, None);
        r.desktop.now = 5.;
        sit_or_stand(&mut r);
        let step = |r: &mut Registry, seconds: usize| {
            for _ in 0..seconds * 90 {
                r.desktop.now += 1. / 90.;
                update(r, 1. / 90.)
            }
        };
        step(&mut r, 1);
        // Beside the pile, Y takes one of it, and puts it back.
        let [x, z, wide] = World::WavePool.items()[0].piles[0];
        let walk = |r: &mut Registry, x: f32, z: f32| {
            let floor = World::WavePool.plan().ground.floor([x, z]);
            let walk = r.desktop.shell.theater.seat[0].walk.as_mut().unwrap();
            walk.at = [x, floor + walk::STANDS, z]
        };
        walk(&mut r, x - wide - 0.4, z);
        for has in [Some(0), None, Some(0)] {
            sit_or_stand(&mut r);
            assert_eq!(r.desktop.shell.theater.item(), has)
        }
        // They float where they could stand, and others see their legs hang.
        walk(&mut r, 0., -7.);
        step(&mut r, 2);
        let d = &r.desktop;
        assert!(d.shell.theater.jumps());
        let eyes = d.shell.theater.seat[0].walk.unwrap().at;
        let sea = World::WavePool
            .plan()
            .ground
            .sea([eyes[0], eyes[2]], d.shell.theater.tide(d.now));
        let over = eyes[1] - sea.unwrap().height;
        // The ring is round their waist, wherever that is, and lies on the water.
        let ring = over - d.shell.theater.build.waist();
        assert!((-0.19..0.16).contains(&ring), "{over}");
        let t = &mut r.desktop.shell.theater;
        t.click(9., Btn::Scene(Scene::Room(World::Cinema)), [0.; 3]);
        assert_eq!(t.item, None)
    }
    #[test]
    fn y_sits_and_stands_and_a_jumps_until_the_taskbar_is_there() {
        use crate::registry::Action;
        for world in World::ALL {
            let mut r = Registry::default();
            let mut router = Router::default();
            let mut time = 0;
            // Lower than the desktop stands, and off to its side.
            let head = Pose::aimed([0.1, -0.2, 0.05], 0.3, 0.);
            r.desktop.shell.head = Some(head);
            // Theater is over once nothing is on its screen.
            r.desktop.shell.theater.begin(0., 1);
            let to = Btn::Scene(Scene::Room(world));
            r.desktop.shell.theater.click(0., to, [0.; 3]);
            // With this button held, if any, and the left stick at `push`.
            let mut run = |r: &mut Registry, held: Option<Action>, push, seconds: f32| {
                let mut sample = Sample::default();
                sample.sticks[0] = push;
                if let Some(held) = held {
                    sample.buttons[held as usize] = true
                }
                for _ in 0..(seconds * 100.) as u32 {
                    time += 10;
                    let sample = stride(r, sample, None);
                    router.deliver(r, &sample, time, [None; 2]);
                    r.desktop.now = time as f32 / 1000.;
                    update(r, 0.01)
                }
            };
            let still = [0.; 2];
            run(&mut r, None, still, 2.5);
            let t = |r: &Registry| r.desktop.shell.theater.seat[0];
            let eyes = |r: &Registry| {
                let d = &r.desktop;
                let room = d.shell.theater.world(d.now, d.layout.stands()).unwrap();
                Pose(Pose(head).within(room.frame)).origin()
            };
            let (seat, plan) = (t(&r).seat, world.plan());
            // They get up, as tall as they are, however low they held their head.
            run(&mut r, Some(Action::Face), still, 0.2);
            assert!(t(&r).walk.is_none());
            run(&mut r, None, still, 1.);
            let floor = |at: [f32; 3]| plan.ground.floor([at[0], at[2]]);
            let at = eyes(&r);
            assert!(
                (at[1] - floor(at) - walk::STANDS).abs() < 0.01,
                "{world:?}: {at:?}"
            );
            assert!(!t(&r).left && r.desktop.shell.theater.stood(), "{world:?}");
            run(&mut r, Some(Action::Voice), still, 0.2);
            assert!(r.desktop.shell.theater.jumps());
            run(&mut r, None, still, 1.);
            assert!(!r.desktop.shell.theater.jumps());
            // Their own chair is near, and takes them back.
            run(&mut r, Some(Action::Face), still, 0.1);
            run(&mut r, None, still, 1.);
            assert!(t(&r).walk.is_none() && t(&r).seat == seat, "{world:?}");
            // With the taskbar there, neither does anything.
            let menu = |r: &Registry| r.desktop.shell.theater.menu;
            run(&mut r, Some(Action::Taskbar), still, 0.1);
            run(&mut r, Some(Action::Face), still, 0.1);
            run(&mut r, None, still, 0.1);
            assert!(menu(&r) && t(&r).walk.is_none());
            // It is where they look.
            let bar = Pose(Pose(taskbar::pose(&r.desktop)).within(head)).origin();
            assert!(bar[0].abs() < 1e-3 && bar[2] < -0.5, "{bar:?}");
            run(&mut r, Some(Action::Taskbar), still, 0.1);
            assert!(!menu(&r));
            // Further away the seat is nobody's, and Y sits only where there is
            // a chair.
            let far = |r: &Registry| {
                let [x, _, z] = eyes(r);
                let away = plan.seats.iter().map(|s| s.away([x, z]));
                away.fold(f32::INFINITY, f32::min) > REACH
            };
            for push in [[1., 0.], [0., -1.], [-1., 0.], [0., 1.]].repeat(4) {
                if !(far(&r) || world == World::Cinema && t(&r).left) {
                    run(&mut r, None, push, 3.)
                }
            }
            run(&mut r, None, still, 0.5);
            assert!(t(&r).left, "{world:?}: {:?}", t(&r));
            let far = far(&r);
            run(&mut r, Some(Action::Face), still, 0.1);
            run(&mut r, None, still, 1.);
            assert_eq!(t(&r).walk.is_some(), far, "{world:?}");
            assert!(far || !t(&r).left);
            r.desktop
                .shell
                .theater
                .click(time as f32 / 1000., Btn::Seat(seat), [0.; 3]);
            assert!(!t(&r).left)
        }
    }
    #[test]
    fn who_falls_into_the_lake_wakes_in_their_seat() {
        // Down at their feet, and then to the side.
        for (pitch, free) in [(-1.4, true), (0.2, false)] {
            let mut t = Theater::default();
            t.begin(0., 1);
            t.click(3., Btn::Scene(Scene::Room(World::Lake)), [0.; 3]);
            let (plan, home) = (World::Lake.plan(), t.seat());
            let head = Pose::aimed([0.1, 1.2, 0.], 0.5, pitch);
            let stands = Facing::toward(head).unwrap();
            let seat = World::Lake.seat_frame(home);
            let mut now = 5.;
            let mut lowest = f32::INFINITY;
            let mut last = 0f32;
            let mut go = |t: &mut Theater, until: &dyn Fn(&Theater, f32) -> bool| {
                for _ in 0..1800 {
                    now += 1. / 90.;
                    t.stroll(now, 1. / 90., [0., 1.], Some(head), stands);
                    t.wake(now, free, [0.1, 0., 0.]);
                    let room = t.world(now, stands).unwrap();
                    // The horizon stays where it is.
                    if t.jumps() {
                        assert!((Pose(room.frame).axis(1)[1] - 1.).abs() < 1e-5);
                        // Others see them fall, with their feet below them.
                        let at = t.seat[0].walk.unwrap().at;
                        let body = crate::lobby::wire::Body {
                            head: Some(Pose(Pose::aimed(at, 0., 0.)).within(seat)),
                            stands: true,
                            jumps: true,
                            ..Default::default()
                        };
                        let Some(Stance::Standing { floor, .. }) = t.stance(home, &body) else {
                            panic!("they sit")
                        };
                        let feet = plan.seats[home].eye[1] - floor;
                        assert!(at[1] - feet <= walk::STANDS && at[1] > feet);
                        lowest = lowest.min(at[1])
                    }
                    if room.blink == 0. {
                        assert!(room.drained >= last || room.drained == 0.);
                        last = room.drained
                    }
                    if until(t, now) {
                        return now;
                    }
                }
                panic!("nothing comes of it: {:?}", t.seat[0])
            };
            let fell = go(&mut t, &|t, _| t.seat[0].word.is_some());
            let spec = |t: &Theater, now| word(t, now);
            assert!(spec(&t, fell).is_none());
            let gray = go(&mut t, &|t, now| {
                t.world(now, stands).unwrap().drained == 1.
            });
            assert!((gray - fell - DRAIN).abs() < 0.03);
            let read = go(&mut t, &|t, now| {
                spec(t, now).is_some_and(|s| s.alpha == 1.)
            });
            // It is level and right before them, whatever they looked at.
            let at = Pose(spec(&t, read).unwrap().pose);
            assert!((at.axis(1)[1] - 1.).abs() < 1e-5);
            let level = Pose(Pose::aimed([0.; 3], 0.5, 0.));
            assert!(crate::geom::dot(at.axis(2), level.axis(2)) > 0.999);
            let [x, y, z] = Pose(at.within(head)).origin();
            assert!(x.abs() < 1e-3 && (y.hypot(z) - AWAY).abs() < 1e-3 && at.0[1][3] == 1.2);
            let woke = go(&mut t, &|t, _| t.seat[0].word.is_none());
            assert!((woke - fell - LIES).abs() < 0.03);
            // They see it until it is dark, and then the color is back.
            assert!(t.world(woke + 0.01, stands).unwrap().drained == 1.);
            let after = t.world(woke + BLINK, stands).unwrap();
            assert!(after.drained == 0. && after.blink == 0.);
            assert_eq!((t.seat(), t.stood(), t.left()), (home, !free, !free));
            if let Some(walk) = t.seat[0].walk {
                assert!(walk.risen() == 1. && walk.fell().is_none())
            }
            drop(go);
            let water = plan.ground.water.unwrap();
            assert!(lowest > water + 0.4 && lowest < water + 0.5, "{lowest}")
        }
    }
    #[test]
    fn who_holds_the_stick_down_runs() {
        let head = Pose::aimed([0.; 3], 0., 0.);
        let stands = Facing::toward(head).unwrap();
        let fast = |runs| {
            let mut t = Theater::default();
            t.begin(0., 1);
            t.runs = runs;
            for i in 0..125 {
                t.stroll(5. + i as f32 / 100., 0.01, [1., 0.], Some(head), stands)
            }
            t.seat[0].walk.unwrap().speed()
        };
        let (walks, runs) = (fast(false), fast(true));
        assert!((walks - walk::SPEED).abs() < 0.01, "{walks}");
        assert!((runs / walks - walk::RUN).abs() < 0.01, "{runs}")
    }
    #[test]
    fn a_hand_points_at_the_first_chair_in_its_way() {
        for world in World::ALL {
            let plan = world.plan();
            for (i, seat) in plan.seats.iter().enumerate() {
                // From above, nothing is before it.
                let ([x, z], _) = seat.middle();
                let above = [x, seat.eye[1] + 1., z];
                let down = Pose::aimed(above, 0., -std::f32::consts::FRAC_PI_2 + 0.001);
                let (met, distance) = super::met(&plan.seats, None, down).unwrap();
                assert_eq!(met, i, "{}", world.name());
                assert!((distance - 1.25).abs() < 0.01)
            }
            // Up at the ceiling there is none, and nobody meets their own.
            let home = world.seat_frame(plan.home);
            let up = Pose::aimed(Pose(home).origin(), 0., 1.4);
            assert!(super::met(&plan.seats, None, up).is_none());
        }
    }
    #[test]
    fn who_sits_in_the_cinema_has_the_floor_of_their_row() {
        let plan = World::Cinema.plan();
        for seat in &plan.seats {
            let [x, y, z] = seat.eye;
            assert!((y - plan.ground.floor([x, z]) - seat.rest.feet).abs() < 1e-4)
        }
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
