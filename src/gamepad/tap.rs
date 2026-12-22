//! Knocking the two controllers together, told from where they are. A knock
//! is what an impact looks like: they close in fast and stop at each other.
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
/// Stopping this close counts as touching: tracking is off by a little as
/// they hit, and fingers are around them.
const REACH: f32 = 0.05;
/// Closing in at least this fast, in m/s, and this far, in meters, is a
/// knock rather than the hands meeting.
const SPEED: f32 = 0.35;
const SWING: f32 = 0.02;
/// They have stopped once this much of that speed is left.
const STOPPED: f32 = 0.4;
/// Speed is measured over this long, and the approach looked for within the
/// last `WINDOW` seconds, over frames in which tracking was lost too.
const STEP: f32 = 0.02;
const WINDOW: f32 = 0.2;
/// The next knock takes them parting this far first, and this long after
/// the last, which leaves out the bounce.
const PART: f32 = 0.015;
const BOUNCE: f32 = 0.09;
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
#[derive(Default)]
pub struct Taps {
    /// Recent times and gaps, oldest first, reaching back `WINDOW`.
    track: VecDeque<(f32, f32)>,
    /// The last knock's time and the least gap since, until they part.
    knocked: Option<(f32, f32)>,
    /// When a knock happened that may still get its second.
    pending: Option<f32>,
}
impl Taps {
    /// Feed one frame: the time in seconds and both controllers' tip poses
    /// as tracked, when both are.
    pub fn feed(&mut self, now: f32, hands: Option<[Matrix; 2]>) -> Option<Tap> {
        let knock = hands.is_some_and(|hands| self.knock(now, gap(hands)));
        let late = self.pending.is_some_and(|t| now - t > DOUBLE);
        if knock && !late && self.pending.take().is_some() {
            return Some(Tap::Double);
        }
        if knock || late {
            self.pending = knock.then_some(now)
        }
        late.then_some(Tap::Single)
    }
    fn knock(&mut self, now: f32, gap: f32) -> bool {
        while self.track.front().is_some_and(|t| t.0 < now - WINDOW) {
            self.track.pop_front();
        }
        self.track.push_back((now, gap));
        if let Some((then, least)) = &mut self.knocked {
            *least = least.min(gap);
            if now - *then >= BOUNCE && gap >= *least + PART {
                self.knocked = None;
                self.track.drain(..self.track.len() - 1);
            }
            return false;
        }
        // The closing speed at each frame, against one `STEP` before it.
        let track = &self.track;
        let speeds = (0..track.len()).filter_map(|i| {
            let (at, near) = track[i];
            let &(then, far) = track.range(..i).rfind(|t| t.0 <= at - STEP)?;
            Some((far - near) / (at - then))
        });
        let (mut fastest, mut speed) = (0_f32, 0.);
        for v in speeds {
            fastest = fastest.max(v);
            speed = v
        }
        let farthest = track.iter().map(|t| t.1).fold(gap, f32::max);
        let hit = gap <= REACH
            && farthest - gap >= SWING
            && fastest >= SPEED
            && speed <= fastest * STOPPED;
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
