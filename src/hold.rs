//! Something in the hand: a window, a group, the taskbar or the keyboard.
//! The laser slides the point it holds straight over the plane the thing
//! faced along, and that plane comes and goes with the hand and with the
//! stick. A small move is only that. Taken farther round the user it swings
//! round them at the distance it has, and turns to face them. Reaching out
//! or in takes it farther or nearer by a share of how far it is, and what is
//! shown trails the hand a little (`Trail`), so that a hand's tremor does not
//! shake it.
use crate::geom::{Matrix, Pose, dot};

/// The stick pushes or pulls what is held at up to this many meters a second.
pub const PUSH: f32 = 1.;
/// The stick does nothing within this deflection.
const DEAD: f32 = 0.15;
/// How near to the hand and how far from it the held point goes.
const REACH: [f32; 2] = [0.2, 9.];
/// Past 30° from straight at the plane, the held point stops running away
/// along it and swings round at the distance it has there.
const GRAZING: f32 = 0.866;
/// Carried this far round the user, as an angle from their eyes, a thing
/// begins to turn, and here it faces them.
const TURN: [f32; 2] = [0.17, 0.6];
/// However small the moves that got it there, it ends no farther than this
/// from facing them. That comes in over the first bit of a move, so that
/// taking hold turns nothing.
const ASKEW: f32 = 0.35;
const FIRST: f32 = 0.08;

/// Reaching a meter along the laser moves what is held by this many times its
/// distance, where that is more than the meter.
const EXTEND: f32 = 3.;
/// What is shown follows the hand in two steps, each this many seconds behind
/// the one before.
const EASE: f32 = 0.045;

