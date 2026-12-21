//! Knocking the two controllers together, told from where they are. A knock
//! is what an impact looks like: they close in and stop dead at each other.
//! It goes by the gap between their shapes, as what is tracked is a point at
//! the front of each, and those are anywhere from nothing to 25 cm apart when
//! the controllers touch, depending on how they are held.
use crate::geom::{Matrix, Pose};
use std::collections::VecDeque;

/// The left controller as spheres, each its middle and radius in meters from
/// its tip pose, fitted to SteamVR's model of the Quest 3's. The right one
/// is its mirror image.
#[rustfmt::skip]
const SHAPE: [[f32; 4]; 12] = [
    [-0.025, -0.048, 0.098, 0.014],
    [-0.022, -0.003, 0.026, 0.010],
    [-0.025, -0.009, 0.056, 0.016],
    [-0.004, -0.009, 0.041, 0.015],
    [-0.034, 0.000, 0.038, 0.009],
    [-0.010, -0.006, 0.056, 0.014],
    [-0.025, -0.039, 0.092, 0.017],
    [-0.025, -0.015, 0.071, 0.014],
    [0.011, -0.003, 0.032, 0.012],
    [-0.034, 0.003, 0.023, 0.007],
    [-0.022, -0.009, 0.041, 0.015],
    [-0.013, 0.003, 0.008, 0.008],
];
/// This close counts as touching: held as they are for a knock they meet at
/// about 1.5 cm, with fingers around them and tracking a little off.
const REACH: f32 = 0.027;
/// An impact takes at least this much speed, in m/s, from the hands within
/// this many seconds. Hands that bring the controllers to rest against each
/// other take longer over it.
const STOP: f32 = 0.17;
const SUDDEN: f32 = 0.05;
/// They come at least this far for it, in meters.
const SWING: f32 = 0.008;
/// Right after a knock this share of both makes a second one: the hands have
/// little room for it.
const AGAIN: f32 = 0.5;
/// Speed is measured over this long, and the approach looked for within the
/// last `WINDOW` seconds, over frames in which tracking was lost too.
const STEP: f32 = 0.02;
const WINDOW: f32 = 0.2;
/// The next knock takes them parting this far first, and this long after
/// the last, which leaves out the bounce.
const PART: f32 = 0.003;
const BOUNCE: f32 = 0.08;
/// A second knock within this many seconds makes a double knock. A single
/// knock is only told once this has passed without a second.
pub const DOUBLE: f32 = 0.45;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tap {
    Single,
    Double,
}
/// The room between the left and right controller, in meters. Tracked into
/// each other, it is below zero.
fn gap(hands: [Matrix; 2]) -> f32 {
    let [left, right] = [1., -1.].map(|side| {
        let hand = Pose(hands[usize::from(side < 0.)]);
        SHAPE.map(|[x, y, z, r]| (hand.apply([side * x, y, z]), r))
    });
    (left.iter())
        .flat_map(|(a, ra)| {
            right.iter().map(move |(b, rb)| {
                let away = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>();
                away.sqrt() - ra - rb
            })
        })
        .fold(f32::INFINITY, f32::min)
}
/// The gap at a time, and how fast it closed over the `STEP` before.
#[derive(Clone, Copy)]
struct Frame {
    at: f32,
    gap: f32,
    speed: Option<f32>,
}
#[derive(Default)]
pub struct Taps {
    /// Recent frames, oldest first, reaching back `WINDOW`.
    track: VecDeque<Frame>,
    /// The last knock's time and the least gap since, until they part.
    knocked: Option<(f32, f32)>,
    /// When a knock happened that may still get its second.
    pending: Option<f32>,
}
impl Taps {
    /// Feed one frame: the time in seconds and both controllers' tip poses
    /// as tracked, when both are.
    pub fn feed(&mut self, now: f32, hands: Option<[Matrix; 2]>) -> Option<Tap> {
        let late = self.pending.is_some_and(|t| now - t > DOUBLE);
        let share = if self.pending.is_some() && !late {
            AGAIN
        } else {
            1.
        };
        let knock = hands.is_some_and(|hands| self.knock(now, gap(hands), share));
        if knock && !late && self.pending.take().is_some() {
            return Some(Tap::Double);
        }
        if knock || late {
            self.pending = knock.then_some(now)
        }
        late.then_some(Tap::Single)
    }
    /// Whether they hit just now, with `share` of what a first knock takes.
    fn knock(&mut self, now: f32, gap: f32, share: f32) -> bool {
        while self.track.front().is_some_and(|f| f.at < now - WINDOW) {
            self.track.pop_front();
        }
        let before = self.track.iter().rfind(|f| f.at <= now - STEP);
        let speed = before.map(|f| (f.gap - gap) / (now - f.at));
        let last = self.track.back().map_or(now, |f| f.at);
        self.track.push_back(Frame {
            at: now,
            gap,
            speed,
        });
        if let Some((then, least)) = &mut self.knocked {
            *least = least.min(gap);
            if now - *then >= BOUNCE && gap >= *least + PART {
                self.knocked = None;
                self.track.clear();
                self.track.push_back(Frame {
                    at: now,
                    gap,
                    speed: None,
                })
            }
            return false;
        }
        let Some(speed) = speed else { return false };
        // How fast they were a moment ago, or before tracking was lost.
        let since = (now - SUDDEN).min(last);
        let fastest = (self.track.iter())
            .filter(|f| f.at >= since)
            .filter_map(|f| f.speed)
            .fold(speed, f32::max);
        let farthest = self.track.iter().map(|f| f.gap).fold(gap, f32::max);
        let hit = gap <= REACH
            && farthest - gap >= SWING * share
            && fastest - speed.max(0.) >= STOP * share;
        if hit {
            self.knocked = Some((now, gap))
        }
        hit
    }
}
#[cfg(test)]
pub mod tests {
    use super::*;
    /// Two controllers held side by side with this much room between them,
    /// pointing `out` from straight ahead, in radians, away from each other.
    pub fn held(room: f32, out: f32) -> [Matrix; 2] {
        let at = |x: f32| {
            let pose = |side: f32| Pose::aimed([side * x, 1.2, -0.3], side * out, 0.);
            [pose(-0.5), pose(0.5)]
        };
        // Along x the gap grows with the distance, if not one to one.
        let (mut near, mut far) = (-0.5, 1.5);
        for _ in 0..40 {
            let x = (near + far) / 2.;
            if gap(at(x)) < room { near = x } else { far = x }
        }
        at(far)
    }
    /// The gap through straight segments between `(time, gap)` keys, seen at
    /// 90 Hz until `end` by hands pointing `out`, and the taps it comes to.
    fn run(keys: &[(f32, f32)], end: f32, out: f32) -> Vec<(Tap, f32)> {
        let mut taps = Taps::default();
        let mut told = vec![];
        for frame in 0..=(end * 90.) as usize {
            let now = frame as f32 / 90.;
            let i = keys.iter().rposition(|k| k.0 <= now).unwrap_or(0);
            let (t0, d0) = keys[i];
            let room = keys.get(i + 1).map_or(d0, |&(t1, d1)| {
                d0 + (d1 - d0) * ((now - t0) / (t1 - t0)).clamp(0., 1.)
            });
            if let Some(tap) = taps.feed(now, Some(held(room, out))) {
                told.push((tap, now))
            }
        }
        told
    }
    fn kinds(taps: &[(Tap, f32)]) -> Vec<Tap> {
        taps.iter().map(|t| t.0).collect()
    }
    const ONE: [(f32, f32); 4] = [(0.1, 0.1), (0.25, 0.), (0.3, 0.), (0.45, 0.1)];
    #[test]
    fn a_knock_counts_however_they_are_held() {
        for out in [-0.5, 0., 0.7, 1.5] {
            let taps = run(&ONE, 2., out);
            assert_eq!(kinds(&taps), [Tap::Single], "{out}");
            // Told once no second can follow.
            let at = taps[0].1 - DOUBLE;
            assert!((0.24..0.33).contains(&at), "{at}")
        }
        // Their tips are well apart as they touch, pointing outward.
        let [a, b] = held(0., 1.5).map(|m| Pose(m).origin()[0]);
        assert!((a - b).abs() > 0.12, "{}", a - b)
    }
    #[test]
    fn two_quick_ones_are_a_double_and_nothing_else() {
        // Small ones, never far apart.
        let small = [
            (0.1, 0.05),
            (0.2, 0.),
            (0.25, 0.),
            (0.33, 0.04),
            (0.42, 0.),
            (0.6, 0.),
            (0.8, 0.3),
        ];
        let taps = run(&small, 2., 0.3);
        assert_eq!(kinds(&taps), [Tap::Double]);
        // Told as they hit, not after a wait.
        assert!(taps[0].1 < 0.47, "{}", taps[0].1);
        // And wide ones, bouncing right off.
        let wide = [(0.1, 0.3), (0.3, 0.), (0.45, 0.3), (0.6, 0.), (0.8, 0.3)];
        assert_eq!(kinds(&run(&wide, 2., 0.)), [Tap::Double]);
    }
    #[test]
    fn further_apart_they_are_two_singles() {
        let two = ONE.map(|(t, d)| (t + 1., d));
        let taps = run(&[ONE, two].concat(), 3., 0.);
        assert_eq!(kinds(&taps), [Tap::Single, Tap::Single]);
    }
    #[test]
    fn a_bounce_is_not_a_second_knock() {
        let bounce = [(0.1, 0.1), (0.25, 0.), (0.28, 0.02), (0.31, 0.), (1., 0.)];
        assert_eq!(kinds(&run(&bounce, 2., 0.)), [Tap::Single]);
    }
    #[test]
    fn nothing_else_is_a_knock() {
        // Easing together at 0.15 m/s, and parting.
        assert_eq!(run(&[(0., 0.3), (2., 0.), (3., 0.3)], 4., 0.), []);
        // Swinging at each other and stopping short.
        assert_eq!(run(&[(0.1, 0.4), (0.4, 0.09), (1., 0.4)], 2., 0.), []);
        // Resting together, the hands not quite still.
        let rest: Vec<_> = (0..40)
            .map(|i| (i as f32 * 0.05, if i % 2 == 0 { 0. } else { 0.01 }))
            .collect();
        assert_eq!(run(&rest, 3., 0.), []);
    }
    /// Gaps as they were in Pxl's hands, in tenths of a millimeter at 90 Hz.
    const KNOCK: &[i32] = &[
        452, 446, 439, 433, 428, 419, 410, 401, 394, 383, 371, 358, 344, 334, 320, 305, 291, 281,
        268, 253, 235, 177, 182, 189, 195, 195, 194, 180, 155, 167, 199, 242, 291, 321, 315, 330,
        351, 366, 376, 386, 393, 402, 411, 417, 422, 428, 433, 437, 441, 444, 450, 454, 459, 461,
    ];
    const TWO: &[i32] = &[
        517, 513, 508, 502, 498, 490, 480, 468, 454, 444, 425, 403, 377, 358, 322, 278, 231, 170,
        170, 171, 162, 160, 158, 156, 156, 157, 163, 175, 192, 221, 252, 266, 268, 250, 213, 162,
        181, 176, 176, 183, 188, 211, 235, 235, 251, 264, 288, 312, 334, 347, 366, 385, 407, 430,
        446, 468, 489, 513, 529, 551, 570, 584, 601, 607, 623, 640, 656,
    ];
    const SMALL_TWO: &[i32] = &[
        410, 402, 395, 386, 377, 370, 359, 349, 339, 331, 320, 309, 296, 283, 272, 254, 232, 207,
        209, 176, 183, 179, 169, 165, 167, 173, 187, 201, 226, 253, 275, 286, 283, 271, 247, 219,
        199, 162, 149, 137, 128, 126, 126, 129, 137, 147, 164, 186, 210, 236, 253, 279, 304, 329,
        345, 368, 389, 410, 430, 443, 463, 481, 500,
    ];
    const BROUGHT_TO_REST: &[i32] = &[
        826, 816, 804, 792, 784, 771, 756, 740, 728, 709, 670, 632, 605, 566, 526, 486, 447, 423,
        387, 354, 325, 296, 278, 254, 230, 207, 193, 173, 160, 148, 145, 144, 140, 138, 137, 137,
        138, 138, 139, 138, 138, 138, 140, 141, 141, 141, 141, 141, 141, 142,
    ];
    #[test]
    fn real_knocks_count_and_coming_to_rest_does_not() {
        let heard = |gaps: &[i32]| {
            let mut taps = Taps::default();
            let still = [gaps[gaps.len() - 1]; 60];
            (gaps.iter().chain(&still).enumerate())
                .filter_map(|(i, &gap)| {
                    taps.feed(i as f32 / 90., Some(held(gap as f32 * 1e-4, 0.3)))
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(heard(KNOCK), [Tap::Single]);
        assert_eq!(heard(TWO), [Tap::Double]);
        assert_eq!(heard(SMALL_TWO), [Tap::Double]);
        assert_eq!(heard(BROUGHT_TO_REST), [])
    }
    #[test]
    fn tracking_may_blink_but_not_be_gone() {
        let knocks = |gone: f32| {
            let mut taps = Taps::default();
            let mut told = vec![];
            for frame in 0..180 {
                let now = frame as f32 / 90.;
                // In at 1 m/s, lost 2 cm before they hit.
                let room = (0.3 - now).max(0.);
                let seen = !(0.28..0.28 + gone).contains(&now);
                told.extend(taps.feed(now, seen.then(|| held(room, 0.))))
            }
            told
        };
        assert_eq!(knocks(0.08), [Tap::Single]);
        assert_eq!(knocks(0.5), [])
    }
}
