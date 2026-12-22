//! Game mode. In theater, knocking the controllers together twice turns
//! them into an Xbox pad for the game, and twice again gives them back to
//! the desktop. A single knock switches to the layer with View, Menu and
//! the D-pad. The first time ever, a dialog explains it with a diagram of
//! which input goes where, and the game gets the controllers once it is closed.
use super::*;
use crate::gamepad::{
    self, Layer, Quest, Xbox,
    player::Player,
    tap::{Tap, Taps},
};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The dialog, whose title is this high over the diagram.
const SIZE: [f32; 2] = [900., 330. + TITLE];
const TITLE: f32 = 62.;
const TILT: f32 = 10.;
/// Lines, and in the alternate layer those it changes and those it leaves.
const LINE: [f64; 4] = [1., 1., 1., 0.6];
const MOVED: [f64; 4] = WHITE;
const STAYS: [f64; 4] = [1., 1., 1., 0.24];
const OUTLINE: [f64; 4] = [1., 1., 1., 0.9];
/// The controllers' bodies, and the controls on them, which cover the lines.
const BODY: [f64; 4] = [1., 1., 1., 0.07];
const CONTROL: [f64; 4] = [0.09, 0.08, 0.12, 1.];
/// What says that game mode went on or off: how long it stays, how high over
/// eye level it is and how far away.
const SAID: f32 = 2.2;
const SAY: [f32; 2] = [212., 44.];
const SAY_AT: [f32; 2] = [-0.2, 0.8];
/// How far something goes back while nothing drives it.
const IDLE: f32 = 0.3;

