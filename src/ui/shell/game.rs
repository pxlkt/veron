//! Game mode. In theater, knocking the controllers together twice turns
//! them into an Xbox pad for the game, and twice again gives them back to
//! the desktop. A single knock switches to the layer with View, Menu and
//! the D-pad. A diagram above the taskbar shows which input goes where
//! each time the mapping changes, then fades.
use super::*;
use crate::gamepad::{
    self, Layer, Quest, Xbox,
    tap::{Tap, Taps},
};
use anyhow::Result;

/// The diagram stays this long after the mapping changes.
const STAY: f32 = 4.;
const SIZE: [f32; 2] = [720., 250.];
const TILT: f32 = 10.;
/// Mapping lines, and the color the lines the alternate layer moves take
/// on in it.
const LINE: [f64; 4] = [1., 1., 1., 0.5];
const MOVED: [f64; 4] = MINT;
const OUTLINE: [f64; 4] = [1., 1., 1., 0.85];

/// Makes the virtual pad.
pub type Open = Box<dyn FnMut() -> Result<Box<dyn gamepad::Device>>>;
#[derive(Default)]
pub struct Game {
    /// Unset, as in tests and headless runs, game mode cannot start.
    pub open: Option<Open>,
    /// The pad exists exactly while game mode is on.
    device: Option<Box<dyn gamepad::Device>>,
    taps: Taps,
    layer: Layer,
    /// 0 with the base layer's lines, 1 with the alternate's.
    lines: Tween,
    diagram: Tween,
    /// When the diagram last appeared.
    shown: f32,
    /// The controllers, last seen.
    hands: [Option<Matrix>; 2],
    held: Held,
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
        self.stick &= s.scroll.iter().any(|v| v.abs() >= STICK_REST);
        if self.stick {
            s.scroll = [0.; 2]
        }
        s
    }
}
impl Game {
    pub fn on(&self) -> bool {
        self.device.is_some()
    }
    /// The diagram on show for a layer, for drawing tests.
    #[cfg(test)]
    pub fn preview(&mut self, now: f32, layer: Layer) {
        self.layer = layer;
        self.lines
            .snap(f32::from(u8::from(layer == Layer::Alternate)));
        self.reveal(now)
    }
    fn reveal(&mut self, now: f32) {
        self.shown = now;
        self.diagram.toggle(now, true, PANEL, Ease::Spring)
    }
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
        time: local_time("%H:%M"),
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
        Ok(device) => s.game.device = Some(device),
        Err(e) => return fail(d, format!("Couldn't create the gamepad: {e:#}")),
    }
    // X now belongs to the game, so the taskbar it called goes.
    s.theater.menu = false;
    s.show(now, None);
    s.game.layer = Layer::Base;
    s.game.lines.toggle(now, false, PANEL, Ease::InOut);
    s.game.reveal(now);
    both(d, Cue::GameOn)
}
/// Game mode for a game that has just come on the screen.
pub fn start(d: &mut Desktop) {
    if !d.shell.game.on() {
        enter(d)
    }
}
fn leave(d: &mut Desktop) {
    let g = &mut d.shell.game;
    if g.device.take().is_none() {
        return;
    }
    d.rumble = [0.; 2];
    g.diagram.toggle(d.now, false, QUICK, Ease::Out);
    both(d, Cue::GameOff)
}
fn switch(d: &mut Desktop) {
    let (now, g) = (d.now, &mut d.shell.game);
    g.layer = g.layer.other();
    g.lines
        .toggle(now, g.layer == Layer::Alternate, PANEL, Ease::InOut);
    g.reveal(now);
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
        let tips = sample.poses.map(|p| p.map(|m| Pose(m).origin()));
        g.taps.feed(now, tips[0].zip(tips[1]).map(|(a, b)| [a, b]))
    } else {
        g.taps = Taps::default();
        None
    };
    match (tap, g.on()) {
        (Some(Tap::Double), false) => enter(d),
        (Some(Tap::Double), true) => leave(d),
        (Some(Tap::Single), true) => switch(d),
        _ => {}
    }
    let g = &mut d.shell.game;
    let Some(device) = &mut g.device else {
        return g.held.mask(sample);
    };
    g.held = Held::all();
    if let Err(e) = device.send(&gamepad::map(g.layer, &sample.pad)) {
        leave(d);
        fail(d, format!("The gamepad stopped: {e:#}"))
    }
    Sample::default()
}
/// Serve the game's rumble, end game mode with theater and fade the diagram.
pub fn update(d: &mut Desktop) {
    let now = d.now;
    if !d.shell.theater.active() {
        leave(d)
    }
    let g = &mut d.shell.game;
    if g.diagram.target() > 0. && now - g.shown > STAY {
        g.diagram.toggle(now, false, PANEL, Ease::Out)
    }
    let Some(device) = &mut g.device else { return };
    match device.rumble(now) {
        Ok(motors) => d.rumble = motors,
        Err(e) => {
            leave(d);
            fail(d, format!("The gamepad stopped: {e:#}"))
        }
    }
}

