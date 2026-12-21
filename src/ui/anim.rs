//! Time-based motion. Every animated value is a `Tween`, so nothing depends
//! on the frame rate. Curves and durations follow `design/mockup/reel.js`.

use crate::geom::{Matrix, Pose};

/// Opening and closing panels, hover fades, window settles.
pub const QUICK: f32 = 0.25;
pub const PANEL: f32 = 0.5;

#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub enum Ease {
    /// Most motions.
    #[default]
    Out,
    /// Arrivals. Overshoots slightly before settling.
    Spring,
    /// Theater and other slow moves.
    InOut,
}
impl Ease {
    const fn bezier(self) -> [f32; 4] {
        match self {
            Self::Out => [0.2, 0.8, 0.2, 1.],
            Self::Spring => [0.2, 0.9, 0.3, 1.12],
            Self::InOut => [0.65, 0., 0.35, 1.],
        }
    }
    /// CSS `cubic-bezier` progress for linear time `p`.
    pub fn at(self, p: f32) -> f32 {
        if p <= 0. || p >= 1. {
            return p.clamp(0., 1.);
        }
        let [x1, y1, x2, y2] = self.bezier();
        let bez = |t: f32, a: f32, b: f32| {
            3. * (1. - t).powi(2) * t * a + 3. * (1. - t) * t * t * b + t * t * t
        };
        let (mut lo, mut hi) = (0., 1.);
        for _ in 0..14 {
            let t = (lo + hi) * 0.5;
            if bez(t, x1, x2) < p { lo = t } else { hi = t }
        }
        bez((lo + hi) * 0.5, y1, y2)
    }
}
#[derive(Clone, Copy, Default, Debug)]
pub struct Tween {
    start: f32,
    from: f32,
    to: f32,
    duration: f32,
    ease: Ease,
}
impl Tween {
    /// A value at rest.
    pub fn at(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            ..Default::default()
        }
    }
    pub fn value(&self, now: f32) -> f32 {
        if self.duration <= 0. {
            return self.to;
        }
        let p = (now - self.start) / self.duration;
        if p >= 1. {
            return self.to;
        }
        self.from + (self.to - self.from) * self.ease.at(p)
    }
    /// Head for `to` from wherever the value is now. A repeated target keeps
    /// the motion already under way.
    pub fn set(&mut self, now: f32, to: f32, duration: f32, ease: Ease) {
        if to != self.to {
            *self = Self {
                start: now,
                from: self.value(now),
                to,
                duration,
                ease,
            }
        }
    }
    pub fn toggle(&mut self, now: f32, on: bool, duration: f32, ease: Ease) {
        self.set(now, if on { 1. } else { 0. }, duration, ease)
    }
    pub fn snap(&mut self, value: f32) {
        *self = Self::at(value)
    }
    pub fn target(&self) -> f32 {
        self.to
    }
    pub fn elapsed(&self, now: f32) -> f32 {
        now - self.start
    }
    pub fn settled(&self, now: f32) -> bool {
        self.elapsed(now) >= self.duration
    }
}
/// A pose that eases to where it is sent.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    from: Matrix,
    to: Matrix,
    going: Tween,
}
impl Default for Glide {
    fn default() -> Self {
        Self::at_rest([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]])
    }
}
impl Glide {
    pub fn at_rest(at: Matrix) -> Self {
        Self {
            from: at,
            to: at,
            going: Tween::at(1.),
        }
    }
    pub fn at(&self, now: f32) -> Matrix {
        let t = self.going.value(now);
        if t == 1. {
            self.to
        } else {
            Pose(self.from).blend(self.to, t)
        }
    }
    pub fn target(&self) -> Matrix {
        self.to
    }
    pub fn snap(&mut self, to: Matrix) {
        *self = Self::at_rest(to)
    }
    /// Head for `to` from wherever the pose is now.
    pub fn set(&mut self, now: f32, to: Matrix, duration: f32, ease: Ease) {
        if to != self.to {
            self.from = self.at(now);
            self.to = to;
            self.going.snap(0.);
            self.going.set(now, 1., duration, ease)
        }
    }
    /// The place it is heading for has itself moved to `to`: a motion
    /// under way goes on, and one at rest is there at once.
    pub fn follow(&mut self, to: Matrix) {
        self.to = to
    }
    /// What it is measured from has changed: where it was, is and is going
    /// are each what `f` makes of them.
    pub fn map(&mut self, f: impl Fn(Matrix) -> Matrix) {
        (self.from, self.to) = (f(self.from), f(self.to))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tween_retargets_from_the_current_value_and_lands_exactly() {
        let mut t = Tween::default();
        t.toggle(0., true, 1., Ease::Out);
        let mid = t.value(0.2);
        assert!(mid > 0.2 && mid < 1.);
        t.toggle(0.2, false, 1., Ease::Out);
        assert_eq!(t.value(0.2), mid);
        assert_eq!(t.value(1.2), 0.);
        assert!(t.settled(1.2) && !t.settled(1.1));
        t.set(2., 0.3, 0.5, Ease::Spring);
        assert!((0..100).any(|i| t.value(2. + i as f32 * 0.005) > t.target()));
        assert_eq!(t.value(2.5), 0.3);
    }
}
