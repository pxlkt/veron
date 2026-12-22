//! A camera for pictures of oneself and whoever else is in theater. Its window
//! stands in the room, where it is put by hand like any other, and shows what
//! the camera sees: what is behind the window, or with `Act::Flip` who stands
//! before it. As a drone it leaves the window and is flown with the sticks,
//! which move nobody meanwhile. Let go of, it stays where it has flown.
//!
//! What it sees is the scene without anything of the desktop's but the film
//! (`Backend::filmed`), and with us in it. Everyone in the lobby sees where it
//! is, with whose it is over it (`tags`).
use super::*;
use crate::{
    avatar::{
        dressed::{Dressing, Which},
        figure::{Now, Stance},
    },
    environment::World,
    layout,
    scene::{Person, View},
};

pub const KEY: &str = "camera";
pub const PILL: &str = "camera.pill";
const OVER: &str = "camera.over";
const TITLE: &str = "Camera";
const SIZE: [f32; 2] = [420., 303.];
/// Where on the window its picture is.
const FINDER: Rect = [10., 10., 400., 225.];
const ROW: f32 = 247.;
const BUTTON: f32 = 44.;
const GAP: f32 = 8.;
/// The one that takes the picture, across.
const SHUTTER: f32 = 52.;
/// The picture in the window and what is over that are this far in front.
const FRONT: f32 = 0.002;
/// It opens this far away and this far over eye level.
const DEPTH: f32 = 0.9;
const RISE: f32 = -0.06;
/// It sees this far up for each meter ahead, as wide as its pictures are.
const SIGHT: f32 = 0.5;
const ZOOMS: [f32; 6] = [0.6, 1., 1.5, 2., 3., 4.];
const PLAIN: usize = 1;
/// How long there is to get ready, in seconds.
const COUNT: u32 = 5;
const NUMBER: f32 = 110.;
/// The button in the picture's corner that has a drone back.
const LAND: Rect = [FINDER[2] - 44., 8., 36., 36.];
const FLASH: f32 = 0.4;
/// A drone's meters and radians a second, how soon it has them, and how far
/// from its window it goes.
const FLIES: f32 = 2.;
const TURNS: f32 = 1.4;
const EASE: f32 = 7.;
const FAR: f32 = 20.;
/// It keeps this far off the floor, and looks this far up and down.
const LOW: f32 = 0.12;
const STEEP: f32 = 1.45;
/// A stick pushed less than this far is at rest.
const REST: f32 = 0.15;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Act {
    /// Bring it or put it away, from theater's panel.
    Toggle,
    Close,
    /// Anywhere on the window, to hold it by.
    Body,
    Take,
    /// Take one in a moment, or not after all.
    Timer,
    /// Look the other way. A drone turns to us.
    Flip,
    /// Fly it, or leave it where it is.
    Drone,
    /// Have the drone back in the window.
    Land,
    Zoom(i32),
}
/// Away from its window, in the frame that the window stands in.
#[derive(Clone, Copy)]
struct Drone {
    at: [f32; 3],
    /// To the right and up.
    aim: [f32; 2],
    speed: [f32; 3],
    turning: [f32; 2],
}
impl Drone {
    /// From how the camera was.
    fn new(at: Matrix) -> Self {
        let mut drone = Self {
            at: Pose(at).origin(),
            aim: [0.; 2],
            speed: [0.; 3],
            turning: [0.; 2],
        };
        drone.look(Pose(at).axis(2).map(|v| -v));
        drone
    }
    fn look(&mut self, [x, y, z]: [f32; 3]) {
        self.aim = [x.atan2(-z), y.atan2(x.hypot(z)).clamp(-STEEP, STEEP)]
    }
    fn pose(&self) -> Matrix {
        Pose::aimed(self.at, self.aim[0], self.aim[1])
    }
    /// The left stick moves it level, ahead and to the side. The right one
    /// turns it round and moves it up and down, or tilts it with the trigger
    /// held. It turns the slower the closer it has zoomed in.
    fn fly(&mut self, push: Push, zoom: f32, since: f32) {
        let Push { sticks, tilts } = push;
        let push = |v: f32| {
            let v = v.signum() * ((v.abs() - REST) / (1. - REST)).clamp(0., 1.);
            v * v.abs()
        };
        let k = 1. - (-since * EASE).exp();
        let toward = |v: &mut f32, to: f32| *v += (to - *v) * k;
        let [[side, back], [round, down]] = sticks.map(|s| s.map(push));
        let (sinks, dips) = if tilts { (0., down) } else { (down, 0.) };
        let (s, c) = self.aim[0].sin_cos();
        let to = [side * c - back * s, -sinks, side * s + back * c];
        for i in 0..3 {
            toward(&mut self.speed[i], to[i] * FLIES);
            self.at[i] += self.speed[i] * since
        }
        let turns = TURNS / zoom.max(1.);
        toward(&mut self.turning[0], round * turns);
        toward(&mut self.turning[1], -dips * turns);
        self.aim[0] = wrap(self.aim[0] + self.turning[0] * since);
        self.aim[1] = (self.aim[1] + self.turning[1] * since).clamp(-STEEP, STEEP)
    }
}
/// What flies it: both sticks, and whether the right one tilts it.
#[derive(Clone, Copy, Default)]
struct Push {
    sticks: [[f32; 2]; 2],
    tilts: bool,
}
pub struct State {
    /// Where the window stands, from `base`.
    at: Glide,
    show: Tween,
    /// The room it was put in, if there is one.
    room: Option<World>,
    flip: bool,
    zoom: usize,
    closer: Tween,
    drone: Option<Drone>,
    /// The sticks are the drone's.
    steered: bool,
    push: Push,
    /// The right trigger went down for it, and is its own until it is let go.
    trigger: bool,
    /// Whether that was down the last time.
    held: bool,
    /// Counting down since then, with this many numbers told.
    count: Option<(f32, u32)>,
    flash: Option<f32>,
    /// A picture is to be taken of what this frame shows.
    pub request: bool,
    /// We ourselves, as others see us.
    own: Dressing,
}
impl Default for State {
    fn default() -> Self {
        Self {
            at: Glide::default(),
            show: Tween::default(),
            room: None,
            flip: false,
            zoom: PLAIN,
            closer: Tween::at(ZOOMS[PLAIN]),
            drone: None,
            steered: false,
            push: Push::default(),
            trigger: false,
            held: false,
            count: None,
            flash: None,
            request: false,
            own: Dressing::default(),
        }
    }
}
impl State {
    fn land(&mut self) {
        (self.drone, self.steered) = (None, false)
    }
    pub fn open(&self) -> bool {
        self.show.target() > 0.
    }
    /// Whether the sticks are its own.
    pub fn flies(&self) -> bool {
        self.open() && self.steered
    }
}
/// The frame it stands in: the room's, which a walk or a turn moves round us,
/// or without one the desktop's. A camera is as large as we make it, so this is
/// not scaled.
fn base(d: &Desktop) -> Pose {
    Pose(lobby::frame(d).map_or_else(|| d.layout.ground(), |room| Pose(room).squared()))
}
fn room(d: &Desktop) -> Option<World> {
    lobby::frame(d).and(d.shell.theater.room().world)
}
pub fn stood(d: &Desktop) -> Matrix {
    base(d).then(d.shell.camera.at.at(d.now))
}
/// A hand puts the window there, or lets it go there in `time`.
pub fn stand(d: &mut Desktop, at: Matrix, time: f32) {
    let at = Pose(at).within(base(d).0);
    let now = d.now;
    d.shell.camera.at.set(now, at, time, Ease::Out)
}
/// Put the window before the user, wherever they look, with the camera in it.
fn place(d: &mut Desktop) {
    let user = d.layout.user();
    let ahead = layout::around(0., RISE, DEPTH);
    let facing = d.shell.head.and_then(layout::Facing::toward);
    let ahead = facing.map_or_else(|| d.layout.room(ahead), |to| Pose(to.frame()).then(ahead));
    let at = Pose(Pose(ahead).facing(user.eyes, user.up)).within(base(d).0);
    let room = room(d);
    let s = &mut d.shell.camera;
    s.at.snap(at);
    s.room = room;
    s.land()
}
fn open(d: &mut Desktop) {
    let gone = d.shell.camera.show.value(d.now) == 0.;
    if gone {
        d.shell.camera = State::default()
    }
    place(d);
    let at = stood(d);
    d.shell.camera.show.toggle(d.now, true, QUICK, Ease::Out);
    d.cues.push((Cue::Open, 1, at))
}
fn close(d: &mut Desktop) {
    let s = &mut d.shell.camera;
    s.count = None;
    s.land();
    s.show.toggle(d.now, false, QUICK, Ease::Out)
}
fn take(d: &mut Desktop) {
    let s = &mut d.shell.camera;
    (s.request, s.count, s.flash) = (true, None, Some(d.now))
}
pub fn click(d: &mut Desktop, act: Act) {
    let now = d.now;
    let s = &mut d.shell.camera;
    match act {
        Act::Toggle if s.open() => close(d),
        Act::Toggle => {
            open(d);
            // It is there to be used now, and an open panel keeps it from that.
            d.shell.show(now, None)
        }
        Act::Close => close(d),
        Act::Body => {}
        Act::Take => take(d),
        Act::Timer => {
            s.count = match s.count {
                Some(_) => None,
                None => Some((now, 0)),
            }
        }
        Act::Flip => match s.drone {
            Some(_) => face(d),
            None => s.flip = !s.flip,
        },
        Act::Drone => {
            s.steered = !s.steered;
            match &mut s.drone {
                Some(drone) => (drone.speed, drone.turning) = ([0.; 3], [0.; 2]),
                None => {
                    let at = Pose(eye(d)).within(base(d).0);
                    d.shell.camera.drone = Some(Drone::new(at))
                }
            }
        }
        Act::Land => s.land(),
        Act::Zoom(by) => {
            s.zoom = s
                .zoom
                .saturating_add_signed(by as isize)
                .min(ZOOMS.len() - 1);
            s.closer.set(now, ZOOMS[s.zoom], QUICK, Ease::Out)
        }
    }
}
/// Turn the drone to who flies it.
fn face(d: &mut Desktop) {
    let eyes = Pose(d.shell.head.unwrap_or_else(|| lobby::own(d))).origin();
    let [x, y, z] = Pose(base(d).inverse()).apply(eyes);
    if let Some(drone) = &mut d.shell.camera.drone {
        let [a, b, c] = drone.at;
        drone.look([x - a, y - b, z - c]);
        drone.turning = [0.; 2]
    }
}
/// The sticks and the right trigger fly the drone, unless something else in
/// front of the user or in a hand wants them. This is what is left for
/// everything else.
pub fn fly(d: &mut Desktop, mut sample: Sample) -> Sample {
    // The trigger still presses what its laser is on.
    let pressing = sample.poses[1].is_some_and(|ray| {
        let mut there = d.frame.iter().filter(|s| !s.regions.is_empty());
        there.any(|s| Placement::flat(s.pose, s.size).hit(ray).is_some())
    });
    let s = &mut d.shell;
    let busy = s.holds()
        || s.radial.engaged
        || sample.radial.contains(&true)
        || sample.grips.contains(&true);
    let flies = s.camera.flies() && !busy;
    let c = &mut s.camera;
    let held = sample.clicks[1];
    c.trigger = held && (c.trigger || flies && !c.held && !pressing);
    c.held = held;
    c.push = Push::default();
    if flies {
        c.push = Push {
            sticks: std::mem::take(&mut sample.sticks),
            tilts: c.trigger,
        };
        sample.scrolls()
    }
    if c.trigger {
        sample.clicks[1] = false;
        sample.buttons[crate::registry::Action::Click as usize] = sample.clicks[0]
    }
    sample
}
pub fn update(d: &mut Desktop, since: f32) {
    let now = d.now;
    let s = &d.shell.camera;
    if s.show.value(now) == 0. && !s.open() {
        // What we have on is not kept for it.
        if !s.own.seen.is_empty() {
            d.shell.camera.own = Dressing::default()
        }
        return;
    }
    if s.open() && !d.shell.theater.active() {
        close(d)
    }
    if d.shell.camera.open() && d.shell.camera.room != room(d) {
        // The room it stood in is gone.
        place(d)
    }
    // How large the room is to us.
    let scale = 1. / d.shell.theater.build.small;
    let s = &mut d.shell.camera;
    let zoom = s.closer.value(now);
    if let Some(drone) = s.drone.as_mut().filter(|_| s.steered) {
        drone.fly(s.push, zoom, since);
        let from = Pose(s.at.at(now)).origin();
        let away: [f32; 3] = std::array::from_fn(|i| drone.at[i] - from[i]);
        let share = FAR / dot(away, away).sqrt().max(FAR);
        drone.at = std::array::from_fn(|i| from[i] + away[i] * share);
        if let Some(room) = s.room {
            let [x, _, z] = drone.at.map(|v| v / scale);
            let floor = room.plan().ground.floor([x, z]);
            drone.at[1] = drone.at[1].max((floor + LOW) * scale)
        }
    }
    s.flash = s.flash.filter(|at| now - at < FLASH);
    if let Some((start, told)) = s.count {
        let passed = (now - start) as u32;
        if passed >= COUNT {
            take(d);
            // Nobody has pressed anything for this one.
            let at = eye(d);
            d.cues.push((Cue::Press, 1, at))
        } else if passed >= told {
            s.count = Some((start, passed + 1));
            let at = eye(d);
            d.cues.push((Cue::Tick, 1, at))
        }
    }
    dress(d, since)
}
/// We are in our own pictures whole, wherever our head and hands are now.
fn dress(d: &mut Desktop, since: f32) {
    let body = lobby::body(d);
    let s = &mut d.shell;
    let stance = s.theater.stance(s.theater.seat(), &body);
    let closet = &s.dressing.closet;
    let own = &mut s.camera.own;
    let which = Which::Known(closet.avatar().clone());
    own.wear(s.gpu.as_ref(), &which, &closet.worn(), 0);
    let Some(head) = body.head else {
        own.seen.clear();
        return;
    };
    let now = Now {
        head,
        hands: body.hands,
        curls: body.curls,
        holds: body.holds,
        stance: stance.unwrap_or(Stance::Standing {
            floor: lobby::FLOOR,
        }),
        mouth: [0.; 3],
        expression: closet.expression.as_deref(),
    };
    own.step(&now, since)
}
/// Everyone the camera sees: all others, and us, each whole.
pub fn people(r: &Registry) -> Vec<Person> {
    let d = &r.desktop;
    let own = &d.shell.camera.own.seen;
    let own = (!own.is_empty()).then(|| Person {
        worn: own.clone(),
        pose: lobby::own(d),
    });
    lobby::people(r).into_iter().chain(own).collect()
}
/// Where the camera is and the way it looks.
fn eye(d: &Desktop) -> Matrix {
    let s = &d.shell.camera;
    if let Some(drone) = s.drone {
        return base(d).then(drone.pose());
    }
    let at = place_on(stood(d), FINDER, 0.);
    if s.flip {
        // The window's back is the camera's: it looks out of its front.
        Pose(at).about(Pose(at).origin(), Pose(at).axis(1), std::f32::consts::PI)
    } else {
        at
    }
}
/// The camera for everyone else, while there is one.
pub fn shown(d: &Desktop) -> Option<Matrix> {
    d.shell.camera.open().then(|| eye(d))
}
/// The camera for us: a drone. One in its window is where that is.
pub fn flown(d: &Desktop) -> Option<Matrix> {
    shown(d).filter(|_| d.shell.camera.drone.is_some())
}
/// What the camera sees, while there is one.
pub fn view(d: &Desktop) -> Option<View> {
    let s = &d.shell.camera;
    let high = SIGHT / s.closer.value(d.now);
    let wide = high * FINDER[2] / FINDER[3];
    (s.show.value(d.now) > 0.).then(|| View {
        pose: eye(d),
        fov: [-wide, wide, high, -high],
    })
}
/// The middle of a part of the window, this far in front of it.
fn place_on(pose: Matrix, [x, y, w, h]: Rect, front: f32) -> Matrix {
    let middle = canvas::place(pose, SIZE, [x + w / 2., y + h / 2.]);
    Pose(middle).translate_local(0., 0., front)
}
fn alpha(d: &Desktop) -> f32 {
    d.shell.camera.show.value(d.now).clamp(0., 1.) * d.shell.veil()
}
/// Where what it sees is shown, and how much.
pub fn finder(d: &Desktop) -> (Placement, f32) {
    let at = place_on(stood(d), FINDER, FRONT);
    let size = [FINDER[2] * UNIT, FINDER[3] * UNIT];
    (Placement::flat(at, size), alpha(d))
}
/// The window, whose buttons light up like a panel's.
pub fn draw(d: &Desktop) -> Option<Spec> {
    let s = &d.shell.camera;
    let alpha = alpha(d);
    if alpha <= 0. {
        return None;
    }
    let [w, h] = SIZE;
    let mut c = Canvas::new(w, h);
    c.fill([0., 0., w, h], 22., GLASS);
    c.hit([0., 0., w, h], 22., Btn::Camera(Act::Body));
    let mut x = FINDER[0];
    for (glyph, on, act) in [
        (Glyph::Drone, s.steered, Act::Drone),
        (Glyph::Flip, s.flip && s.drone.is_none(), Act::Flip),
        (Glyph::Timer, s.count.is_some(), Act::Timer),
    ] {
        toggle(&mut c, [x, ROW, BUTTON, BUTTON], glyph, on, act);
        x += BUTTON + GAP
    }
    let disc = |v: f32| [(w - v) / 2., ROW + (BUTTON - v) / 2., v, v];
    let shutter = disc(SHUTTER);
    c.outline(shutter, SHUTTER / 2., 2.5, WHITE);
    let inner = disc(SHUTTER - 11.);
    c.fill(inner, inner[2] / 2., WHITE);
    c.hit(shutter, SHUTTER / 2., Btn::Camera(Act::Take));
    let right = FINDER[0] + FINDER[2];
    let far = [right - BUTTON, ROW, BUTTON, BUTTON];
    let near = [right - 2. * BUTTON - 56., ROW, BUTTON, BUTTON];
    c.button(near, Glyph::Minimize, Btn::Camera(Act::Zoom(-1)));
    c.button(far, Glyph::Plus, Btn::Camera(Act::Zoom(1)));
    let zoom = [near[0] + BUTTON, ROW, 56., BUTTON];
    c.text(zoom, format!("{}×", ZOOMS[s.zoom]), 14.);
    let mut spec = c.finish(KEY, stood(d), alpha);
    settle(d, &mut spec);
    Some(spec)
}
fn toggle(c: &mut Canvas, r: Rect, glyph: Glyph, on: bool, act: Act) {
    if on {
        c.primary(r, glyph, Btn::Camera(act))
    } else {
        c.button(r, glyph, Btn::Camera(act))
    }
}
/// Nothing on it is there for the lasers on its way out, or while a panel has
/// them.
fn settle(d: &Desktop, spec: &mut Spec) {
    if !d.shell.camera.open() || d.shell.holds() {
        spec.regions.clear();
        spec.solid = false
    }
}
/// What is over its picture, and its pill.
pub fn extras(d: &Desktop) -> Vec<Spec> {
    let (s, now, alpha) = (&d.shell.camera, d.now, alpha(d));
    if alpha <= 0. {
        return vec![];
    }
    let mut out = vec![];
    let [_, _, w, h] = FINDER;
    let mut c = Canvas::new(w, h);
    if let Some(start) = s.flash {
        let left = 1. - Ease::Out.at(((now - start) / FLASH).clamp(0., 1.));
        c.fill([0., 0., w, h], 0., [1., 1., 1., (left * 0.8) as f64])
    }
    if let Some((start, _)) = s.count {
        let left = COUNT.saturating_sub((now - start) as u32).max(1);
        let r = [(w - NUMBER) / 2., (h - NUMBER) / 2., NUMBER, NUMBER];
        c.fill(r, NUMBER / 2., [0.05, 0.03, 0.08, 0.5]);
        c.numeral(r, left.to_string(), NUMBER * 0.62)
    }
    if s.drone.is_some() {
        let land = Btn::Camera(Act::Land);
        let lit = chrome::step(d.highlights.amount(Lit::Shell(land), now));
        c.fill(LAND, LAND[3] / 2., [0.05, 0.03, 0.08, 0.6]);
        c.fill(LAND, LAND[3] / 2., [1., 1., 1., lit as f64]);
        c.glyph(Glyph::Close, LAND, 20., Ink::Bright);
        c.hit(LAND, LAND[3] / 2., land)
    }
    if !c.items.is_empty() {
        let mut spec = c.finish(OVER, place_on(stood(d), FINDER, 2. * FRONT), alpha);
        spec.material = Material::Plain;
        settle(d, &mut spec);
        spec.solid = false;
        out.push(spec)
    }
    let close = Btn::Camera(Act::Close);
    let lit = chrome::step(d.highlights.amount(Lit::Shell(close), now));
    let size = SIZE.map(|v| v * UNIT);
    let region = |rect, radius, act| Region {
        rect,
        radius,
        action: Action::Shell(Btn::Camera(act)),
    };
    let (rect, radius) = chrome::close_button();
    let mut pill = Spec {
        material: Material::Plain,
        key: PILL.into(),
        owner: None,
        pose: chrome::pill_pose(stood(d), size),
        size: chrome::pill_size(size[0]),
        scale: 1.,
        order: ZOrder::Shell,
        alpha,
        regions: vec![
            region([0., 0., 1., 1.], 0.5, Act::Body),
            region(rect, radius, Act::Close),
        ],
        solid: false,
        revision: Some(format!("{lit}")),
        draw: Box::new(move |t, _| t.upload(&chrome::lone_pill(t.size, TITLE, lit)?)),
    };
    settle(d, &mut pill);
    out.push(pill);
    out
}
/// The button on theater's panel, in its corner.
pub fn button(c: &mut Canvas, s: &State, r: Rect) {
    toggle(c, r, Glyph::Camera, s.open(), Act::Toggle)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{geom::CENTER, ui::shell::click};
    struct Stage {
        r: Registry,
        router: Router,
        time: u32,
    }
    impl Stage {
        /// In the cinema, with the camera out.
        fn new() -> Self {
            let mut s = Self {
                r: Registry::default(),
                router: Router::default(),
                time: 0,
            };
            s.r.desktop.shell.head = Some(Pose::aimed(CENTER, 0., 0.));
            // Whatever is on the screen: nothing would have theater end.
            s.r.desktop.shell.theater.begin(0., 1);
            s.r.desktop.shell.theater.menu = true;
            s.go(Sample::default(), 200);
            click(&mut s.r, Btn::Open(Panel::Theater));
            s.go(Sample::default(), 40);
            s.press(Act::Toggle);
            s.go(Sample::default(), 60);
            assert!(s.camera().open() && s.r.desktop.shell.open.is_none());
            s
        }
        fn go(&mut self, sample: Sample, frames: usize) {
            for _ in 0..frames {
                self.time += 16;
                let mut left = fly(&mut self.r.desktop, sample);
                left.scrolls();
                let left = theater::stride(&mut self.r, left, None);
                self.router
                    .deliver(&mut self.r, &left, self.time, [None; 2]);
                super::super::update(&mut self.r, self.time);
                crate::ui::prepare(&mut self.r)
            }
        }
        fn press(&mut self, act: Act) {
            click(&mut self.r, Btn::Camera(act))
        }
        fn camera(&self) -> &State {
            &self.r.desktop.shell.camera
        }
        fn view(&self) -> View {
            view(&self.r.desktop).unwrap()
        }
        fn window(&self) -> &Spec {
            let mut frame = self.r.desktop.frame.iter();
            frame.find(|s| s.key == KEY).unwrap()
        }
        /// A laser from before the window at this point of it.
        fn aim(&self, at: [f32; 2]) -> Sample {
            let mut s = Sample::default();
            let on = canvas::place(stood(&self.r.desktop), SIZE, at);
            s.poses[1] = Some(Pose(on).translate_local(0., 0., 0.4));
            s
        }
        /// How far ahead of the camera our eyes are, and how far off the
        /// middle of its picture.
        fn seen(&self) -> [f32; 2] {
            let at = Pose(self.view().pose).inverse();
            let [x, y, z] = Pose(at).apply(CENTER);
            [-z, x.hypot(y)]
        }
    }
    fn apart(a: Matrix, b: Matrix) -> f32 {
        let (a, b) = (Pose(a).origin(), Pose(b).origin());
        (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
    }
    #[test]
    fn it_stays_where_it_is_in_the_room_and_goes_with_theater() {
        let mut s = Stage::new();
        let room = |s: &Stage| lobby::frame(&s.r.desktop).expect("a room");
        let within = |s: &Stage| Pose(stood(&s.r.desktop)).within(base(&s.r.desktop).0);
        let (at, before) = (within(&s), room(&s));
        s.r.desktop.shell.head = Some(Pose::aimed([0.4, 1.2, 0.3], 1., 0.2));
        let mut turn = Sample::default();
        turn.sticks[1] = [1., 0.];
        s.go(turn, 40);
        let mut walk = Sample::default();
        walk.sticks[0] = [0., -1.];
        s.go(walk, 120);
        s.go(Sample::default(), 60);
        assert!(s.r.desktop.shell.theater.stood());
        assert!(apart(room(&s), before) > 0.5, "nobody moved");
        assert!(apart(within(&s), at) < 1e-3);
        // By hand it goes along, and stays there.
        let mut hold = s.aim([210., 100.]);
        s.go(hold, 2);
        hold.grips[1] = true;
        s.go(hold, 2);
        hold.poses[1] = hold.poses[1].map(|p| Pose(p).translate_local(0.4, 0.1, 0.));
        s.go(hold, 60);
        hold.grips[1] = false;
        s.go(hold, 30);
        let put = within(&s);
        assert!(apart(put, at) > 0.3, "{}", apart(put, at));
        s.go(turn, 40);
        s.go(Sample::default(), 60);
        assert!(apart(within(&s), put) < 1e-3);
        // It turns and tilts as the hand does, and is left like that.
        let mut hold = s.aim([210., 100.]);
        s.go(hold, 2);
        hold.grips[1] = true;
        s.go(hold, 2);
        let was = stood(&s.r.desktop);
        let hand = Pose::aimed([0.; 3], 0.5, 0.4);
        let hand =
            Pose(hand).then(Pose([[0.8, -0.6, 0., 0.], [0.6, 0.8, 0., 0.], [0., 0., 1., 0.]]).0);
        let grip = hold.poses[1].unwrap();
        hold.poses[1] = Some(Pose(grip).then(hand));
        s.go(hold, 90);
        hold.grips[1] = false;
        s.go(hold, 60);
        let want = Pose(Pose(grip).then(hand)).then(Pose(was).within(grip));
        let now = stood(&s.r.desktop);
        assert!(apart(now, want) < 1e-2 && Pose(now).turn_to(want).1 < 1e-2);
        theater::exit(&mut s.r);
        s.go(Sample::default(), 200);
        assert!(!s.camera().open() && view(&s.r.desktop).is_none());
        assert!(!s.r.desktop.frame.iter().any(|s| s.key.starts_with(KEY)))
    }
    #[test]
    fn it_looks_away_from_us_or_at_us_and_nearer() {
        let mut s = Stage::new();
        assert!(s.seen()[0] < -0.5);
        s.press(Act::Flip);
        let [ahead, aside] = s.seen();
        assert!(ahead > 0.5 && aside < 0.15, "{ahead} {aside}");
        let before = s.view().fov;
        for _ in 0..9 {
            s.press(Act::Zoom(1))
        }
        s.go(Sample::default(), 30);
        let near = s.view().fov;
        assert!((before[1] / near[1] - ZOOMS[5]).abs() < 1e-3);
        assert!((near[1] / near[2] - 16. / 9.).abs() < 1e-3);
        for _ in 0..9 {
            s.press(Act::Zoom(-1))
        }
        s.go(Sample::default(), 30);
        assert!(s.view().fov[1] > before[1])
    }
    #[test]
    fn it_takes_one_now_or_after_counting_down() {
        let mut s = Stage::new();
        let taken = |s: &mut Stage| std::mem::take(&mut s.r.desktop.shell.camera.request);
        s.press(Act::Take);
        assert!(taken(&mut s));
        s.press(Act::Timer);
        s.go(Sample::default(), 280);
        let over = |s: &Stage| s.r.desktop.frame.iter().any(|s| s.key == OVER);
        assert!(over(&s) && !taken(&mut s));
        s.go(Sample::default(), 60);
        assert!(taken(&mut s) && s.camera().count.is_none());
        s.go(Sample::default(), 60);
        assert!(!over(&s) && !taken(&mut s));
        // Pressed again it is called off.
        s.press(Act::Timer);
        s.go(Sample::default(), 100);
        s.press(Act::Timer);
        s.go(Sample::default(), 400);
        assert!(!taken(&mut s))
    }
    #[test]
    fn a_drone_has_the_sticks_and_nobody_walks() {
        let mut s = Stage::new();
        s.press(Act::Drone);
        s.go(Sample::default(), 2);
        let (window, start) = (stood(&s.r.desktop), s.view().pose);
        let within = |s: &Stage| {
            let base = lobby::frame(&s.r.desktop).unwrap();
            Pose(s.view().pose).within(base)
        };
        let (home, level) = (within(&s), Pose(start).origin()[1]);
        let mut sample = Sample {
            sticks: [[0., -1.], [1., 0.]],
            ..Default::default()
        };
        s.go(sample, 60);
        s.go(Sample::default(), 60);
        let d = &s.r.desktop;
        assert!(!d.shell.theater.stood() && stood(d) == window);
        assert!(apart(s.view().pose, start) > 1.);
        assert!(Pose(start).turn_to(s.view().pose).1 > 0.8);
        assert_eq!(flown(d), shown(d));
        // Ahead is level, whichever way it looks. The right stick has it
        // rise, and look up with the trigger held, which presses nothing.
        let high = |s: &Stage| Pose(s.view().pose).origin()[1];
        let up = |s: &Stage| -Pose(s.view().pose).axis(2)[1];
        assert!((high(&s) - level).abs() < 1e-3);
        let looked = up(&s);
        let mut lift = Sample::default();
        lift.sticks[1] = [0., -1.];
        s.go(lift, 30);
        s.go(Sample::default(), 60);
        assert!(high(&s) > level + 0.3 && (up(&s) - looked).abs() < 1e-3);
        let risen = high(&s);
        lift.clicks[1] = true;
        lift.buttons[0] = true;
        let left = fly(&mut s.r.desktop, lift);
        assert!(!left.buttons[0] && !left.clicks[1]);
        s.go(lift, 20);
        s.go(Sample::default(), 60);
        assert!(up(&s) > looked + 0.2 && (high(&s) - risen).abs() < 1e-3);
        // It finds us from there.
        s.press(Act::Flip);
        let [ahead, aside] = s.seen();
        assert!(ahead > 0.3 && aside < 1e-3, "{ahead} {aside}");
        // A panel has the sticks while it is open, and still nobody walks.
        click(&mut s.r, Btn::Open(Panel::Theater));
        let still = s.view().pose;
        s.go(sample, 60);
        assert!(apart(s.view().pose, still) < 0.05);
        assert!(!s.r.desktop.shell.theater.stood());
        click(&mut s.r, Btn::Open(Panel::Theater));
        // It stays in reach and over the floor.
        sample.sticks = [[0., -1.], [0., 1.]];
        s.go(sample, 1500);
        let base = lobby::frame(&s.r.desktop).unwrap();
        let [x, y, z] = Pose(Pose(s.view().pose).within(base)).origin();
        let world = room(&s.r.desktop).unwrap();
        assert!(y >= world.plan().ground.floor([x, z]) + LOW - 1e-3);
        assert!(apart(s.view().pose, stood(&s.r.desktop)) < FAR + 1.);
        // Let go of, it stays there, and the sticks are ours again.
        s.press(Act::Drone);
        s.go(Sample::default(), 60);
        let left = within(&s);
        let mut walk = Sample::default();
        walk.sticks[0] = [0., -1.];
        s.go(walk, 60);
        assert!(s.r.desktop.shell.theater.stood());
        assert!(apart(within(&s), left) < 1e-3);
        assert!(flown(&s.r.desktop).is_some());
        // Its other button has it back in its window.
        s.press(Act::Land);
        assert!(flown(&s.r.desktop).is_none() && apart(within(&s), home) < 1e-3)
    }
    #[test]
    fn its_buttons_are_pressed_with_a_laser_unless_a_panel_is_open() {
        let mut s = Stage::new();
        let shoot = |s: &mut Stage| {
            let mut sample = s.aim([210., ROW + BUTTON / 2.]);
            for down in [false, true, false] {
                sample.buttons[0] = down;
                s.go(sample, 2)
            }
            std::mem::take(&mut s.r.desktop.shell.camera.request)
        };
        assert!(shoot(&mut s));
        click(&mut s.r, Btn::Open(Panel::Theater));
        s.go(Sample::default(), 40);
        assert!(s.window().regions.is_empty() && !s.window().solid);
        assert!(!shoot(&mut s))
    }
}