/// Where something in the hand is shown, on its way to where the hand has it.
#[derive(Clone, Copy, Debug)]
pub struct Trail {
    between: Matrix,
    pub at: Matrix,
}
impl Trail {
    pub fn from(at: Matrix) -> Self {
        Self { between: at, at }
    }
    pub fn step(&mut self, to: Matrix, dt: f32) -> Matrix {
        let share = 1. - (-dt / EASE).exp();
        self.between = Pose(self.between).blend(to, share);
        self.at = Pose(self.at).blend(self.between, share);
        self.at
    }
    /// It is now what stands at `by`, seen from what it was.
    pub fn pass(&mut self, by: Matrix) {
        *self = Self {
            between: Pose(self.between).then(by),
            at: Pose(self.at).then(by),
        }
    }
}
/// How far the stick pushes what is held in `dt` seconds.
pub fn push(stick: f32, dt: f32) -> f32 {
    if stick.abs() > DEAD {
        -stick * PUSH * dt
    } else {
        0.
    }
}
/// Who a thing is turned to: where their eyes are in the room, and the way
/// that is up for them.
#[derive(Clone, Copy, Debug)]
pub struct User {
    pub eyes: [f32; 3],
    pub up: [f32; 3],
}
#[derive(Clone, Copy, Debug)]
pub struct Hold {
    /// Where the thing stands in the room.
    pub pose: Matrix,
    /// Where it stood when it was taken.
    start: Matrix,
    /// The point held, as the thing sees it.
    arm: [f32; 3],
    /// The way out of the plane the point slides over, toward the hand.
    normal: [f32; 3],
    /// How far the plane is from the hand.
    depth: f32,
    /// Where the hand was last.
    hand: [f32; 3],
    /// Where grazing begins, as a cosine. No later than the angle it was
    /// taken at, so that taking hold never moves it.
    grazing: f32,
    /// It leans on purpose, as the taskbar does, and keeps that.
    leans: bool,
}
impl Hold {
    /// Take hold of what stands at `pose` where `ray` meets it, `length`
    /// along.
    pub fn take(pose: Matrix, ray: Matrix, length: f32) -> Self {
        let (hand, back) = (Pose(ray).origin(), Pose(ray).axis(2));
        let facing = Pose(pose).axis(2);
        // Something edge on has no plane worth sliding over: it moves
        // across the laser instead.
        let normal = if dot(facing, back) > 0.2 {
            facing
        } else {
            back
        };
        let level = dot(normal, back);
        let held = std::array::from_fn(|i| hand[i] - back[i] * length);
        Self {
            pose,
            start: pose,
            arm: Pose(Pose(pose).inverse()).apply(held),
            normal,
            depth: length * level,
            hand,
            grazing: level.min(GRAZING),
            leans: false,
        }
    }
    pub fn leaning(self) -> Self {
        Self {
            leans: true,
            ..self
        }
    }
    /// Follow the hand to `ray`, pushed `push` meters away along it, and
    /// turn to `user` on the way round them.
    pub fn follow(&mut self, ray: Matrix, push: f32, user: User) -> Matrix {
        let (hand, back) = (Pose(ray).origin(), Pose(ray).axis(2));
        let level = dot(self.normal, back).max(self.grazing);
        let mut length = self.depth / level;
        // Only a move along the laser reaches: one across it carries.
        let moved: [f32; 3] = std::array::from_fn(|i| hand[i] - self.hand[i]);
        self.hand = hand;
        let (along, whole) = (-dot(moved, back), dot(moved, moved));
        let reach = along * along * along / whole.max(1e-12);
        let push = push + reach * (EXTEND * length - 1.).max(0.);
        if push != 0. {
            length = (length + push).clamp(REACH[0], REACH[1]);
            self.depth = length * level
        }
        let held: [f32; 3] = std::array::from_fn(|i| hand[i] - back[i] * length);
        // Turning it about the held point moves its middle, which is what
        // faces the user, and by ever less.
        let mut at = self.under(self.start, held);
        for _ in 0..4 {
            at = self.under(self.turned(at, user), held)
        }
        self.pose = at;
        at
    }
    /// The thing held is now the one that stands at `by`, seen from it. The
    /// point held stays where it is.
    pub fn pass(&mut self, by: Matrix) {
        let held = Pose(self.pose).apply(self.arm);
        self.pose = Pose(self.pose).then(by);
        self.start = Pose(self.start).then(by);
        self.arm = Pose(Pose(self.pose).inverse()).apply(held)
    }
    /// `at` with the held point brought to `held`.
    fn under(&self, mut at: Matrix, held: [f32; 3]) -> Matrix {
        let now = Pose(at).apply(self.arm);
        for i in 0..3 {
            at[i][3] += held[i] - now[i]
        }
        at
    }
    /// How it is turned when it comes to stand where `at` is.
    fn turned(&self, at: Matrix, user: User) -> Matrix {
        let mut start = self.start;
        let way = |m: Matrix| -> [f32; 3] {
            let v: [f32; 3] = std::array::from_fn(|i| m[i][3] - user.eyes[i]);
            let length = dot(v, v).sqrt().max(1e-3);
            v.map(|v| v / length)
        };
        let round = dot(way(start), way(at)).clamp(-1., 1.).acos();
        let mut to = Pose(at).facing(user.eyes, user.up);
        if self.leans {
            let seen = Pose(start).within(Pose(start).facing(user.eyes, user.up));
            let lean = (-seen[1][2]).atan2(seen[2][2]).clamp(-1.2, 1.2);
            to = Pose(to).about(Pose(to).origin(), Pose(to).axis(0), lean)
        }
        for i in 0..3 {
            start[i][3] = at[i][3]
        }
        let off = Pose(start).turn_to(to).1;
        let t = ((round - TURN[0]) / (TURN[1] - TURN[0])).clamp(0., 1.);
        let least = (1. - ASKEW / off.max(ASKEW)) * (round / FIRST).min(1.);
        Pose(start).blend(to, (t * t * (3. - 2. * t)).max(least))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::wrap;
    const LEVEL: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
    const USER: User = User {
        eyes: [0.; 3],
        up: [0., 1., 0.],
    };
    fn turned(ray: Matrix, yaw: f32) -> Matrix {
        // Positive turns left, about the vertical.
        Pose(ray).about(Pose(ray).origin(), [0., 1., 0.], yaw)
    }
    /// How far a pose is from facing the user, as an angle.
    fn askew(at: Matrix) -> f32 {
        Pose(at).turn_to(Pose(at).facing(USER.eyes, USER.up)).1
    }
    #[test]
    fn a_small_move_is_straight() {
        let panel = Pose(LEVEL).translate_local(0., 0., -1.5);
        let ray = Pose(LEVEL).translate_local(0.2, -0.1, 0.);
        let mut hold = Hold::take(panel, ray, 1.5);
        let near = |a: Matrix, b: Matrix| {
            (a.as_flattened().iter().zip(b.as_flattened())).all(|(a, b)| (a - b).abs() < 1e-5)
        };
        // Taking hold moves nothing.
        assert!(near(hold.follow(ray, 0., USER), panel));
        for turn in [0.05, 0.1, 0.15] {
            let at = hold.follow(turned(ray, turn), 0., USER);
            let to = Pose(panel).translate_local(-1.5 * f32::tan(turn), 0., 0.);
            assert!(near(at, to), "{at:?}")
        }
        // Across the laser the hand's own way is the panel's, one to one.
        let moved = Pose(ray).translate_local(0.1, 0.1, 0.);
        let to = Pose(panel).translate_local(0.1, 0.1, 0.);
        assert!(near(hold.follow(ray, 0., USER), panel));
        assert!(near(hold.follow(moved, 0., USER), to))
    }
    /// How far out a panel taken at `far` is once the hand has gone `by`
    /// along the laser, `steps` at a time.
    fn reached(far: f32, by: f32, steps: usize) -> f32 {
        let panel = Pose(LEVEL).translate_local(0., 0., -far);
        let mut hold = Hold::take(panel, LEVEL, far);
        for i in 1..=steps {
            let at = -by * i as f32 / steps as f32;
            hold.follow(Pose(LEVEL).translate_local(0., 0., at), 0., USER);
        }
        -hold.pose[2][3]
    }
    #[test]
    fn a_small_reach_goes_far() {
        // A hand's breadth out, and in: by a share of the distance.
        let (out, back) = (reached(1.5, 0.15, 10), reached(1.5, -0.15, 10));
        assert!((2.2..2.5).contains(&out), "{out}");
        assert!((0.9..1.1).contains(&back), "{back}");
        // Close by it is finer, but never less than the hand itself.
        assert!((0.1..0.15).contains(&(reached(0.6, 0.06, 10) - 0.6)));
        assert!((reached(0.25, 0.05, 10) - 0.3).abs() < 1e-3);
        // As far at any frame rate, and there and back is nowhere.
        assert!((reached(1.5, 0.15, 200) - out).abs() < 0.1);
        let panel = Pose(LEVEL).translate_local(0., 0., -1.5);
        let mut hold = Hold::take(panel, LEVEL, 1.5);
        for i in 0..=200 {
            let z = 0.15 * (i as f32 / 100. * std::f32::consts::PI).sin();
            hold.follow(Pose(LEVEL).translate_local(0., 0., z), 0., USER);
        }
        assert!((hold.pose[2][3] + 1.5).abs() < 0.05, "{:?}", hold.pose);
    }
    #[test]
    fn what_is_shown_trails_the_hand_and_does_not_shake() {
        let at = |x: f32| Pose(LEVEL).translate_local(x, 0., -1.);
        // It gets there soon, without going past, at any frame rate.
        for rate in [60, 90, 120] {
            let mut trail = Trail::from(at(0.));
            let mut seen = vec![];
            for _ in 0..rate / 2 {
                seen.push(trail.step(at(1.), 1. / rate as f32)[0][3])
            }
            assert!(seen.windows(2).all(|w| w[1] >= w[0] && w[1] <= 1.0001));
            assert!(seen[rate / 60] < 0.3, "it starts softly");
            assert!(seen[rate / 4] > 0.95 && seen[rate / 2 - 1] > 0.999);
        }
        // A hand that shakes ten times a second hardly shows.
        let mut trail = Trail::from(at(0.));
        let most = (0..180).fold(0f32, |most, i| {
            let t = i as f32 / 90.;
            let x = trail.step(at((t * 10. * std::f32::consts::TAU).sin()), 1. / 90.);
            most.max(if t > 0.5 { x[0][3].abs() } else { 0. })
        });
        assert!(most < 0.2, "{most}")
    }
    #[test]
    fn carried_round_the_user_it_faces_them_all_the_way() {
        let panel = Pose(LEVEL).translate_local(0., 0., -1.);
        // Held by its middle, or by its bar below.
        for low in [0f32, 0.4] {
            let ray = Pose::aimed([0.; 3], 0., -low.atan());
            let mut hold = Hold::take(panel, ray, 1f32.hypot(low));
            let mut last = panel;
            for i in 1..=314 {
                let yaw = i as f32 / 100.;
                let at = hold.follow(turned(ray, yaw), 0., USER);
                let step: f32 = (0..3).map(|k| (at[k][3] - last[k][3]).powi(2)).sum();
                assert!(step.sqrt() < 0.05, "a jump at {i}");
                assert!(Pose(last).turn_to(at).1 < 0.06, "a twist at {i}");
                if yaw > TURN[1] {
                    let [x, _, z] = Pose(at).origin();
                    assert!(askew(at) < 0.01, "{} at {i}", askew(at));
                    assert!(wrap(-x.atan2(-z) - yaw).abs() < 0.01);
                    assert!((0.95..1.3).contains(&x.hypot(z)), "ran off at {i}")
                }
                last = at
            }
        }
        // Overhead too, as for someone in bed.
        let mut hold = Hold::take(panel, LEVEL, 1.);
        let up = hold.follow(Pose::aimed([0.; 3], 0.3, 1.2), 0., USER);
        assert!(up[1][3] > 0.9 && askew(up) < 0.01)
    }
    #[test]
    fn many_small_moves_do_not_leave_it_edge_on() {
        let mut at = Pose(LEVEL).translate_local(0., 0., -1.);
        for i in 0..20 {
            let ray = turned(LEVEL, i as f32 * 0.1);
            let out = Pose(at).origin();
            let mut hold = Hold::take(at, ray, dot(out, out).sqrt());
            at = hold.follow(turned(ray, 0.1), 0., USER);
            assert!(askew(at) < ASKEW + 0.01, "{}", askew(at))
        }
        // One that faces away is not turned until it is moved.
        let away = Pose(LEVEL).about([0.; 3], [0., 1., 0.], 1.2);
        let away = std::array::from_fn(|i| [away[i][0], away[i][1], away[i][2], at[i][3]]);
        let ray = Pose::aimed([0.; 3], at[0][3].atan2(-at[2][3]), 0.);
        let out = at[0][3].hypot(at[2][3]);
        let still = Hold::take(away, ray, out).follow(ray, 0., USER);
        assert!(Pose(still).turn_to(away).1 < 1e-2)
    }
    #[test]
    fn what_leans_keeps_its_lean() {
        // As the taskbar: low, and tipped back.
        let bar = Pose(LEVEL).translate_local(0., -0.5, -0.6);
        let bar = Pose(bar).about(Pose(bar).origin(), [1., 0., 0.], -0.6);
        let ray = Pose::aimed([0.; 3], 0., -(0.5f32 / 0.6).atan());
        let mut hold = Hold::take(bar, ray, 0.5f32.hypot(0.6)).leaning();
        let at = hold.follow(turned(ray, 1.2), 0., USER);
        // The same bar, seen from the same side, round the user.
        let normal = Pose(at).axis(2);
        assert!((normal[1] - 0.6f32.sin()).abs() < 0.05, "{normal:?}");
        let yaw = normal[0].atan2(normal[2]);
        assert!((yaw - 1.2).abs() < 0.05, "{yaw}")
    }
    #[test]
    fn the_stick_pushes_along_the_laser_within_reach() {
        let panel = Pose(LEVEL).translate_local(0., 0., -1.);
        let ray = turned(LEVEL, -0.4);
        let mut hold = Hold::take(panel, ray, 1. / 0.4f32.cos());
        let before = hold.follow(ray, 0., USER);
        let after = hold.follow(ray, 0.3, USER);
        let way: [f32; 3] = std::array::from_fn(|i| after[i][3] - before[i][3]);
        let along = -dot(way, Pose(ray).axis(2));
        assert!((along - 0.3).abs() < 1e-5 && (dot(way, way).sqrt() - 0.3).abs() < 1e-5);
        hold.follow(ray, -50., USER);
        assert!((hold.depth / dot(hold.normal, Pose(ray).axis(2)) - REACH[0]).abs() < 1e-5);
        hold.follow(ray, 50., USER);
        assert!((hold.depth / dot(hold.normal, Pose(ray).axis(2)) - REACH[1]).abs() < 1e-4);
        // The stick at rest, or barely off it, does nothing.
        assert_eq!(push(0.1, 0.016), 0.);
        assert!(push(-1., 0.016) > 0., "up is away");
    }
}