/// Makes the virtual pad.
pub type Open = Box<dyn FnMut() -> Result<Player>>;
#[derive(Default)]
pub struct Game {
    /// Unset, as in tests and headless runs, game mode cannot start.
    pub open: Option<Open>,
    /// The pad exists exactly while game mode is on.
    pad: Option<Player>,
    taps: Taps,
    layer: Layer,
    /// 0 with the base layer's lines, 1 with the alternate's.
    lines: Tween,
    dialog: Tween,
    /// The word on it: whether it went on, and when.
    said: Option<(bool, f32)>,
    saying: Tween,
    /// The dialog is open: the lasers work on it and the pad rests.
    explaining: bool,
    /// The trigger that closed the dialog is still down. The game does not
    /// see the controllers until it is up.
    closing: bool,
    known: Known,
    /// Where `known` is kept.
    path: Option<PathBuf>,
    /// The controllers, last seen.
    hands: [Option<Matrix>; 2],
    held: Held,
}
/// What the user has been told, for good.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    explained: bool,
}
/// Inputs still held from game mode. The desktop sees them only once they
/// have been let go, so a button held as game mode ends does not act.
#[derive(Default)]
struct Held {
    buttons: [bool; crate::registry::Action::ALL.len()],
    grips: [bool; 2],
    stick: bool,
}
/// Below this the stick is back at rest.
const STICK_REST: f32 = 0.3;
impl Held {
    fn all() -> Self {
        Self {
            buttons: [true; crate::registry::Action::ALL.len()],
            grips: [true; 2],
            stick: true,
        }
    }
    /// Let go of what is no longer held and hide the rest from `s`.
    fn mask(&mut self, mut s: Sample) -> Sample {
        for (held, down) in self.buttons.iter_mut().zip(&mut s.buttons) {
            *held &= *down;
            *down &= !*held
        }
        for (held, down) in self.grips.iter_mut().zip(&mut s.grips) {
            *held &= *down;
            *down &= !*held
        }
        s.buttons[crate::registry::Action::Grab as usize] = s.grips.contains(&true);
        // Which hand's B it was shows only while B does.
        let b = s.buttons[crate::registry::Action::Radial as usize];
        s.radial = s.radial.map(|down| down && b);
        let sticks = s.sticks.as_flattened().iter().chain(&s.scroll);
        self.stick &= sticks.into_iter().any(|v| v.abs() >= STICK_REST);
        if self.stick {
            (s.scroll, s.sticks) = ([0.; 2], [[0.; 2]; 2])
        }
        s
    }
}
impl Game {
    pub fn on(&self) -> bool {
        self.pad.is_some()
    }
    /// Whether the game has the controllers now.
    pub fn playing(&self) -> bool {
        self.on() && !self.explaining && !self.closing
    }
    /// Ask the pad thread to poll the controllers right now, before the game
    /// starts its next frame.
    pub fn refresh_pad(&self) {
        if self.playing()
            && let Some(pad) = &self.pad
        {
            pad.refresh()
        }
    }
    /// Take up whether the dialog has been read before.
    pub fn load(&mut self, path: PathBuf) {
        self.known = std::fs::read(&path)
            .ok()
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default();
        self.path = Some(path)
    }
    /// The dialog has been read. It never opens again.
    pub fn explained(&mut self, now: f32) {
        if !self.explaining {
            return;
        }
        self.known.explained = true;
        if let Some(path) = &self.path {
            crate::files::save(path, &self.known)
        }
        self.hide(now);
        self.closing = true
    }
    fn hide(&mut self, now: f32) {
        self.explaining = false;
        self.dialog.toggle(now, false, QUICK, Ease::Out)
    }
    /// The dialog open on a layer, for drawing tests.
    #[cfg(test)]
    pub fn preview(&mut self, now: f32, layer: Layer) {
        self.layer = layer;
        self.lines
            .snap(f32::from(u8::from(layer == Layer::Alternate)));
        self.explain(now)
    }
    fn explain(&mut self, now: f32) {
        self.explaining = true;
        self.dialog.toggle(now, true, PANEL, Ease::Spring)
    }
}
/// Tell the user that game mode went on or off.
fn say(d: &mut Desktop, on: bool) {
    let g = &mut d.shell.game;
    g.said = Some((on, d.now));
    g.saying.toggle(d.now, true, QUICK, Ease::Spring);
    both(d, if on { Cue::GameOn } else { Cue::GameOff })
}
/// Feel `cue` in both hands.
fn both(d: &mut Desktop, cue: Cue) {
    for (hand, pose) in d.shell.game.hands.into_iter().enumerate() {
        d.cues.push((cue, hand, pose.unwrap_or([[0.; 4]; 3])))
    }
}
fn fail(d: &mut Desktop, message: String) {
    eprintln!("game mode: {message}");
    let notice = services::Notice {
        app: "Game mode".into(),
        icon: "input-gaming".into(),
        message,
        ..Default::default()
    };
    let silent = d.shell.open.is_some();
    d.shell.notifications.push(notice, d.now, silent)
}
fn enter(d: &mut Desktop) {
    let now = d.now;
    let s = &mut d.shell;
    let Some(open) = &mut s.game.open else {
        return fail(d, "There is no virtual gamepad here.".into());
    };
    match open() {
        Ok(pad) => s.game.pad = Some(pad),
        Err(e) => return fail(d, format!("Couldn't create the gamepad: {e:#}")),
    }
    // X now belongs to the game, so the taskbar it called goes.
    s.theater.menu = false;
    s.show(now, None);
    s.game.layer = Layer::Base;
    s.game.lines.toggle(now, false, PANEL, Ease::InOut);
    s.game.closing = false;
    if !s.game.known.explained {
        s.game.explain(now)
    }
    say(d, true)
}
/// Game mode for a game that has just come on the screen.
pub fn start(d: &mut Desktop) {
    if !d.shell.game.on() {
        enter(d)
    }
}
fn leave(d: &mut Desktop) {
    let g = &mut d.shell.game;
    if g.pad.take().is_none() {
        return;
    }
    d.rumble = [0.; 2];
    g.hide(d.now);
    say(d, false)
}
fn switch(d: &mut Desktop) {
    let (now, g) = (d.now, &mut d.shell.game);
    g.layer = g.layer.other();
    g.lines
        .toggle(now, g.layer == Layer::Alternate, PANEL, Ease::InOut);
    both(d, Cue::Press)
}
/// Knocks, and the controls while game mode has them. Returns the sample
/// the desktop should act on: at rest while the game has the controllers.
pub fn input(r: &mut Registry, sample: Sample) -> Sample {
    let d = &mut r.desktop;
    let now = d.now;
    let g = &mut d.shell.game;
    g.hands = sample.poses;
    let tap = if d.shell.theater.active() {
        // As tracked: steadied for the laser, an impact is smoothed away.
        let [left, right] = sample.hands;
        g.taps.feed(now, left.zip(right).map(|(a, b)| [a, b]))
    } else {
        g.taps = Taps::default();
        None
    };
    match (tap, g.on()) {
        (Some(Tap::Double), false) => enter(d),
        (Some(Tap::Double), true) => {
            d.shell.game.explained(now);
            leave(d)
        }
        (Some(Tap::Single), true) => switch(d),
        _ => {}
    }
    let g = &mut d.shell.game;
    let Some(pad) = &g.pad else {
        return g.held.mask(sample);
    };
    let click = crate::registry::Action::Click as usize;
    g.closing &= sample.buttons[click];
    let rests = g.explaining || g.closing;
    pad.set((!rests).then_some(g.layer));
    if rests {
        // Only what it takes to close the dialog.
        let mut buttons = [false; crate::registry::Action::ALL.len()];
        buttons[click] = sample.buttons[click];
        Sample {
            poses: sample.poses,
            hands: sample.hands,
            clicks: sample.clicks,
            buttons,
            ..Default::default()
        }
    } else {
        g.held = Held::all();
        Sample::default()
    }
}
/// Pass on the game's rumble and end game mode with theater.
pub fn update(d: &mut Desktop) {
    if !d.shell.theater.active() {
        leave(d)
    }
    let (now, g) = (d.now, &mut d.shell.game);
    if g.said.is_some_and(|(_, at)| now - at > SAID) {
        g.saying.toggle(now, false, QUICK, Ease::Out)
    }
    let Some(pad) = &g.pad else { return };
    match pad.motors() {
        Ok(motors) => d.rumble = motors,
        Err(e) => {
            leave(d);
            fail(d, format!("The gamepad stopped: {e:#}"))
        }
    }
}

