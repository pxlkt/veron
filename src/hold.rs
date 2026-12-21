//! Something in the hand: a window, a group, the taskbar or the keyboard.
//! It moves in a straight line and never turns. The laser slides the point
//! it holds over the plane the thing faces along, and that plane comes and
//! goes with the hand and with the stick.
use crate::geom::{Matrix, Pose, dot};

/// The stick pushes or pulls what is held at up to this many meters a second.
pub const PUSH: f32 = 1.;
/// The stick does nothing within this deflection.
const DEAD: f32 = 0.15;
/// How near to the hand and how far from it the held point goes.
const REACH: [f32; 2] = [0.2, 9.];
/// Past 60° from straight at the plane, the held point stops running away
/// along it and swings round at the distance it has there.
const GRAZING: f32 = 0.5;

/// How far the stick pushes what is held in `dt` seconds.
pub fn push(stick: f32, dt: f32) -> f32 {
    if stick.abs() > DEAD {
        -stick * PUSH * dt
    } else {
        0.
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Hold {
    /// Where the thing stands in the room.
    pub pose: Matrix,
    /// The point held, from the thing's origin, in the room's axes.
    arm: [f32; 3],
    /// The way out of the plane the point slides over, toward the hand.
    normal: [f32; 3],
    /// How far the plane is from the hand.
    depth: f32,
    /// Where grazing begins, as a cosine. No later than the angle it was
    /// taken at, so that taking hold never moves it.
    grazing: f32,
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
        Self {
            pose,
            arm: std::array::from_fn(|i| hand[i] - back[i] * length - pose[i][3]),
            normal,
            depth: length * level,
            grazing: level.min(GRAZING),
        }
    }
    /// Follow the hand to `ray`, pushed `push` meters away along it.
    pub fn follow(&mut self, ray: Matrix, push: f32) -> Matrix {
        let (hand, back) = (Pose(ray).origin(), Pose(ray).axis(2));
        let level = dot(self.normal, back).max(self.grazing);
        let mut length = self.depth / level;
        if push != 0. {
            length = (length + push).clamp(REACH[0], REACH[1]);
            self.depth = length * level
        }
        for i in 0..3 {
            self.pose[i][3] = hand[i] - back[i] * length - self.arm[i]
        }
        self.pose
    }
    /// The thing held is now the one that stands at `by`, seen from it.
    pub fn pass(&mut self, by: Matrix) {
        let to = Pose(self.pose).then(by);
        for (i, arm) in self.arm.iter_mut().enumerate() {
            *arm += self.pose[i][3] - to[i][3]
        }
        self.pose = to
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const LEVEL: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
    fn turned(ray: Matrix, yaw: f32) -> Matrix {
        // Positive turns left, about the vertical.
        Pose(ray).about(Pose(ray).origin(), [0., 1., 0.], yaw)
    }
    #[test]
    fn it_slides_straight_and_never_turns() {
        let panel = Pose(LEVEL).translate_local(0., 0., -1.5);
        let ray = Pose(LEVEL).translate_local(0.2, -0.1, 0.);
        let mut hold = Hold::take(panel, ray, 1.5);
        // Taking hold moves nothing.
        assert_eq!(hold.follow(ray, 0.), panel);
        // Swinging the laser left slides it left in its own plane.
        for turn in [0.2, 0.5, 0.9] {
            let at = hold.follow(turned(ray, turn), 0.);
            assert!((at[0][3] + 1.5 * f32::tan(turn)).abs() < 1e-4, "{at:?}");
            assert!((at[2][3] + 1.5).abs() < 1e-5 && at[1][3].abs() < 1e-5);
            for i in 0..3 {
                assert_eq!(at[i][..3], panel[i][..3], "turned")
            }
        }
        // The hand's own way is the panel's, one to one, all three ways.
        let moved = Pose(ray).translate_local(0.1, 0.2, 0.3);
        let at = hold.follow(moved, 0.);
        assert!((at[0][3] - 0.1).abs() < 1e-5);
        assert!((at[1][3] - 0.2).abs() < 1e-5);
        assert!((at[2][3] + 1.2).abs() < 1e-5);
    }
    #[test]
    fn it_can_be_swung_all_the_way_round_without_a_jump() {
        let panel = Pose(LEVEL).translate_local(0., 0., -1.);
        let mut hold = Hold::take(panel, LEVEL, 1.);
        let mut last = panel;
        for i in 1..=314 {
            let at = hold.follow(turned(LEVEL, i as f32 / 100.), 0.);
            let step: f32 = (0..3).map(|k| (at[k][3] - last[k][3]).powi(2)).sum();
            assert!(step.sqrt() < 0.05, "a jump at {i}");
            last = at
        }
        // Behind the hand, no farther than grazing let it run.
        assert!(last[2][3] > 1.9 && last[2][3] < 2.1);
    }
    #[test]
    fn the_stick_pushes_along_the_laser_within_reach() {
        let panel = Pose(LEVEL).translate_local(0.5, 0., -1.);
        let ray = turned(LEVEL, -0.4);
        let mut hold = Hold::take(panel, ray, 1.1);
        let before = hold.follow(ray, 0.);
        let after = hold.follow(ray, 0.3);
        let way: [f32; 3] = std::array::from_fn(|i| after[i][3] - before[i][3]);
        let along = -dot(way, Pose(ray).axis(2));
        assert!((along - 0.3).abs() < 1e-5 && (dot(way, way).sqrt() - 0.3).abs() < 1e-5);
        hold.follow(ray, -50.);
        assert!((hold.depth / dot(hold.normal, Pose(ray).axis(2)) - REACH[0]).abs() < 1e-5);
        hold.follow(ray, 50.);
        assert!((hold.depth / dot(hold.normal, Pose(ray).axis(2)) - REACH[1]).abs() < 1e-4);
        // The stick at rest, or barely off it, does nothing.
        assert_eq!(push(0.1, 0.016), 0.);
        assert!(push(-1., 0.016) > 0., "up is away");
    }
}
