//! Something in the hand: a window, a group, the taskbar or the keyboard.
//! The laser slides the point it holds straight over the plane the thing
//! faced along, and that plane comes and goes with the hand and with the
//! stick. Taken round the user it swings round them at the distance it has,
//! and turns to face them: hardly at all at first, then wholly once it has
//! gone some way. Let go of, it faces them squarely wherever it is
//! (`Hold::squared`), and stands like that until it is taken again. Reaching out
//! or in takes it farther or nearer by a share of how far it is, and what is
//! shown trails the hand a little (`Trail`), so that a hand's tremor does not
//! shake it.
use crate::geom::{Matrix, Pose, cross, dot, wrap};

/// The stick pushes or pulls what is held at up to this many meters a second.
pub const PUSH: f32 = 1.;
/// The stick does nothing within this deflection.
const DEAD: f32 = 0.15;
/// How near to the hand and how far from it the held point goes.
const REACH: [f32; 2] = [0.2, 9.];
/// Past 30° from straight at the plane, the held point stops running away
/// along it and swings round at the distance it has there.
const GRAZING: f32 = 0.866;
/// It does so softly, over this much of the cosine.
const SOFT: f32 = 0.4;
/// A wide thing slides on until its far end is in front, and this much
/// farther, as an angle.
const PAST: f32 = 0.1;
/// Gone this far round the user, as an angle from their eyes, what faced them
/// where it was taken faces them again. Up to there it eases from sliding
/// along its plane into turning with them.
const SLIDE: f32 = 0.3;
/// What was askew takes this many times that angle, where it is more, so that
/// it comes round no faster than the hand would have it.
const UNWIND: f32 = 3.;
/// Straight overhead or underfoot nothing is level. A thing whose direction
/// from the eyes has less than the first of these across it keeps the way
/// round it has there, and one with more than the second is level.
const LEVEL: [f32; 2] = [0.05, 0.4];
/// Turned to the user, a thing has its held point aside of its middle by a
/// share of how far that is from them. From the first of these on that share
/// gives way, and it never passes both together: near 1 the thing would be
/// edge on.
const ARM: [f32; 2] = [0.7, 0.2];
/// The user's eyes move this far before what is held turns with them, so
/// that a look around does not.
const LEASH: f32 = 0.25;
/// And their gaze turns this far before it is another part of a group that
/// they have in front of them, so that a group does not sway with the head.
const GLANCE: f32 = 0.08;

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
/// Who a thing is turned to: where their eyes are in the room, the way they
/// look, and the way that is up for them.
#[derive(Clone, Copy, Debug)]
pub struct User {
    pub eyes: [f32; 3],
    pub gaze: [f32; 3],
    pub up: [f32; 3],
}
/// How a thing turns to the user when the point held is at this: what
/// `Hold::facing` says of the part of it that is to face them.
pub trait Turn: Fn(&Hold, [f32; 3], User) -> Matrix {}
impl<F: Fn(&Hold, [f32; 3], User) -> Matrix> Turn for F {}
/// It faces them with its middle.
pub fn middle(hold: &Hold, held: [f32; 3], user: User) -> Matrix {
    hold.facing(held, user.up, MIDDLE)
}
pub const MIDDLE: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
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
    /// How straight the laser met the plane where it was taken, as a cosine.
    straight: f32,
    /// How far what is to come in front of the user reaches from the held
    /// point: left and right, down and up.
    pub reach: [[f32; 2]; 2],
    /// Where the user's eyes are taken to be: `LEASH` from them at most.
    pub eyes: [f32; 3],
    /// The way they are taken to look: within `GLANCE` of theirs.
    pub gaze: [f32; 3],
    /// The way from the eyes to the held point when it was taken.
    way: [f32; 3],
    /// How far it was from facing the user then, as an angle.
    askew: f32,
    /// The farthest it has gone round them since. Coming back does not turn
    /// it askew again.
    gone: f32,
}
impl Hold {
    /// `user` takes hold of what stands at `pose` where `ray` meets it,
    /// `length` along.
    pub fn take(pose: Matrix, ray: Matrix, length: f32, user: User, turn: impl Turn) -> Self {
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
        let mut hold = Self {
            pose,
            start: pose,
            arm: Pose(Pose(pose).inverse()).apply(held),
            normal,
            depth: length * level,
            hand,
            straight: level,
            reach: [[0.; 2]; 2],
            eyes: user.eyes,
            gaze: user.gaze,
            way: between(user.eyes, held),
            askew: 0.,
            gone: 0.,
        };
        hold.askew = hold.off(user, turn);
        hold
    }
    /// Follow the hand to `ray`, pushed `push` meters away along it, and
    /// turn to `user` on the way round them.
    pub fn follow(&mut self, ray: Matrix, push: f32, user: User, turn: impl Turn) -> Matrix {
        let (hand, back) = (Pose(ray).origin(), Pose(ray).axis(2));
        let level = self.level(back);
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
        self.eyes = trailing(self.eyes, user.eyes, LEASH);
        let gaze = trailing(self.gaze, user.gaze, GLANCE);
        let long = dot(gaze, gaze).sqrt().max(1e-3);
        self.gaze = gaze.map(|v| v / long);
        let (a, b) = (self.way, between(self.eyes, held));
        let side = cross(a, b);
        let round = dot(side, side).sqrt().atan2(dot(a, b));
        self.gone = self.gone.max(round);
        self.pose = self.under(self.turned(held, turn(self, held, user)), held);
        self.pose
    }
    /// Let go of with the held point at `held`, it faces the user as they are
    /// now, squarely.
    pub fn squared(&mut self, held: [f32; 3], user: User, turn: impl Turn) -> Matrix {
        (self.eyes, self.gaze) = (user.eyes, user.gaze);
        self.pose = self.under(turn(self, held, user), held);
        self.pose
    }
    /// How straight a laser out of `back` is taken to meet the plane: as it
    /// does, and past where grazing begins no less than there. It passes from
    /// one to the other over `SOFT`, or over most of what there was between
    /// them where it was taken, so that taking hold never moves it.
    fn level(&self, back: [f32; 3]) -> f32 {
        let (straight, edge) = (dot(self.normal, back), self.edge(back));
        let soft = (0.7 * (self.straight - edge)).clamp(1e-6, SOFT);
        let near = (soft - (straight - edge).abs()).max(0.);
        straight.max(edge) + near * near / (4. * soft)
    }
    /// Where grazing begins for a laser out of `back`. Carried to the left,
    /// what is right of the held point comes in front.
    fn edge(&self, back: [f32; 3]) -> f32 {
        let start = Pose(self.start);
        let aside = [0, 1].map(|i| -dot(start.axis(i), back));
        let whole = aside[0].hypot(aside[1]).max(1e-6);
        let far = |i: usize| aside[i].abs() / whole * self.reach[i][usize::from(aside[i] < 0.)];
        let angle = (far(0) + far(1)).atan2(self.depth) + PAST;
        self.straight.min(GRAZING).min(angle.min(1.4).cos())
    }
    /// The point held, as the thing sees it.
    pub fn arm(&self) -> [f32; 3] {
        self.arm
    }
    /// The thing held is now the one that stands at `by`, seen from it. The
    /// point held stays where it is.
    pub fn pass(&mut self, by: Matrix, user: User, turn: impl Turn) {
        let held = Pose(self.pose).apply(self.arm);
        self.pose = Pose(self.pose).then(by);
        self.start = Pose(self.start).then(by);
        self.arm = Pose(Pose(self.pose).inverse()).apply(held);
        self.askew = self.off(user, turn)
    }
    /// `at` with the held point brought to `held`.
    pub fn under(&self, mut at: Matrix, held: [f32; 3]) -> Matrix {
        let now = Pose(at).apply(self.arm);
        for i in 0..3 {
            at[i][3] += held[i] - now[i]
        }
        at
    }
    /// The way it would have its `front`, a frame as it sees it, face the user
    /// squarely, held at `held`: from how it was taken, turned no more than
    /// that needs and then made level. That depends on the held point alone,
    /// which is where the laser has it, and not on where the front is, which
    /// turning moves.
    pub fn facing(&self, held: [f32; 3], up: [f32; 3], front: Matrix) -> Matrix {
        let out = between(held, self.eyes);
        let far = dot(out, out).sqrt();
        if far < 0.05 {
            return self.pose;
        }
        let out = out.map(|v| v / far);
        // Where the eyes are from the held point, as the thing sees them when
        // they are straight before its front.
        let back = Pose(front).inverse();
        let [x, y, _] = Pose(back).apply(self.arm);
        let aside = x.hypot(y) / far;
        let [from, over] = ARM;
        let share = if aside > from {
            (from + over * ((aside - from) / over).tanh()) / aside / far
        } else {
            1. / far
        };
        let (x, y) = (-x * share, -y * share);
        let z = (1. - x * x - y * y).sqrt();
        let taken = Pose(self.start).then(front);
        let start = Pose(taken);
        let seen = std::array::from_fn(|i| {
            start.axis(0)[i] * x + start.axis(1)[i] * y + start.axis(2)[i] * z
        });
        let axis = cross(seen, out);
        let sin = dot(axis, axis).sqrt();
        let axis = if sin > 1e-6 {
            axis.map(|v| v / sin)
        } else {
            start.axis(1)
        };
        let at = Pose(taken).about(held, axis, sin.atan2(dot(seen, out)));
        // Level is where its own x is, turned about the line to the eyes.
        let (x, high) = (Pose(at).axis(0), dot(out, up));
        let fixed = dot(out, x) * high;
        let (a, b) = (dot(x, up) - fixed, dot(cross(out, x), up));
        let across = (-fixed / a.hypot(b).max(1e-6)).clamp(-1., 1.).acos();
        let level = |turn: f32| Pose(at).about(held, out, turn);
        let upright = |turn: &f32| dot(Pose(level(*turn)).axis(1), up);
        let turn = [1., -1.]
            .map(|side| wrap(b.atan2(a) + side * across))
            .into_iter()
            .max_by(|a, b| upright(a).total_cmp(&upright(b)))
            .unwrap();
        let flat = (1. - high * high).max(0.).sqrt();
        let t = ((flat - LEVEL[0]) / (LEVEL[1] - LEVEL[0])).clamp(0., 1.);
        Pose(level(turn * t * t * (3. - 2. * t))).then(back)
    }
    /// How far it was from facing the user where it was taken.
    fn off(&self, user: User, turn: impl Turn) -> f32 {
        let held = Pose(self.start).apply(self.arm);
        Pose(turn(self, held, user)).turn_to(self.start).1
    }
    /// How it is turned when it is held at `held` and to face the user would
    /// be turned as `to`. It keeps all of what it is off by where it was
    /// taken, and ever less of it the farther it has gone from there.
    fn turned(&self, held: [f32; 3], to: Matrix) -> Matrix {
        let (axis, off) = Pose(to).turn_to(self.start);
        let t = (self.gone / SLIDE.max(UNWIND * self.askew)).min(1.);
        Pose(to).about(held, axis, off * (1. - t * t * (3. - 2. * t)))
    }
}
/// `at`, brought within `slack` of `to`.
fn trailing(at: [f32; 3], to: [f32; 3], slack: f32) -> [f32; 3] {
    let away = between(at, to);
    let share = (1. - slack / dot(away, away).sqrt().max(1e-6)).max(0.);
    std::array::from_fn(|i| at[i] + away[i] * share)
}
/// The way from `a` to `b`.
fn between(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| b[i] - a[i])
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::wrap;
    const LEVEL: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
    const USER: User = User {
        eyes: [0.; 3],
        gaze: [0., 0., -1.],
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
    fn a_small_move_hardly_turns_it() {
        let panel = Pose(LEVEL).translate_local(0., 0., -1.5);
        let ray = Pose(LEVEL).translate_local(0.2, -0.1, 0.);
        let mut hold = Hold::take(panel, ray, 1.5, USER, middle);
        let near = |a: Matrix, b: Matrix| {
            (a.as_flattened().iter().zip(b.as_flattened())).all(|(a, b)| (a - b).abs() < 1e-5)
        };
        // Taking hold moves nothing.
        assert!(near(hold.follow(ray, 0., USER, middle), panel));
        for turn in [0.05, 0.1, 0.15] {
            let at = hold.follow(turned(ray, turn), 0., USER, middle);
            let held = Pose(at).apply(hold.arm);
            assert!((held[0] - 0.2 + 1.5 * f32::tan(turn)).abs() < 1e-4 && held[2] == -1.5);
            assert!(Pose(panel).turn_to(at).1 < turn * turn * 3.5, "{at:?}")
        }
        // Across the laser the hand's own way is the panel's, one to one.
        let moved = Pose(ray).translate_local(0.1, 0.1, 0.);
        assert!(near(hold.follow(ray, 0., USER, middle), panel));
        let held = Pose(hold.follow(moved, 0., USER, middle)).apply(hold.arm);
        assert!((held[0] - 0.3).abs() < 1e-5 && held[1].abs() < 1e-5)
    }
    /// How far out a panel taken at `far` is once the hand has gone `by`
    /// along the laser, `steps` at a time.
    fn reached(far: f32, by: f32, steps: usize) -> f32 {
        let panel = Pose(LEVEL).translate_local(0., 0., -far);
        let mut hold = Hold::take(panel, LEVEL, far, USER, middle);
        for i in 1..=steps {
            let at = -by * i as f32 / steps as f32;
            hold.follow(Pose(LEVEL).translate_local(0., 0., at), 0., USER, middle);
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
        let mut hold = Hold::take(panel, LEVEL, 1.5, USER, middle);
        for i in 0..=200 {
            let z = 0.15 * (i as f32 / 100. * std::f32::consts::PI).sin();
            hold.follow(Pose(LEVEL).translate_local(0., 0., z), 0., USER, middle);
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
            let mut hold = Hold::take(panel, ray, 1f32.hypot(low), USER, middle);
            let mut last = panel;
            for i in 1..=314 {
                let yaw = i as f32 / 100.;
                let at = hold.follow(turned(ray, yaw), 0., USER, middle);
                let step: f32 = (0..3).map(|k| (at[k][3] - last[k][3]).powi(2)).sum();
                assert!(step.sqrt() < 0.05, "a jump at {i}");
                assert!(Pose(last).turn_to(at).1 < 0.06, "a twist at {i}");
                // The most is on the way to where it has come round.
                let most = if yaw > 1.2 * SLIDE { 1e-3 } else { 0.16 };
                assert!(askew(at) < most, "{} at {i}", askew(at));
                if yaw > 1.2 {
                    let [x, _, z] = Pose(at).origin();
                    assert!(wrap(-x.atan2(-z) - yaw).abs() < 0.03);
                    assert!((0.95..1.3).contains(&x.hypot(z)), "ran off at {i}")
                }
                last = at
            }
        }
        // Overhead too, as for someone in bed.
        let mut hold = Hold::take(panel, LEVEL, 1., USER, middle);
        let up = hold.follow(Pose::aimed([0.; 3], 0.3, 1.2), 0., USER, middle);
        assert!(up[1][3] > 0.9 && askew(up) < 0.06, "{}", askew(up))
    }
    /// A panel in front of the user turned about its middle, by so much.
    fn skewed(by: f32) -> Matrix {
        let at = Pose(LEVEL).translate_local(0., 0., -1.5);
        Pose(at).about(Pose(at).origin(), [0., 1., 0.], by)
    }
    fn let_go(hold: &mut Hold, user: User) -> Matrix {
        let held = Pose(hold.pose).apply(hold.arm);
        hold.squared(held, user, middle)
    }
    #[test]
    fn let_go_of_it_faces_the_user_from_wherever_it_is() {
        for skew in [0., 0.2, 0.5] {
            for by in [0f32, 0.02, 0.1, 0.3, 1.2] {
                for (yaw, rise) in [(by, 0.), (0., by), (-by, -by / 2.4)] {
                    let panel = skewed(skew);
                    let (ray, far) = aim(Pose(panel).apply([0.3, -0.2, 0.]));
                    let mut hold = Hold::take(panel, ray, far, USER, middle);
                    // Taking hold moves nothing, however it stands.
                    let still = hold.follow(ray, 0., USER, middle);
                    assert!(apart(still, panel) < 1e-5);
                    let ray = Pose(ray).about(Pose(ray).origin(), Pose(ray).axis(0), rise);
                    hold.follow(turned(ray, yaw), 0., USER, middle);
                    let held = Pose(hold.pose).apply(hold.arm);
                    let at = let_go(&mut hold, USER);
                    assert!(faces(at, USER) < 1e-3, "{skew} {yaw} {rise}");
                    // The point held stays under the laser.
                    let moved = between(held, Pose(at).apply(hold.arm));
                    assert!(dot(moved, moved) < 1e-8)
                }
            }
        }
        // Pulled close from a hand that is not at the eyes, too.
        let (ray, far) = aim([0., 0., -1.5]);
        let mut hold = Hold::take(skewed(0.), ray, far, USER, middle);
        hold.follow(ray, -0.7, USER, middle);
        assert!(faces(let_go(&mut hold, USER), USER) < 1e-3)
    }
    /// How far the front of a pose is from pointing at the user's eyes.
    fn faces(at: Matrix, user: User) -> f32 {
        let way = between(Pose(at).origin(), user.eyes);
        let side = cross(way, Pose(at).axis(2));
        dot(side, side).sqrt().atan2(dot(way, Pose(at).axis(2)))
    }
    fn apart(a: Matrix, b: Matrix) -> f32 {
        let each = a.as_flattened().iter().zip(b.as_flattened());
        each.map(|(a, b)| (a - b).abs()).fold(0., f32::max)
    }
    #[test]
    fn what_stood_askew_comes_round_in_the_hand_and_stays() {
        // Gone far enough it is square, and coming back does not undo that.
        let mut hold = Hold::take(skewed(0.1), LEVEL, 1.5, USER, middle);
        let at = hold.follow(turned(LEVEL, 0.31), 0., USER, middle);
        assert!(faces(at, USER) < 1e-3);
        assert!(faces(hold.follow(LEVEL, 0., USER, middle), USER) < 1e-3);
        // A trembling hand turns nothing.
        let mut hold = Hold::take(skewed(0.5), LEVEL, 1.5, USER, middle);
        for i in 0..500 {
            let ray = turned(LEVEL, 5e-4 * (i as f32 * 0.7).sin());
            let at = hold.follow(ray, 0., USER, middle);
            assert!(Pose(at).turn_to(skewed(0.5)).1 < 1e-3)
        }
    }
    #[test]
    fn it_faces_the_eyes_as_they_are_when_it_is_let_go() {
        let mut hold = Hold::take(skewed(0.), LEVEL, 1.5, USER, middle);
        let ray = turned(LEVEL, 0.1);
        let still = hold.follow(ray, 0., USER, middle);
        let user = User {
            eyes: [0.2, 0., 0.],
            ..USER
        };
        assert_eq!(hold.follow(ray, 0., user, middle), still);
        assert!(faces(let_go(&mut hold, user), user) < 1e-3)
    }
    #[test]
    fn the_stick_pushes_along_the_laser_within_reach() {
        let panel = Pose(LEVEL).translate_local(0., 0., -1.);
        let ray = turned(LEVEL, -0.4);
        let mut hold = Hold::take(panel, ray, 1. / 0.4f32.cos(), USER, middle);
        let before = hold.follow(ray, 0., USER, middle);
        let after = hold.follow(ray, 0.3, USER, middle);
        let way: [f32; 3] = std::array::from_fn(|i| after[i][3] - before[i][3]);
        let along = -dot(way, Pose(ray).axis(2));
        assert!((along - 0.3).abs() < 1e-5 && (dot(way, way).sqrt() - 0.3).abs() < 1e-5);
        hold.follow(ray, -50., USER, middle);
        assert!((hold.depth / dot(hold.normal, Pose(ray).axis(2)) - REACH[0]).abs() < 1e-5);
        hold.follow(ray, 50., USER, middle);
        assert!((hold.depth / dot(hold.normal, Pose(ray).axis(2)) - REACH[1]).abs() < 1e-4);
        // The stick at rest, or barely off it, does nothing.
        assert_eq!(push(0.1, 0.016), 0.);
        assert!(push(-1., 0.016) > 0., "up is away");
    }

    /// The taskbar where it stands at home, and a window under eye level.
    fn things() -> [Matrix; 2] {
        let bar = Pose(LEVEL).translate_local(0., -0.51, -0.6);
        let bar = Pose(bar).about(Pose(bar).origin(), [1., 0., 0.], -34f32.to_radians());
        [bar, Pose(LEVEL).translate_local(0., -0.25, -1.48)]
    }
    /// A hand at rest that points at `at`, and how far away that is.
    fn aim(at: [f32; 3]) -> (Matrix, f32) {
        let hand = [0.2, -0.35, -0.1];
        let v = between(hand, at);
        let far = dot(v, v).sqrt();
        (
            Pose::aimed(hand, v[0].atan2(-v[2]), (v[1] / far).asin()),
            far,
        )
    }
    #[test]
    fn it_turns_evenly_wherever_it_is_held_and_carried() {
        const STEP: f32 = 0.01;
        let [bar, window] = things();
        for (thing, side) in [(bar, 0.35), (window, 0.5), (skewed(0.3), 0.3)] {
            for arm in [-side, 0., side] {
                // Left, right, up and down.
                for (across, by) in [(1f32, 1.2f32), (1., -1.2), (0., 1.), (0., -0.5)] {
                    let (ray, far) = aim(Pose(thing).apply([arm, 0., 0.]));
                    let mut hold = Hold::take(thing, ray, far, USER, middle);
                    let axis = if across > 0. {
                        [0., 1., 0.]
                    } else {
                        Pose(ray).axis(0)
                    };
                    let (mut last, mut rate) = (thing, 0f32);
                    let steps = (by.abs() / STEP) as i32;
                    for i in 1..=steps {
                        let turn = by.signum() * i as f32 * STEP;
                        let ray = Pose(ray).about(Pose(ray).origin(), axis, turn);
                        let at = hold.follow(ray, 0., USER, middle);
                        let now = Pose(last).turn_to(at).1 / STEP;
                        let what = format!("{arm} {across} {by} at {i}: {rate} to {now}");
                        assert!(now < 2.8, "it whips round, {what}");
                        assert!((now - rate).abs() < 0.25, "it steps, {what}");
                        (last, rate) = (at, now)
                    }
                }
            }
        }
    }
    #[test]
    fn a_look_around_does_not_turn_it_but_a_walk_does() {
        let [bar, _] = things();
        let (ray, far) = aim(Pose(bar).origin());
        let mut hold = Hold::take(bar, ray, far, USER, middle);
        let ray = turned(ray, 0.5);
        let still = hold.follow(ray, 0., USER, middle);
        let user = |x| User {
            eyes: [x, 0., 0.],
            ..USER
        };
        assert_eq!(hold.follow(ray, 0., user(0.1), middle), still);
        let mut last = still;
        for i in 0..100 {
            let at = hold.follow(ray, 0., user(0.1 + i as f32 / 100.), middle);
            assert!(Pose(last).turn_to(at).1 < 0.03);
            last = at
        }
        assert!(Pose(still).turn_to(last).1 > 0.5)
    }
    #[test]
    fn passing_overhead_does_not_spin_it() {
        // From in front over the head and down behind, a little to a side.
        let panel = Pose(LEVEL).translate_local(0., 0., -1.);
        let mut hold = Hold::take(panel, LEVEL, 1., USER, middle);
        let mut last = panel;
        for i in 1..=250 {
            let ray = Pose::aimed([0.; 3], 0., i as f32 / 100.);
            let ray = Pose(ray).about([0.; 3], [0., 0., 1.], 0.1);
            let at = hold.follow(ray, 0., USER, middle);
            let by = Pose(last).turn_to(at).1;
            assert!(by < 0.12, "{by} at {i}");
            last = at
        }
        let up = Pose(last).axis(1)[1];
        assert!(up > 0.5, "upright behind: {up}")
    }
}