/// Pixels to a millimeter. The controllers are all to the same scale.
const SCALE: f32 = 2.;
/// A drawing in millimeters, set on the diagram. Only its left side is laid
/// out: the right is the same one mirrored.
#[derive(Clone, Copy)]
struct Plan {
    /// Where its own origin is, on the left.
    at: [f32; 2],
    side: usize,
}
impl Plan {
    /// The Quest controller of this hand. Its outline and the places of its
    /// controls are those of SteamVR's model of the Quest 3's, seen square
    /// to the face with the buttons.
    fn quest(hand: usize) -> Self {
        let at = [100., TITLE + 146.];
        Self { at, side: hand }
    }
    /// This side of the Xbox pad, from the middle of its top.
    fn xbox(side: usize) -> Self {
        let at = [SIZE[0] / 2., TITLE + 66.];
        Self { at, side }
    }
    fn point(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let x = self.at[0] + x * SCALE;
        let x = if self.side == 0 { x } else { SIZE[0] - x };
        [x, self.at[1] + y * SCALE]
    }
    fn path(&self, path: &[Seg]) -> Vec<Seg> {
        let p = |v| self.point(v);
        (path.iter())
            .map(|seg| match *seg {
                Seg::Move(a) => Seg::Move(p(a)),
                Seg::Line(a) => Seg::Line(p(a)),
                Seg::Curve(a, b, c) => Seg::Curve(p(a), p(b), p(c)),
                Seg::Close => Seg::Close,
            })
            .collect()
    }
}
/// A round control: its middle and radius, in millimeters.
type Round = ([f32; 2], f32);

/// The Quest controller: a round face over the handle, with the trigger
/// behind its top and the grip where the middle finger rests.
const FACE: Round = ([1.8, -16.], 33.5);
const HANDLE: [Seg; 5] = [
    Seg::Move([-28.6, -3.]),
    Seg::Curve([-27., 8.], [-27.2, 22.], [-28.1, 36.]),
    Seg::Curve([-28.6, 52.], [-25., 71.], [-13., 71.]),
    Seg::Curve([-4., 71.], [0.2, 55.], [1.9, 42.]),
    Seg::Curve([3., 33.], [3.8, 26.], [4.4, 17.4]),
];
const TRIGGER: [Seg; 3] = [
    Seg::Move([23., -41.9]),
    Seg::Curve([22.5, -53.], [16., -59.], [8., -59.5]),
    Seg::Curve([0., -60.], [-8., -56.], [-9., -47.7]),
];
const GRIP: [Seg; 4] = [
    Seg::Move([3.3, 29.2]),
    Seg::Line([6.2, 29.2]),
    Seg::Curve([8.6, 29.2], [10.3, 28.6], [10.3, 25.]),
    Seg::Line([10.3, 16.4]),
];
const STICK: Round = ([-11.1, -25.3], 8.);
const STICK_BASE: f32 = 10.5;
const UPPER: Round = ([10.5, -21.7], 5.4);
const LOWER: Round = ([0.3, -8.9], 5.4);
const SYSTEM: Round = ([-16., -7.], 4.);