/// Where each input sits on the diagram, in its pixels. The Quest
/// controllers face out from either side of the Xbox pad.
fn xbox_at(x: Xbox) -> [f32; 2] {
    match x {
        Xbox::LT => [297., 40.],
        Xbox::RT => [423., 40.],
        Xbox::LB => [290., 63.],
        Xbox::RB => [430., 63.],
        Xbox::LeftStick | Xbox::L3 => [300., 108.],
        Xbox::RightStick | Xbox::R3 => [400., 140.],
        Xbox::DPad => [320., 140.],
        Xbox::View => [342., 104.],
        Xbox::Menu => [378., 104.],
        Xbox::X => [404., 106.],
        Xbox::Y => [420., 90.],
        Xbox::B => [436., 106.],
        Xbox::A => [420., 122.],
    }
}
/// Mirror a left-hand point or rectangle onto the right hand.
fn mirror_x(x: f32, width: f32, hand: usize) -> f32 {
    if hand == 0 { x } else { SIZE[0] - x - width }
}
fn quest_at(q: Quest) -> [f32; 2] {
    let [x, y] = match q {
        Quest::LeftStick | Quest::RightStick | Quest::LeftStickClick | Quest::RightStickClick => {
            [82., 118.]
        }
        Quest::LeftTrigger | Quest::RightTrigger => [150., 92.],
        Quest::LeftGrip | Quest::RightGrip => [130., 200.],
        Quest::X | Quest::A => [100., 160.],
        Quest::Y | Quest::B => [128., 142.],
    };
    [mirror_x(x, 0., q.hand()), y]
}
/// Half the width of each drawn control, where its line meets it.
fn quest_reach(q: Quest) -> f32 {
    match q {
        Quest::LeftStick | Quest::RightStick | Quest::LeftStickClick | Quest::RightStickClick => {
            STICK_R
        }
        Quest::LeftTrigger | Quest::RightTrigger => 8.,
        Quest::LeftGrip | Quest::RightGrip => 6.,
        Quest::A | Quest::B | Quest::X | Quest::Y => QUEST_BUTTON_R,
    }
}
fn xbox_reach(x: Xbox) -> f32 {
    match x {
        Xbox::LT | Xbox::RT => 15.,
        Xbox::LB | Xbox::RB => 0.,
        Xbox::LeftStick | Xbox::RightStick | Xbox::L3 | Xbox::R3 => STICK_R,
        Xbox::DPad => 12.,
        Xbox::View | Xbox::Menu => 5.,
        Xbox::A | Xbox::B | Xbox::X | Xbox::Y => XBOX_BUTTON_R,
    }
}
const STICK_R: f32 = 13.;
const QUEST_BUTTON_R: f32 = 9.;
const XBOX_BUTTON_R: f32 = 8.;
fn letter(q: Quest) -> Option<&'static str> {
    Some(match q {
        Quest::A => "A",
        Quest::B => "B",
        Quest::X => "X",
        Quest::Y => "Y",
        _ => return None,
    })
}
fn circle([x, y]: [f32; 2], r: f32) -> Rect {
    [x - r, y - r, r * 2., r * 2.]
}
fn mix(a: [f64; 4], b: [f64; 4], t: f32) -> [f64; 4] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t as f64)
}
fn quest(c: &mut Canvas, hand: usize) {
    let rect = |[x, y, w, h]: Rect| [mirror_x(x, w, hand), y, w, h];
    let point = |[x, y]: [f32; 2]| [mirror_x(x, 0., hand), y];
    c.outline(rect([52., 84., 96., 92.]), 40., 2., OUTLINE);
    let handle = [
        Seg::Move(point([76., 172.])),
        Seg::Curve(point([78., 200.]), point([86., 226.]), point([104., 232.])),
        Seg::Curve(
            point([118., 236.]),
            point([126., 224.]),
            point([124., 206.]),
        ),
        Seg::Line(point([122., 174.])),
    ];
    c.stroke(handle.into(), 2., OUTLINE);
    // The trigger and the grip are underneath; tabs stand in for them.
    c.outline(rect([142., 84., 16., 16.]), 5., 2., OUTLINE);
    c.outline(rect([124., 186., 12., 28.]), 5., 2., OUTLINE);
    let sides = [
        [
            Quest::LeftStick,
            Quest::LeftTrigger,
            Quest::LeftGrip,
            Quest::X,
            Quest::Y,
        ],
        [
            Quest::RightStick,
            Quest::RightTrigger,
            Quest::RightGrip,
            Quest::A,
            Quest::B,
        ],
    ];
    for q in sides[hand] {
        let at = quest_at(q);
        match q.kind() {
            gamepad::Kind::Stick => {
                c.outline(circle(at, STICK_R), STICK_R, 2., OUTLINE);
                c.label(rect([62., 134., 40., 12.]), "Stick", 10., Ink::Dim)
            }
            _ => match letter(q) {
                Some(l) => {
                    let r = circle(at, QUEST_BUTTON_R);
                    c.outline(r, QUEST_BUTTON_R, 1.5, OUTLINE);
                    c.label(r, l, 10., Ink::Bright)
                }
                None if q.kind() == gamepad::Kind::Trigger => {
                    c.label(rect([126., 66., 48., 14.]), "Trigger", 10., Ink::Dim)
                }
                None => c.label(rect([136., 216., 36., 14.]), "Grip", 10., Ink::Dim),
            },
        }
    }
}
fn xbox(c: &mut Canvas, lit: impl Fn(Xbox) -> f32) {
    let body = [
        Seg::Move([290., 70.]),
        Seg::Curve([320., 62.], [400., 62.], [430., 70.]),
        Seg::Curve([470., 80.], [492., 120.], [500., 170.]),
        Seg::Curve([506., 205.], [488., 222.], [468., 212.]),
        Seg::Curve([448., 202.], [432., 178.], [410., 174.]),
        Seg::Line([310., 174.]),
        Seg::Curve([288., 178.], [272., 202.], [252., 212.]),
        Seg::Curve([232., 222.], [214., 205.], [220., 170.]),
        Seg::Curve([228., 120.], [250., 80.], [290., 70.]),
        Seg::Close,
    ];
    c.stroke(body.into(), 2., OUTLINE);
    for side in [1., -1.] {
        let x = |v: f32| if side > 0. { v } else { SIZE[0] - v };
        let bumper = [
            Seg::Move([x(262.), 72.]),
            Seg::Curve([x(270.), 61.], [x(290.), 57.], [x(316.), 59.]),
        ];
        c.stroke(bumper.into(), 3., OUTLINE);
    }
    for t in [Xbox::LT, Xbox::RT] {
        let [x, y] = xbox_at(t);
        c.outline([x - 15., y - 10., 30., 20.], 6., 2., OUTLINE)
    }
    for s in [Xbox::LeftStick, Xbox::RightStick] {
        c.outline(circle(xbox_at(s), STICK_R), STICK_R, 2., OUTLINE)
    }
    let [x, y] = xbox_at(Xbox::DPad);
    let cross = [
        [-6., -12.],
        [6., -12.],
        [6., -6.],
        [12., -6.],
        [12., 6.],
        [6., 6.],
        [6., 12.],
        [-6., 12.],
        [-6., 6.],
        [-12., 6.],
        [-12., -6.],
        [-6., -6.],
    ]
    .map(|[dx, dy]| Seg::Line([x + dx, y + dy]));
    let mut path = vec![Seg::Move([x - 6., y - 12.])];
    path.extend(cross);
    path.push(Seg::Close);
    c.stroke(path, 1.5, OUTLINE);
    for b in [Xbox::View, Xbox::Menu] {
        c.outline(circle(xbox_at(b), 5.), 3., 1.5, OUTLINE)
    }
    for (b, l) in [
        (Xbox::A, "A"),
        (Xbox::B, "B"),
        (Xbox::X, "X"),
        (Xbox::Y, "Y"),
    ] {
        let r = circle(xbox_at(b), XBOX_BUTTON_R);
        c.outline(r, XBOX_BUTTON_R, 1.5, OUTLINE);
        c.label(r, l, 9., Ink::Alpha(0.35 + 0.6 * lit(b) as f64))
    }
    // Names for the inputs that are not plain to see, dim while nothing
    // drives them.
    for (x, name, [dx, dy, w]) in [
        (Xbox::LT, "LT", [-15., -30., 30.]),
        (Xbox::RT, "RT", [-15., -30., 30.]),
        (Xbox::LB, "LB", [-54., -7., 26.]),
        (Xbox::RB, "RB", [28., -7., 26.]),
        (Xbox::View, "View", [-20., 8., 32.]),
        (Xbox::Menu, "Menu", [-12., 8., 32.]),
        (Xbox::DPad, "D-pad", [-20., 14., 40.]),
    ] {
        let [px, py] = xbox_at(x);
        let ink = Ink::Alpha(0.35 + 0.6 * lit(x) as f64);
        c.label([px + dx, py + dy, w, 12.], name, 10., ink)
    }
}
/// The mapping diagram, while it shows.
pub fn draw(d: &Desktop) -> Option<Spec> {
    let s = &d.shell;
    let g = &s.game;
    let a = g.diagram.value(d.now);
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
    for q in Quest::ALL {
        // Lines run from the side of a Quest control that faces the pad to
        // the side of the pad's control that faces that hand.
        let toward = if q.hand() == 0 { 1. } else { -1. };
        let [base, alternate] = [Layer::Base, Layer::Alternate].map(|l| {
            let x = gamepad::target(l, q);
            let [px, py] = xbox_at(x);
            [px - toward * xbox_reach(x), py]
        });
        let moved = base != alternate;
        let to: [f32; 2] = std::array::from_fn(|i| base[i] + (alternate[i] - base[i]) * t);
        let [qx, qy] = quest_at(q);
        let from = [qx + toward * quest_reach(q), qy];
        let mid = (from[0] + to[0]) / 2.;
        let color = if moved { mix(LINE, MOVED, t) } else { LINE };
        let path = vec![
            Seg::Move(from),
            Seg::Curve([mid, from[1]], [mid, to[1]], to),
        ];
        c.stroke(path, 1.5, color);
        c.fill(circle(to, 3.), 3., color)
    }
    quest(&mut c, 0);
    quest(&mut c, 1);
    xbox(&mut c, lit);
    let hint = [
        "Knock once for View, Menu and the D-pad · twice to leave",
        "Knock once for Y, B and the left stick · twice to leave",
    ];
    for (i, text) in hint.into_iter().enumerate() {
        let shown = if i == 0 { 1. - t } else { t };
        c.label(
            [0., 222., SIZE[0], 20.],
            text,
            12.,
            Ink::Alpha(0.58 * shown as f64),
        )
    }
    let half = SIZE[1] * UNIT * TILT.to_radians().cos() / 2.;
    let pose = s.anchor(
        d,
        taskbar::TOP + PANEL_GAP + half - PANEL_RISE * (1. - a),
        taskbar::DEPTH + PANEL_BEHIND,
        TILT,
    );
    Some(c.finish("game", pose, a))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::Pad;
    use std::{cell::RefCell, rc::Rc};
    #[derive(Default)]
    struct Log {
        made: usize,
        dropped: usize,
        sent: Vec<Pad>,
        rumble: [f32; 2],
    }
    struct Fake(Rc<RefCell<Log>>);
    impl gamepad::Device for Fake {
        fn send(&mut self, pad: &Pad) -> Result<()> {
            self.0.borrow_mut().sent.push(*pad);
            Ok(())
        }
        fn rumble(&mut self, _: f32) -> Result<[f32; 2]> {
            Ok(self.0.borrow().rumble)
        }
    }
    impl Drop for Fake {
        fn drop(&mut self) {
            self.0.borrow_mut().dropped += 1
        }
    }
    /// A desktop in theater with a fake pad, driven frame by frame.
    struct Rig {
        r: Registry,
        log: Rc<RefCell<Log>>,
        time: u32,
    }
    impl Rig {
        fn new() -> Self {
            let mut r = Registry::default();
            let log = Rc::new(RefCell::new(Log::default()));
            let shared = log.clone();
            r.desktop.shell.game.open = Some(Box::new(move || {
                shared.borrow_mut().made += 1;
                Ok(Box::new(Fake(shared.clone())) as Box<dyn gamepad::Device>)
            }));
            r.desktop.shell.theater.begin(0., 1);
            Self { r, log, time: 0 }
        }
        /// One 90 Hz frame with the tips `apart` and the sample `s`.
        fn frame(&mut self, apart: f32, mut s: Sample) -> Sample {
            self.time += 11;
            super::super::update(&mut self.r, self.time);
            let tip = |x: f32| [[1., 0., 0., x], [0., 1., 0., 1.2], [0., 0., 1., -0.3]];
            s.poses = [Some(tip(0.)), Some(tip(apart))];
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
            for d in (0..8).map(|i| 0.4 - i as f32 * 0.04).chain([0.1, 0.25]) {
                self.frame(d, s);
            }
        }
        fn game(&self) -> &Game {
            &self.r.desktop.shell.game
        }
    }
    #[test]
    fn knocks_enter_switch_layers_and_leave() {
        let mut rig = Rig::new();
        let mut s = Sample::default();
        s.pad.set(Quest::Y, [1., 0.]);
        s.buttons[crate::registry::Action::Radial as usize] = true;
        // Y is the game's: held, it never brings the desktop round.
        s.buttons[crate::registry::Action::Face as usize] = true;
        // Before: the desktop sees B.
        assert!(rig.frame(0.4, s).buttons[crate::registry::Action::Radial as usize]);
        rig.knock(s);
        rig.knock(s);
        assert!(rig.game().on());
        assert_eq!(rig.log.borrow().made, 1);
        assert!(rig.r.desktop.cues.iter().any(|c| c.0 == Cue::GameOn));
        // The desktop sees nothing while the game has the controls.
        let seen = rig.hold(0.5, s);
        assert!(!seen.buttons.contains(&true));
        assert!(seen.poses.iter().all(Option::is_none));
        let last = *rig.log.borrow().sent.last().unwrap();
        assert!(last.pressed(Xbox::Y) && !last.pressed(Xbox::View));
        assert!(draw(&rig.r.desktop).is_some());
        // One knock: Y is View once the double window has passed.
        rig.r.desktop.cues.clear();
        rig.knock(s);
        rig.hold(gamepad::tap::DOUBLE + 0.05, s);
        let last = *rig.log.borrow().sent.last().unwrap();
        assert!(last.pressed(Xbox::View) && !last.pressed(Xbox::Y));
        assert_eq!(
            rig.r
                .desktop
                .cues
                .iter()
                .filter(|c| c.0 == Cue::Press)
                .count(),
            2
        );
        // The diagram fades after a while.
        rig.hold(STAY + 1., s);
        assert!(draw(&rig.r.desktop).is_none());
        // Twice more leaves, and B held through it stays hidden until let go.
        rig.knock(s);
        rig.knock(s);
        assert!(!rig.game().on());
        assert_eq!(rig.log.borrow().dropped, 1);
        assert!(rig.r.desktop.cues.iter().any(|c| c.0 == Cue::GameOff));
        let seen = rig.frame(0.4, s);
        assert!(!seen.buttons[crate::registry::Action::Radial as usize]);
        assert!(seen.poses[0].is_some());
        rig.frame(0.4, Sample::default());
        assert!(rig.frame(0.4, s).buttons[crate::registry::Action::Radial as usize]);
        // Entering again starts on the base layer.
        rig.knock(s);
        rig.knock(s);
        rig.hold(0.1, s);
        assert!(rig.log.borrow().sent.last().unwrap().pressed(Xbox::Y));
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
        rig.log.borrow_mut().rumble = [0.8, 0.2];
        rig.hold(0.1, s);
        assert_eq!(rig.r.desktop.rumble, [0.8, 0.2]);
        theater::exit(&mut rig.r);
        rig.hold(0.1, s);
        assert!(!rig.game().on());
        assert_eq!(rig.r.desktop.rumble, [0., 0.]);
        assert_eq!(rig.log.borrow().dropped, 1)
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
