//! The radial menu. B opens it on the laser of the controller that pressed
//! it, just beyond its tip and turned as the controller is, and it stays
//! there while you choose: the wedge in the direction the laser (or the
//! stick) has gone since is the one meant. So the menu's right and up are the
//! hand's own, however the hand is held, and moving the hand and turning the
//! wrist both work. Letting go of B or pulling a trigger picks it.
use super::*;
/// Outer and inner radius of the ring, and the slit between its wedges.
pub const RADIUS: f32 = 97.;
pub const HOLE: f32 = 24.;
pub const SLIT: f32 = 8.;
/// The angle each wedge spans.
pub const SPAN: f32 = std::f32::consts::TAU / Wedge::ALL.len() as f32;
/// Room around the ring for the hovered wedge's glow.
const MARGIN: f32 = 22.;
const SIZE: f32 = (RADIUS + MARGIN) * 2.;
/// At the hand it is drawn at this share of the mockup's size, about
/// 22 cm across the ring: the controller, which is in front of its middle,
/// leaves the wedges' labels in view.
const SHRINK: f32 = 0.8;
/// It floats this far beyond the controller's tip, along its laser.
const AHEAD: f32 = 0.12;
/// It turns away from the head no further than this, to stay readable from a
/// controller that points well past where the user looks.
const ASKEW: f32 = 0.96;
/// It grows from this share of its size as it opens.
const SMALL: f32 = 0.55;
/// The stick means a wedge past this deflection.
const STICK: f32 = 0.5;
/// The hand means a wedge once its laser has gone this far across the menu
/// from where it opened, in meters. Inside it nothing is meant.
const DEAD: f32 = 0.03;
/// The hub's dot follows the hand or stick this far, in mockup pixels.
const NUDGE: f32 = HOLE - SLIT / 2. - 8.;
// Linux evdev key numbers.
const C: u16 = 46;
const V: u16 = 47;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum Wedge {
    Screenshot,
    Copy,
    Keyboard,
    Paste,
}
impl Wedge {
    pub const ALL: [Self; 4] = [Self::Screenshot, Self::Copy, Self::Keyboard, Self::Paste];
    pub fn label(self) -> &'static str {
        match self {
            Self::Screenshot => "Screenshot",
            Self::Copy => "Copy",
            Self::Keyboard => "Keyboard",
            Self::Paste => "Paste",
        }
    }
    fn glyph(self) -> Glyph {
        match self {
            Self::Screenshot => Glyph::Camera,
            Self::Copy => Glyph::Copy,
            Self::Keyboard => Glyph::Keyboard,
            Self::Paste => Glyph::Paste,
        }
    }
    /// Where its middle points, counterclockwise from the right with y up:
    /// Screenshot on top, Copy left, Keyboard below, Paste right.
    pub fn angle(self) -> f32 {
        let i = Self::ALL.iter().position(|w| *w == self).unwrap();
        std::f32::consts::FRAC_PI_2 + i as f32 * SPAN
    }
    /// The wedge whose sector holds this direction, y up.
    fn toward([x, y]: [f32; 2]) -> Self {
        let a = y.atan2(x);
        let off = |w: &Self| crate::geom::wrap(a - w.angle()).abs();
        Self::ALL
            .into_iter()
            .min_by(|a, b| off(a).total_cmp(&off(b)))
            .unwrap()
    }
}
struct Menu {
    /// The hand that opened it, whose B closes it.
    hand: usize,
    /// What Copy and Paste go to.
    window: Option<Id>,
    pose: Matrix,
    /// How far the hand has gone since it opened, in the menu's plane, y up.
    moved: [f32; 2],
    /// The stick, y up.
    stick: [f32; 2],
    hover: Option<Wedge>,
}
impl Menu {
    /// Where the hub's dot sits: toward what the hand or stick means, at
    /// the hub's edge once that is a wedge.
    fn nudge(&self) -> [f32; 2] {
        let [sx, sy] = self.stick;
        let v = if sx.hypot(sy) > STICK {
            self.stick.map(|v| v / STICK)
        } else {
            self.moved.map(|v| v / DEAD)
        };
        let reach = v[0].hypot(v[1]).max(1.);
        v.map(|v| v / reach * NUDGE)
    }
}
#[derive(Default)]
pub struct State {
    /// Kept while it fades out.
    menu: Option<Menu>,
    pub show: Tween,
    glow: [Tween; Wedge::ALL.len()],
    /// The menu had the controls this frame, so nothing else acts on them.
    pub engaged: bool,
}
impl State {
    fn open(&self) -> bool {
        self.menu.is_some() && self.show.target() > 0.
    }
    /// A menu at `pose`, hovering a wedge, for drawing tests.
    #[cfg(test)]
    pub fn preview(&mut self, now: f32, pose: Matrix) {
        self.menu = Some(Menu {
            hand: 1,
            window: None,
            pose,
            moved: [0., DEAD * 2.],
            stick: [0.; 2],
            hover: Some(Wedge::Screenshot),
        });
        self.show.toggle(now, true, QUICK, Ease::Spring)
    }
}
/// The wedge a stick deflection or a move of the hand (meters in the
/// menu's plane) means: the one in that direction, however far. Both are
/// y up, and the stick wins.
pub fn pick(stick: [f32; 2], moved: [f32; 2]) -> Option<Wedge> {
    if stick[0].hypot(stick[1]) > STICK {
        return Some(Wedge::toward(stick));
    }
    (moved[0].hypot(moved[1]) > DEAD).then(|| Wedge::toward(moved))
}
/// The point of the hand that chooses: a little along its laser, so that it
/// goes with a turn of the wrist as well as a move of the hand.
fn reach(ray: Matrix) -> Matrix {
    Pose(ray).translate_local(0., 0., -AHEAD)
}
/// Where the menu floats for a hand at `ray`: on its laser and turned as it
/// is, but for what would turn it too far from the head to be read.
pub fn pose(ray: Matrix, head: Option<Matrix>) -> Matrix {
    let m = Pose(reach(ray));
    let Some(head) = head.map(|h| Pose(h).origin()) else {
        return m.0;
    };
    let at = m.origin();
    let to: [f32; 3] = std::array::from_fn(|i| head[i] - at[i]);
    // The controller's +Z points back along its laser, toward the user.
    let axis = cross(m.axis(2), to);
    let [across, along] = [dot(axis, axis).sqrt(), dot(m.axis(2), to)];
    let over = across.atan2(along) - ASKEW;
    if over <= 0. {
        return m.0;
    }
    // Pointing straight back at the head, any way round will do.
    let axis = if across > 1e-4 {
        axis.map(|v| v / across)
    } else {
        m.axis(0)
    };
    m.about(at, axis, over)
}
/// The window Copy and Paste go to: the one the hand's laser is on, if
/// nothing of the shell is in front of it, else the focused one.
fn target(frame: &[Spec], ray: Matrix, client: Option<Client>, focused: Option<Id>) -> Option<Id> {
    let reach = client.map_or(f32::INFINITY, |c| c.distance);
    match crate::ui::touch(frame, ray).filter(|t| t.distance < reach) {
        // A window's pill, bar or handle is that window's.
        Some(t) => t.spec.owner,
        None => client.map(|c| c.id),
    }
    .or(focused)
}
/// B and, while the menu is open, the hand, the stick and the triggers.
/// Returns whether the menu has the controls this frame.
pub fn input(
    router: &Router,
    r: &mut Registry,
    sample: &Sample,
    clients: [Option<Client>; 2],
) -> bool {
    use crate::registry::Action::{Click, Radial};
    let edge = |action: crate::registry::Action| {
        (
            sample.buttons[action as usize],
            router.buttons[action as usize],
        )
    };
    let now = r.desktop.now;
    // The right hand's B first, if both come down at once.
    if edge(Radial) == (true, false)
        && let Some(hand) = [1, 0].into_iter().find(|&h| sample.radial[h])
        && let Some(ray) = sample.poses[hand]
    {
        let window = target(&r.desktop.frame, ray, clients[hand], r.focused());
        let d = &mut r.desktop;
        let pose = pose(ray, d.shell.head);
        d.cues.push((Cue::Press, hand, pose));
        let state = &mut d.shell.radial;
        state.menu = Some(Menu {
            hand,
            window,
            pose,
            moved: [0.; 2],
            stick: [0.; 2],
            hover: None,
        });
        state.show.toggle(now, true, QUICK, Ease::Spring)
    }
    let state = &mut r.desktop.shell.radial;
    state.engaged = state.open();
    if !state.engaged {
        return false;
    }
    let menu = state.menu.as_mut().expect("open");
    // A hand that loses tracking keeps where it was last seen.
    if let Some(ray) = sample.poses[menu.hand] {
        let [x, y, _] = Pose(Pose(reach(ray)).within(menu.pose)).origin();
        menu.moved = [x, y]
    }
    // The stick's y runs down, as scrolling does.
    menu.stick = [sample.scroll[0], -sample.scroll[1]];
    menu.hover = pick(menu.stick, menu.moved);
    let released = !sample.radial[menu.hand];
    let trigger = edge(Click) == (true, false);
    if released || trigger {
        let (hand, window, hover, pose) = (menu.hand, menu.window, menu.hover, menu.pose);
        state.show.toggle(now, false, QUICK, Ease::Out);
        if let Some(wedge) = hover {
            r.desktop.cues.push((Cue::Press, hand, pose));
            choose(r, window, wedge)
        }
    }
    true
}
/// Copy and paste are the window's own, asked for with its shortcut.
fn choose(r: &mut Registry, window: Option<Id>, wedge: Wedge) {
    let key = match wedge {
        Wedge::Screenshot => return screenshot::start(&mut r.desktop),
        Wedge::Keyboard => return keyboard::toggle_apart(&mut r.desktop),
        Wedge::Copy => C,
        Wedge::Paste => V,
    };
    let Some(window) = window else {
        return;
    };
    r.command(Command::Focus(Some(window)));
    keyboard::tap(r, key, Some(keyboard::CTRL))
}
pub fn update(s: &mut Shell, now: f32) {
    let state = &mut s.radial;
    let hover = state.menu.as_ref().and_then(|m| m.hover);
    for (wedge, glow) in Wedge::ALL.into_iter().zip(&mut state.glow) {
        let on = state.show.target() > 0. && hover == Some(wedge);
        glow.toggle(now, on, HOVER_FADE, Ease::Out)
    }
    if state.show.target() == 0. && state.show.value(now) <= 0. {
        state.menu = None
    }
}
pub fn draw(d: &Desktop) -> Option<Spec> {
    let state = &d.shell.radial;
    let menu = state.menu.as_ref()?;
    let a = state.show.value(d.now);
    if a <= 0. {
        return None;
    }
    let mut c = Canvas::new(SIZE, SIZE);
    let center = [SIZE / 2.; 2];
    for (wedge, glow) in Wedge::ALL.into_iter().zip(&state.glow) {
        c.wedge(center, wedge, glow.value(d.now));
        let middle = (HOLE + RADIUS) / 2.;
        let x = center[0] + wedge.angle().cos() * middle;
        let y = center[1] - wedge.angle().sin() * middle;
        c.glyph(
            wedge.glyph(),
            [x - 12., y - 24., 24., 24.],
            24.,
            Ink::Bright,
        );
        c.text([x - 36., y + 4., 72., 18.], wedge.label(), 12.)
    }
    let hub = HOLE - SLIT / 2.;
    c.fill(
        [center[0] - hub, center[1] - hub, hub * 2., hub * 2.],
        hub,
        HUB,
    );
    let [nx, ny] = menu.nudge();
    let dot = [center[0] + nx, center[1] - ny];
    c.fill([dot[0] - 6., dot[1] - 6., 12., 12.], 6., WHITE);
    let mut spec = c.finish("radial", menu.pose, a);
    let scale = SHRINK * (SMALL + (1. - SMALL) * a);
    spec.size = spec.size.map(|v| v * scale);
    Some(spec)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Action;
    #[test]
    fn the_direction_alone_picks_a_wedge() {
        let rest = [0.; 2];
        assert_eq!(pick(rest, rest), None);
        // The stick, y up.
        assert_eq!(pick([-0.8, 0.], rest), Some(Wedge::Copy));
        assert_eq!(pick([0.8, 0.], rest), Some(Wedge::Paste));
        assert_eq!(pick([0., 0.8], rest), Some(Wedge::Screenshot));
        assert_eq!(pick([0.3, 0.2], rest), None);
        // Each wedge owns a quarter of the circle.
        assert_eq!(pick([-0.5, 0.6], rest), Some(Wedge::Screenshot));
        assert_eq!(pick([-0.6, 0.2], rest), Some(Wedge::Copy));
        assert_eq!(pick([0.6, -0.5], rest), Some(Wedge::Paste));
        assert_eq!(pick([0.5, -0.6], rest), Some(Wedge::Keyboard));
        assert_eq!(pick([0., -0.8], rest), Some(Wedge::Keyboard));
        // The hand: a small dead zone in the middle means nothing.
        assert_eq!(pick(rest, [0.01, 0.02]), None);
        assert_eq!(pick(rest, [-DEAD * 0.9, 0.]), None);
        assert_eq!(pick(rest, [-0.05, 0.01]), Some(Wedge::Copy));
        assert_eq!(pick(rest, [0.04, -0.03]), Some(Wedge::Paste));
        assert_eq!(pick(rest, [0., 0.05]), Some(Wedge::Screenshot));
        // However far it goes, past the ring and beyond, the wedge stays.
        assert_eq!(pick(rest, [-0.6, 0.1]), Some(Wedge::Copy));
        assert_eq!(pick(rest, [3., -2.]), Some(Wedge::Paste));
        assert_eq!(pick(rest, [0.2, 40.]), Some(Wedge::Screenshot));
        // The stick outranks the hand.
        assert_eq!(pick([0.9, 0.], [-0.5, 0.]), Some(Wedge::Paste))
    }
    #[test]
    fn the_wedges_share_the_circle() {
        use std::f32::consts::PI;
        let angles = Wedge::ALL.map(|w| crate::geom::wrap(w.angle()));
        assert!((angles[0] - PI / 2.).abs() < 1e-5, "{angles:?}");
        assert!((angles[1].abs() - PI).abs() < 1e-5, "{angles:?}");
        assert!((angles[2] + PI / 2.).abs() < 1e-5, "{angles:?}");
        assert!(angles[3].abs() < 1e-5, "{angles:?}");
    }
    const HEAD: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 1.6], [0., 0., 1., 0.]];
    /// A controller at `at`, pointing ahead (−Z) and a little down.
    fn hand(at: [f32; 3]) -> Matrix {
        let tilted = Pose([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]]).about(
            [0.; 3],
            [1., 0., 0.],
            -0.4,
        );
        let mut m = tilted;
        for i in 0..3 {
            m[i][3] = at[i]
        }
        m
    }
    struct Rig {
        r: Registry,
        router: Router,
        sample: Sample,
        time: u32,
    }
    impl Rig {
        fn new() -> Self {
            let mut r = Registry::default();
            r.desktop.shell.head = Some(HEAD);
            super::super::update(&mut r, 0);
            Self {
                r,
                router: Router::default(),
                sample: Sample::default(),
                time: 0,
            }
        }
        /// One frame: input as the router sees it, then the shell's update.
        fn frame(&mut self, clients: [Option<Client>; 2]) -> bool {
            self.time += 16;
            super::super::update(&mut self.r, self.time);
            let engaged = input(&self.router, &mut self.r, &self.sample, clients);
            self.router.buttons = self.sample.buttons;
            engaged
        }
        fn b(&mut self, hand: usize, down: bool) {
            self.sample.radial[hand] = down;
            self.sample.buttons[Action::Radial as usize] = self.sample.radial.contains(&true);
        }
        fn menu(&self) -> &Menu {
            self.r.desktop.shell.radial.menu.as_ref().unwrap()
        }
        fn keys(&mut self) -> Vec<u16> {
            std::mem::take(&mut self.r.commands)
                .into_iter()
                .filter_map(|c| match c {
                    Command::Key(k, true, _) => Some(k),
                    _ => None,
                })
                .collect()
        }
    }
    #[test]
    fn it_opens_at_whichever_hand_with_nothing_under_the_laser() {
        for opener in [0, 1] {
            let mut rig = Rig::new();
            let tip = [if opener == 0 { -0.25 } else { 0.25 }, 1.2, -0.4];
            rig.sample.poses = [
                Some(hand([-0.25, 1.2, -0.4])),
                Some(hand([0.25, 1.2, -0.4])),
            ];
            rig.b(opener, true);
            assert!(rig.frame([None; 2]), "B opens it over nothing at all");
            let menu = rig.menu();
            assert_eq!((menu.hand, menu.window, menu.hover), (opener, None, None));
            // On that hand's laser, turned as the hand is.
            let m = Pose(menu.pose);
            let at = m.origin();
            let gap: [f32; 3] = std::array::from_fn(|i| at[i] - tip[i]);
            assert!((dot(gap, gap).sqrt() - AHEAD).abs() < 1e-4, "{gap:?}");
            for i in 0..3 {
                let along = dot(m.axis(i), Pose(hand(tip)).axis(i));
                assert!(along > 0.9999, "{i}: {along}")
            }
            assert_eq!(rig.r.desktop.cues.last().unwrap().1, opener);
            // It stays where it opened while the hand moves. Up, far past
            // the ring, still means Screenshot.
            let mut moved = tip;
            moved[1] += 0.6;
            rig.sample.poses[opener] = Some(hand(moved));
            assert!(rig.frame([None; 2]));
            assert_eq!(Pose(rig.menu().pose).origin(), at);
            assert_eq!(rig.menu().hover, Some(Wedge::Screenshot));
            // The other hand's B does not close it; this one's does, and picks.
            rig.b(1 - opener, true);
            rig.frame([None; 2]);
            assert!(rig.r.desktop.shell.radial.open());
            rig.b(1 - opener, false);
            rig.b(opener, false);
            rig.frame([None; 2]);
            assert!(!rig.r.desktop.shell.radial.open());
            assert!(matches!(
                rig.r.desktop.shell.screenshot.phase,
                screenshot::Phase::Counting { .. }
            ));
            assert!(rig.keys().is_empty());
        }
    }
    #[test]
    fn its_directions_are_the_hands_own() {
        let tip = [0.25, 1.2, -0.4];
        let level = Pose(hand(tip));
        // Rolled over as a hand is that rests on its side, and pointing off.
        for (roll, yaw) in [(0., 0.), (-1.2, 0.), (0.8, 0.5)] {
            let rolled = Pose(level.about(tip, level.axis(2), roll));
            let held = rolled.about(tip, [0., 1., 0.], yaw);
            let mut rig = Rig::new();
            rig.sample.poses[1] = Some(held);
            rig.b(1, true);
            rig.frame([None; 2]);
            let mut meant = |ray: Matrix| {
                rig.sample.poses[1] = Some(ray);
                rig.frame([None; 2]);
                rig.menu().hover
            };
            assert_eq!(meant(held), None);
            let h = Pose(held);
            assert_eq!(meant(h.translate_local(0.05, 0., 0.)), Some(Wedge::Paste));
            assert_eq!(
                meant(h.translate_local(0., 0.05, 0.)),
                Some(Wedge::Screenshot)
            );
            // The wrist alone does it too: up, and to the left.
            let turned = |axis: usize, by: f32| h.about(tip, h.axis(axis), by);
            assert_eq!(meant(turned(0, 0.35)), Some(Wedge::Screenshot));
            assert_eq!(meant(turned(1, 0.35)), Some(Wedge::Copy));
            assert_eq!(meant(turned(0, 0.1)), None, "a press moves it a little")
        }
    }
    #[test]
    fn it_can_be_read_wherever_the_hand_points() {
        let tip = [0.25, 1.2, -0.4];
        let level = Pose(hand(tip));
        for turn in [0.3, 1.2, 2.4, std::f32::consts::PI] {
            for axis in [0, 1] {
                let m = Pose(pose(level.about(tip, level.axis(axis), turn), Some(HEAD)));
                let to: [f32; 3] = std::array::from_fn(|i| HEAD[i][3] - m.origin()[i]);
                let facing = dot(to, m.axis(2)) / dot(to, to).sqrt();
                assert!(facing > ASKEW.cos() - 1e-3, "{axis} {turn}: {facing}");
            }
        }
    }
    #[test]
    fn copy_and_paste_go_to_the_window_under_the_laser() {
        let tip = [0.25, 1.2, -0.4];
        let mut rig = Rig::new();
        let laser = Some(Client {
            distance: 1.,
            id: 7,
        });
        // Opened over window 7: back to the middle and a little left is
        // still Copy, and the trigger picks it.
        rig.sample.poses[1] = Some(hand(tip));
        rig.b(1, true);
        rig.frame([None, laser]);
        assert_eq!(rig.menu().window, Some(7));
        rig.sample.poses[1] = Some(hand([tip[0] - 0.2, tip[1], tip[2]]));
        rig.frame([None, None]);
        assert_eq!(rig.menu().hover, Some(Wedge::Copy));
        rig.sample.buttons[Action::Click as usize] = true;
        rig.frame([None, None]);
        assert!(matches!(
            rig.r.commands.front(),
            Some(Command::Focus(Some(7)))
        ));
        assert_eq!(rig.keys(), [keyboard::CTRL, C]);
        // Over nothing with nothing focused, they do nothing. The stick
        // picks Paste here, pushed right.
        rig.b(1, false);
        rig.sample.buttons[Action::Click as usize] = false;
        rig.frame([None; 2]);
        rig.sample.poses[1] = Some(hand(tip));
        rig.b(1, true);
        rig.frame([None; 2]);
        assert_eq!(rig.menu().window, None);
        rig.sample.scroll = [0.9, 0.];
        rig.frame([None; 2]);
        assert_eq!(rig.menu().hover, Some(Wedge::Paste));
        rig.b(1, false);
        rig.frame([None; 2]);
        assert!(!rig.r.desktop.shell.radial.open());
        assert!(rig.r.commands.is_empty());
    }
    #[test]
    fn keyboard_brings_one_out_and_puts_it_away() {
        let tip = [0.25, 1.2, -0.4];
        let mut rig = Rig::new();
        for open in [true, false] {
            rig.sample.poses[1] = Some(hand(tip));
            rig.b(1, true);
            rig.frame([None; 2]);
            rig.sample.poses[1] = Some(hand([tip[0], tip[1] - 0.1, tip[2]]));
            rig.frame([None; 2]);
            assert_eq!(rig.menu().hover, Some(Wedge::Keyboard));
            rig.b(1, false);
            rig.frame([None; 2]);
            assert_eq!(rig.r.desktop.shell.keyboard.apart.open(), open);
        }
        assert!(rig.r.commands.is_empty());
    }
    #[test]
    fn without_a_window_under_the_laser_the_focused_one_is_meant() {
        let ray = hand([0., 1.2, 0.]);
        let laser = Some(Client {
            distance: 1.,
            id: 7,
        });
        assert_eq!(target(&[], ray, laser, Some(3)), Some(7));
        assert_eq!(target(&[], ray, None, Some(3)), Some(3));
        assert_eq!(target(&[], ray, None, None), None);
        // A panel in front of the window has the laser: the window is not
        // under it.
        let ahead = Pose(ray).translate_local(0., 0., -0.5);
        let panel = Canvas::new(400., 400.).finish("panel", ahead, 1.);
        assert_eq!(target(&[panel], ray, laser, Some(3)), Some(3));
        // A window's own pill in front of it is that window.
        let mut pill = Canvas::new(400., 400.).finish("pill", ahead, 1.);
        pill.owner = Some(9);
        assert_eq!(target(&[pill], ray, laser, None), Some(9));
    }
    #[test]
    fn letting_go_in_the_dead_zone_picks_nothing() {
        let tip = [0.25, 1.2, -0.4];
        let mut rig = Rig::new();
        rig.sample.poses[1] = Some(hand(tip));
        rig.b(1, true);
        rig.frame([None; 2]);
        // Well toward the head, and a little to the side.
        let m = Pose(rig.menu().pose);
        let to = std::array::from_fn(|i| tip[i] + m.axis(2)[i] * 0.2 + m.axis(0)[i] * 0.02);
        rig.sample.poses[1] = Some(hand(to));
        rig.frame([None; 2]);
        assert_eq!(rig.menu().hover, None, "toward the head is not a direction");
        rig.b(1, false);
        rig.frame([None; 2]);
        assert!(!rig.r.desktop.shell.radial.open());
        assert_eq!(
            rig.r.desktop.shell.screenshot.phase,
            screenshot::Phase::Idle
        );
        assert!(rig.r.commands.is_empty())
    }
}