/// The left half of the Xbox pad's outline, from the middle of its bottom
/// round to its top.
const HALF: [Seg; 9] = [
    Seg::Move([0., 77.3]),
    Seg::Line([-22., 77.3]),
    Seg::Curve([-30., 77.4], [-34.5, 79.], [-39., 85.]),
    Seg::Curve([-45., 93.], [-49.5, 101.], [-53.5, 105.]),
    Seg::Curve([-56.5, 108.], [-66., 107.6], [-70.5, 103.]),
    Seg::Curve([-77.5, 96.], [-77., 82.], [-74.5, 68.]),
    Seg::Curve([-72., 53.], [-66.5, 37.], [-60.5, 21.5]),
    Seg::Curve([-58.5, 16.5], [-56.5, 14.], [-53.3, 12.8]),
    Seg::Curve([-46., 8.6], [-36., 5.6], [-29., 5.6]),
];
/// The plate round the Xbox button.
const PLATE: [Seg; 3] = [
    Seg::Move([-31., 5.6]),
    Seg::Curve([-25., 7.], [-22., 23.], [-9., 23.]),
    Seg::Line([0., 23.]),
];
const BUMPER: [Seg; 5] = [
    Seg::Move([-53.6, 12.8]),
    Seg::Curve([-55., 7.], [-42., -5.], [-31., -5.]),
    Seg::Curve([-24.5, -5.], [-24., 5.6], [-17., 5.6]),
    Seg::Line([-29., 5.6]),
    Seg::Curve([-36., 5.6], [-46., 8.6], [-53.6, 12.8]),
];
const SHOULDER: [Seg; 3] = [
    Seg::Move([-49., 1.6]),
    Seg::Curve([-49.5, -11.], [-44., -17.], [-37., -17.]),
    Seg::Curve([-31., -17.], [-28., -13.], [-27.4, -4.6]),
];
const XBOX_STICK: f32 = 6.;
const XBOX_STICK_BASE: f32 = 9.;
const XBOX_BUTTON: f32 = 5.3;
const DPAD: f32 = 10.;
/// Where an input is on the pad, from the middle of its top, and how far it
/// reaches from there.
fn xbox_at(x: Xbox) -> Round {
    match x {
        Xbox::LT => ([-37.8, -10.4], 9.),
        Xbox::RT => ([37.8, -10.4], 9.),
        Xbox::LB => ([-35.5, 0.6], 9.),
        Xbox::RB => ([35.5, 0.6], 9.),
        Xbox::LeftStick | Xbox::L3 => ([-39.3, 29.7], XBOX_STICK_BASE),
        Xbox::RightStick | Xbox::R3 => ([20.6, 53.3], XBOX_STICK_BASE),
        Xbox::DPad => ([-20.5, 54.8], DPAD),
        Xbox::View => ([-11., 31.], 3.6),
        Xbox::Menu => ([11., 31.], 3.6),
        Xbox::X => ([29.4, 30.2], XBOX_BUTTON),
        Xbox::Y => ([40.2, 19.9], XBOX_BUTTON),
        Xbox::B => ([50.8, 30.2], XBOX_BUTTON),
        Xbox::A => ([40.2, 40.5], XBOX_BUTTON),
    }
}
/// The color of a letter button, by which it is found on the other
/// controller without a line.
fn hue(letter: &str) -> [f64; 4] {
    match letter {
        "A" => [0.36, 0.82, 0.36, 1.],
        "B" => [0.98, 0.38, 0.36, 1.],
        "X" => [0.33, 0.62, 1., 1.],
        _ => [1., 0.8, 0.24, 1.],
    }
}
fn circle([x, y]: [f32; 2], r: f32) -> Rect {
    [x - r, y - r, r * 2., r * 2.]
}
fn mix(a: [f64; 4], b: [f64; 4], t: f32) -> [f64; 4] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t as f64)
}
fn faded([r, g, b, a]: [f64; 4], by: f32) -> [f64; 4] {
    [r, g, b, a * by as f64]
}
/// A round control that covers what is under it.
fn round(c: &mut Canvas, at: [f32; 2], r: f32, width: f32, color: [f64; 4]) {
    c.fill(circle(at, r), r, CONTROL);
    c.outline(circle(at, r), r, width, color)
}
fn button(c: &mut Canvas, at: [f32; 2], letter: &str, color: [f64; 4], shown: f32) {
    let r = XBOX_BUTTON * SCALE;
    round(c, at, r, 2., faded(color, shown));
    c.fill(circle(at, r - 1.), r - 1., faded(color, 0.3 * shown));
    c.label(circle(at, r), letter, 13., Ink::Alpha(shown as f64))
}
fn stick(c: &mut Canvas, at: [f32; 2], [base, cap]: [f32; 2], color: [f64; 4]) {
    round(c, at, base * SCALE, 1.5, faded(color, 0.6));
    c.fill(circle(at, cap * SCALE), cap * SCALE, [1., 1., 1., 0.12]);
    c.outline(circle(at, cap * SCALE), cap * SCALE, 2., color)
}
/// A left half and its mirror image, joined where it ends.
fn whole(half: &[Seg]) -> Vec<Seg> {
    let flip = |[x, y]: [f32; 2]| [-x, y];
    let end = |seg: &Seg| match *seg {
        Seg::Move(a) | Seg::Line(a) | Seg::Curve(_, _, a) => flip(a),
        Seg::Close => [0.; 2],
    };
    let mut path = half.to_vec();
    path.extend(half.last().map(end).map(Seg::Line));
    for pair in half.windows(2).rev() {
        let to = end(&pair[0]);
        path.push(match pair[1] {
            Seg::Curve(a, b, _) => Seg::Curve(flip(b), flip(a), to),
            _ => Seg::Line(to),
        })
    }
    path
}
/// The bodies, which the lines run over.
fn bodies(c: &mut Canvas) {
    for hand in 0..2 {
        let plan = Plan::quest(hand);
        let ([x, y], r) = FACE;
        // The usual four curves for a circle, the way round the rest goes.
        let k = r * 0.5523;
        let face = [
            Seg::Move([x + r, y]),
            Seg::Curve([x + r, y - k], [x + k, y - r], [x, y - r]),
            Seg::Curve([x - k, y - r], [x - r, y - k], [x - r, y]),
            Seg::Curve([x - r, y + k], [x - k, y + r], [x, y + r]),
            Seg::Curve([x + k, y + r], [x + r, y + k], [x + r, y]),
            Seg::Close,
        ];
        let parts = [&TRIGGER[..], &GRIP, &HANDLE, &face];
        c.solid(plan.path(&parts.concat()), BODY);
        for part in parts {
            c.stroke(plan.path(part), 2.5, OUTLINE)
        }
    }
    let pad = Plan::xbox(0);
    let mut body = whole(&HALF);
    body.push(Seg::Close);
    c.solid(pad.path(&body), BODY);
    c.stroke(pad.path(&body), 2.5, OUTLINE);
    c.stroke(pad.path(&whole(&PLATE)), 1.5, faded(OUTLINE, 0.35));
    for side in 0..2 {
        let plan = Plan::xbox(side);
        for part in [&SHOULDER[..], &BUMPER] {
            c.solid(plan.path(part), BODY);
            c.stroke(plan.path(part), 2.5, OUTLINE)
        }
    }
    let ([x, y], r) = (Plan::xbox(0).point([0., 14.3]), 5.2 * SCALE);
    c.outline(circle([x, y], r), r, 1.5, faded(OUTLINE, 0.35))
}
/// What is on the bodies, over the lines. `lit` is how much each of the
/// pad's inputs is driven, and `t` how much the alternate layer is on.
fn controls(c: &mut Canvas, lit: impl Fn(Xbox) -> f32, t: f32) {
    let moved = mix(OUTLINE, MOVED, t);
    for (hand, [upper, lower]) in [["Y", "X"], ["B", "A"]].into_iter().enumerate() {
        let plan = Plan::quest(hand);
        let color = if hand == 0 {
            moved
        } else {
            mix(OUTLINE, STAYS, t)
        };
        stick(c, plan.point(STICK.0), [STICK_BASE, STICK.1], color);
        button(c, plan.point(UPPER.0), upper, mix(hue(upper), MOVED, t), 1.);
        button(c, plan.point(LOWER.0), lower, hue(lower), 1.);
        let r = SYSTEM.1 * SCALE;
        round(c, plan.point(SYSTEM.0), r, 1.5, faded(OUTLINE, IDLE));
        for (name, at) in [("Trigger", [-21., -57.]), ("Grip", [18., 37.])] {
            let [x, y] = plan.point(at);
            c.label([x - 30., y - 8., 60., 16.], name, 12., Ink::Dim)
        }
    }
    let plan = Plan::xbox(0);
    let at = |x| plan.point(xbox_at(x).0);
    let shown = |x| IDLE + (1. - IDLE) * lit(x);
    for x in [Xbox::LeftStick, Xbox::RightStick] {
        let color = faded(OUTLINE, shown(x));
        stick(c, at(x), [XBOX_STICK_BASE, XBOX_STICK], color)
    }
    let (long, wide) = (DPAD * SCALE, 3.2 * SCALE);
    let [x, y] = at(Xbox::DPad);
    let corners = [
        [-wide, -long],
        [wide, -long],
        [wide, -wide],
        [long, -wide],
        [long, wide],
        [wide, wide],
        [wide, long],
        [-wide, long],
        [-wide, wide],
        [-long, wide],
        [-long, -wide],
        [-wide, -wide],
    ];
    let mut cross: Vec<_> = (corners.iter())
        .map(|[dx, dy]| Seg::Line([x + dx, y + dy]))
        .collect();
    cross.push(Seg::Close);
    c.solid(cross.clone(), CONTROL);
    c.stroke(cross, 2., faded(moved, shown(Xbox::DPad)));
    for x in [Xbox::View, Xbox::Menu] {
        let r = xbox_at(x).1 * SCALE;
        round(c, at(x), r, 2., faded(moved, shown(x)))
    }
    for (x, letter) in [
        (Xbox::A, "A"),
        (Xbox::B, "B"),
        (Xbox::X, "X"),
        (Xbox::Y, "Y"),
    ] {
        button(c, at(x), letter, hue(letter), shown(x))
    }
    for (x, name, down) in [
        (Xbox::LT, "LT", 0.),
        (Xbox::RT, "RT", 0.),
        (Xbox::LB, "LB", 0.),
        (Xbox::RB, "RB", 0.),
        (Xbox::View, "View", 15.),
        (Xbox::Menu, "Menu", 15.),
        (Xbox::DPad, "D-pad", 29.),
    ] {
        let ([x, y], ink) = (at(x), Ink::Alpha(shown(x) as f64));
        c.label([x - 24., y + down - 8., 48., 16.], name, 12., ink)
    }
}
/// The lines, for what is not found by its letter: from the left hand's
/// controls to the pad's left side, and the same mirrored.
fn lines(c: &mut Canvas, t: f32) {
    let stays = mix(LINE, STAYS, t);
    let mut line = |hand, from: [f32; 2], [a, b]: [[f32; 2]; 2], to: [f32; 2], color| {
        // The ends are in the two plans, and what steers it in pixels off
        // the nearer end, toward the other side.
        let (from, to) = (Plan::quest(hand).point(from), Plan::xbox(hand).point(to));
        let toward = if hand == 0 { 1. } else { -1. };
        let steer = |[x, y]: [f32; 2], [dx, dy]: [f32; 2]| [x + dx * toward, y + dy];
        let path = vec![
            Seg::Move(from),
            Seg::Curve(steer(from, a), steer(to, b), to),
        ];
        c.stroke(path, 2., color);
        for end in [from, to] {
            c.fill(circle(end, 4.), 4., color)
        }
    };
    let between = |a: [f32; 2], b: [f32; 2], t: f32| -> [f32; 2] {
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
    };
    for hand in 0..2 {
        line(
            hand,
            [21., -50.],
            [[70., -10.], [-70., 0.]],
            [-47.9, -9.],
            stays,
        );
        line(
            hand,
            [10.3, 22.],
            [[110., 0.], [-110., 20.]],
            [-52.4, 7.],
            stays,
        );
    }
    // The sticks: the left one is the D-pad in the alternate layer.
    let over = [-4.5, -33.5];
    let end = between([-48.3, 29.7], [-30.5, 54.8], t);
    let bend = between([-90., 0.], [-150., 0.], t);
    line(0, over, [[60., -36.], bend], end, mix(LINE, MOVED, t));
    line(1, over, [[60., -36.], [-100., 0.]], [-29.6, 53.3], stays);
    if t > 0. {
        for hand in 0..2 {
            let ends = [[150., -12.], [-12., -42.]];
            line(hand, [15.4, -23.5], ends, [-11., 27.4], faded(MOVED, t))
        }
    }
}
/// The dialog, while it shows.
/// The word that game mode went on or off. The first time the dialog, which
/// is up then, says so itself.
pub fn toast(d: &Desktop) -> Option<Spec> {
    let g = &d.shell.game;
    let a = g.saying.value(d.now);
    let (on, _) = g.said.filter(|_| a > 0. && !g.explaining)?;
    let [w, h] = SAY;
    let mut c = Canvas::new(w, h);
    c.fill([0., 0., w, h], h / 2., GLASS);
    let ink = if on { Ink::Bright } else { Ink::Dim };
    c.glyph(Glyph::Gamepad, [16., 0., 26., h], 24., ink);
    let text = if on { "Game mode on" } else { "Game mode off" };
    c.line([54., 0., w - 70., h], text, 16., ink);
    let [y, depth] = SAY_AT;
    let pose = d.shell.anchor(d, y - 0.02 * (1. - a), depth, TILT);
    Some(c.finish("game.toast", pose, a.min(1.)))
}
pub fn draw(d: &Desktop) -> Option<Spec> {
    let s = &d.shell;
    let g = &s.game;
    let a = g.dialog.value(d.now);
    if a <= 0. {
        return None;
    }
    let t = g.lines.value(d.now).clamp(0., 1.);
    let mut c = Canvas::new(SIZE[0], SIZE[1]);
    c.fill([0., 0., SIZE[0], SIZE[1]], 24., GLASS);
    // How strongly each pad input is driven, between the layers.
    let lit = |x: Xbox| {
        let driven = |layer| Quest::ALL.iter().any(|&q| gamepad::target(layer, q) == x);
        let [from, to] = [Layer::Base, Layer::Alternate].map(|l| f32::from(u8::from(driven(l))));
        from + (to - from) * t
    };
    c.line([24., 14., 700., 26.], "Game mode", 18., Ink::Bright);
    let what = "Close this and your controllers become the game's Xbox controller.";
    c.line([24., 40., 700., 22.], what, 14., Ink::Dim);
    let close = [SIZE[0] - 16. - 40., 16., 40., 40.];
    c.button(close, Glyph::Close, Btn::Explained);
    bodies(&mut c);
    lines(&mut c, t);
    controls(&mut c, lit, t);
    let hint = [
        "Knock the controllers together once for View, Menu and the D-pad, or twice to turn game mode on or off",
        "Knock the controllers together once for Y, B and the left stick, or twice to turn game mode on or off",
    ];
    for (i, text) in hint.into_iter().enumerate() {
        let shown = if i == 0 { 1. - t } else { t };
        c.label(
            [0., TITLE + 297., SIZE[0], 22.],
            text,
            14.,
            Ink::Alpha(0.7 * shown as f64),
        )
    }
    let half = SIZE[1] * UNIT * TILT.to_radians().cos() / 2.;
    let pose = s.anchor(
        d,
        taskbar::TOP + PANEL_GAP + half - PANEL_RISE * (1. - a),
        taskbar::DEPTH + PANEL_BEHIND,
        TILT,
    );
    let mut dialog = c.finish("game", pose, a);
    if !g.explaining {
        dialog.regions.clear();
        dialog.solid = false
    }
    Some(dialog)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::{Controls, Pad};
    use std::{
        sync::{Arc, Mutex, MutexGuard},
        time::{Duration, Instant},
    };
    #[derive(Default)]
    struct Log {
        made: usize,
        dropped: usize,
        sent: Vec<Pad>,
        rumble: [f32; 2],
    }
    struct Fake(Arc<Mutex<Log>>);
    impl gamepad::Device for Fake {
        fn send(&mut self, pad: &Pad) -> Result<()> {
            self.0.lock().unwrap().sent.push(*pad);
            Ok(())
        }
        fn rumble(&mut self, _: f32) -> Result<[f32; 2]> {
            Ok(self.0.lock().unwrap().rumble)
        }
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            self.0.lock().unwrap().dropped += 1
        }
    }
    /// A desktop in theater with a fake pad, driven frame by frame.
    struct Rig {
        r: Registry,
        log: Arc<Mutex<Log>>,
        /// What the hands do to the game's inputs.
        hands: Arc<Mutex<Controls>>,
        time: u32,
    }
    impl Rig {
        fn new() -> Self {
            let mut r = Registry::default();
            let log = Arc::new(Mutex::new(Log::default()));
            let hands = Arc::new(Mutex::new(Controls::default()));
            let (shared, read) = (log.clone(), hands.clone());
            r.desktop.shell.game.open = Some(Box::new(move || {
                shared.lock().unwrap().made += 1;
                let read = read.clone();
                let controllers = Arc::new(move || Some(*read.lock().unwrap()));
                Player::start(Box::new(Fake(shared.clone())), controllers)
            }));
            r.desktop.shell.theater.begin(0., 1);
            r.desktop.shell.game.known.explained = true;
            Self {
                r,
                log,
                hands,
                time: 0,
            }
        }
        /// One 90 Hz frame with the controllers `apart` and the sample `s`.
        fn frame(&mut self, apart: f32, mut s: Sample) -> Sample {
            self.time += 11;
            super::super::update(&mut self.r, self.time);
            s.hands = gamepad::tap::tests::held(apart, 0.3).map(Some);
            s.poses = s.hands;
            input(&mut self.r, s)
        }
        fn hold(&mut self, seconds: f32, s: Sample) -> Sample {
            let mut out = s;
            for _ in 0..(seconds * 90.) as usize {
                out = self.frame(0.4, s)
            }
            out
        }
        /// Swing the controllers together at 1 m/s and apart again.
        fn knock(&mut self, s: Sample) {
            let swing = (1..=10).map(|i| i as f32 * 0.01);
            for d in swing.clone().rev().chain([0.; 4]).chain(swing) {
                self.frame(d, s);
            }
        }
        fn log(&self) -> MutexGuard<'_, Log> {
            self.log.lock().unwrap()
        }
        /// Whether the game soon sees such a pad.
        fn sees(&self, pad: impl Fn(&Pad) -> bool) -> bool {
            let (start, from) = (Instant::now(), self.log().sent.len());
            while start.elapsed() < Duration::from_secs(2) {
                // The first may have been read before the last frame.
                if self.log().sent.iter().skip(from + 1).any(&pad) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(1))
            }
            false
        }
        fn game(&self) -> &Game {
            &self.r.desktop.shell.game
        }
    }
    #[test]
    fn knocks_enter_switch_layers_and_leave() {
        let mut rig = Rig::new();
        let mut s = Sample::default();
        rig.hands.lock().unwrap().set(Quest::Y, [1., 0.]);
        s.buttons[crate::registry::Action::Radial as usize] = true;
        // Y is the game's: held, it never brings the desktop round.
        s.buttons[crate::registry::Action::Face as usize] = true;
        // Before: the desktop sees B.
        assert!(rig.frame(0.4, s).buttons[crate::registry::Action::Radial as usize]);
        rig.knock(s);
        rig.knock(s);
        assert!(rig.game().on());
        assert_eq!(rig.log().made, 1);
        assert!(rig.r.desktop.cues.iter().any(|c| c.0 == Cue::GameOn));
        // The desktop sees nothing while the game has the controls.
        let seen = rig.hold(0.5, s);
        assert!(!seen.buttons.contains(&true));
        assert!(seen.poses.iter().all(Option::is_none));
        assert!(rig.sees(|p| p.pressed(Xbox::Y) && !p.pressed(Xbox::View)));
        assert!(draw(&rig.r.desktop).is_none(), "it has been explained");
        assert!(toast(&rig.r.desktop).is_some());
        rig.hold(SAID + 1., s);
        assert!(toast(&rig.r.desktop).is_none(), "it goes by itself");
        // One knock: Y is View once the double window has passed.
        rig.r.desktop.cues.clear();
        rig.knock(s);
        rig.hold(gamepad::tap::DOUBLE + 0.05, s);
        assert!(rig.sees(|p| p.pressed(Xbox::View) && !p.pressed(Xbox::Y)));
        assert_eq!(
            rig.r
                .desktop
                .cues
                .iter()
                .filter(|c| c.0 == Cue::Press)
                .count(),
            2
        );
        // Twice more leaves, and B held through it stays hidden until let go.
        rig.knock(s);
        rig.knock(s);
        assert!(!rig.game().on());
        assert_eq!(rig.log().dropped, 1);
        assert!(rig.r.desktop.cues.iter().any(|c| c.0 == Cue::GameOff));
        assert!(!rig.game().said.unwrap().0);
        let seen = rig.frame(0.4, s);
        assert!(!seen.buttons[crate::registry::Action::Radial as usize]);
        assert!(seen.poses[0].is_some());
        rig.frame(0.4, Sample::default());
        assert!(rig.frame(0.4, s).buttons[crate::registry::Action::Radial as usize]);
        // Entering again starts on the base layer.
        rig.knock(s);
        rig.knock(s);
        rig.hold(0.1, s);
        assert!(rig.sees(|p| p.pressed(Xbox::Y)));
    }
    #[test]
    fn the_first_time_it_is_explained_before_the_game_gets_the_controls() {
        let dir = std::env::temp_dir().join(format!("veron-game-{}", std::process::id()));
        let path = dir.join("game.json");
        let mut rig = Rig::new();
        rig.r.desktop.shell.game.load(path.clone());
        let click = crate::registry::Action::Click as usize;
        let mut s = Sample::default();
        rig.hands.lock().unwrap().set(Quest::A, [1., 0.]);
        s.buttons[click] = true;
        s.buttons[crate::registry::Action::Radial as usize] = true;
        rig.knock(s);
        rig.knock(s);
        // The lasers and triggers work on the dialog, nothing else does.
        let seen = rig.hold(5., s);
        assert!(rig.game().on() && !rig.game().playing());
        assert!(seen.poses[0].is_some() && seen.buttons[click]);
        assert!(!seen.buttons[crate::registry::Action::Radial as usize]);
        assert!(rig.sees(|_| true));
        assert!(!rig.log().sent.iter().any(|p| p.pressed(Xbox::A)));
        let dialog = draw(&rig.r.desktop).expect("it stays until closed");
        let close = |r: &Region| matches!(r.action, Action::Shell(Btn::Explained));
        assert!(dialog.solid && dialog.regions.iter().any(close));
        // Closed, the game gets them once the trigger is up.
        super::super::click(&mut rig.r, Btn::Explained);
        rig.hold(0.5, s);
        assert!(!rig.game().playing() && draw(&rig.r.desktop).is_none());
        s.buttons[click] = false;
        assert!(rig.frame(0.4, s).poses[0].is_none());
        assert!(rig.game().playing());
        assert!(rig.sees(|p| p.pressed(Xbox::A)));
        // Never again, in this veron or the next.
        rig.knock(s);
        rig.knock(s);
        rig.knock(s);
        rig.knock(s);
        assert!(rig.game().playing());
        let mut next = Game::default();
        next.load(path);
        assert!(next.known.explained);
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn the_diagram_shows_the_mapping() {
        // It is drawn by hand, so it is held to the real one here.
        use {Layer::*, Quest as Q, Xbox as X};
        for (q, base, alternate) in [
            (Q::LeftTrigger, X::LT, X::LT),
            (Q::RightTrigger, X::RT, X::RT),
            (Q::LeftGrip, X::LB, X::LB),
            (Q::RightGrip, X::RB, X::RB),
            (Q::LeftStick, X::LeftStick, X::DPad),
            (Q::RightStick, X::RightStick, X::RightStick),
            (Q::A, X::A, X::A),
            (Q::B, X::B, X::Menu),
            (Q::X, X::X, X::X),
            (Q::Y, X::Y, X::View),
        ] {
            assert_eq!(gamepad::target(Base, q), base);
            assert_eq!(gamepad::target(Alternate, q), alternate)
        }
    }
    #[test]
    fn game_mode_is_only_in_theater_and_ends_with_it() {
        let mut rig = Rig::new();
        let s = Sample::default();
        rig.r.desktop.shell.theater = Default::default();
        rig.knock(s);
        rig.knock(s);
        assert!(!rig.game().on());
        rig.r
            .desktop
            .shell
            .theater
            .begin(rig.time as f32 / 1000., 1);
        rig.r.desktop.shell.theater.menu = true;
        rig.knock(s);
        rig.knock(s);
        assert!(rig.game().on());
        // X now goes to the game, so the taskbar it called back goes away.
        assert!(!rig.r.desktop.shell.theater.menu);
        rig.log().rumble = [0.8, 0.2];
        assert!(rig.sees(|_| true));
        rig.hold(0.1, s);
        assert_eq!(rig.r.desktop.rumble, [0.8, 0.2]);
        theater::exit(&mut rig.r);
        rig.hold(0.1, s);
        assert!(!rig.game().on());
        assert_eq!(rig.r.desktop.rumble, [0., 0.]);
        assert_eq!(rig.log().dropped, 1)
    }
    /// The pad keeps up with the hands while the compositor does not.
    #[test]
    fn the_pad_does_not_wait_for_a_frame() {
        let mut rig = Rig::new();
        rig.knock(Sample::default());
        rig.knock(Sample::default());
        assert!(rig.sees(|p| !p.pressed(Xbox::A)));
        let start = Instant::now();
        rig.hands.lock().unwrap().set(Quest::A, [1., 0.]);
        assert!(rig.sees(|p| p.pressed(Xbox::A)));
        assert!(start.elapsed() < Duration::from_millis(100));
    }
    #[test]
    fn a_pad_that_cannot_be_made_is_told() {
        let mut rig = Rig::new();
        rig.r.desktop.shell.game.open = Some(Box::new(|| anyhow::bail!("no uinput")));
        rig.knock(Sample::default());
        rig.knock(Sample::default());
        assert!(!rig.game().on());
        assert!(rig.r.desktop.shell.notifications.unread)
    }
}
