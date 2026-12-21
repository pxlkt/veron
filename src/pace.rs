//! When the compositor's frames start. Each is done just before the headset
//! asks for its next picture, so what an app has drawn is shown as soon as
//! it can be, and no picture is shown for longer than another.
use std::time::{Duration, Instant};

/// Without a headset's clock to follow.
pub const FRAME: Duration = Duration::from_micros(16_667);
/// A headset that has asked for nothing for this long keeps no time.
const SILENT: Duration = Duration::from_millis(250);
/// Kept free between the end of a frame and the headset's next, for one
/// that takes longer than those before it.
const SPARE: Duration = Duration::from_micros(1_500);
/// How much of its lead a frame that was quicker gives back.
const RELAX: f32 = 0.02;

/// The headset's clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beat {
    /// When it last asked for a picture.
    pub at: Instant,
    pub period: Duration,
}
#[derive(Default)]
pub struct Pace {
    /// How long frames take of late: the slowest, slowly forgotten.
    slowest: Duration,
}
impl Pace {
    /// When to start the frame after one that ran from `start` to `done`.
    pub fn next(&mut self, start: Instant, done: Instant, beat: Option<Beat>) -> Instant {
        let took = done - start;
        self.slowest = if took > self.slowest {
            took
        } else {
            self.slowest - (self.slowest - took).mul_f32(RELAX)
        };
        let Some(Beat { at, period }) = beat.filter(|b| done - b.at.min(done) < SILENT) else {
            return start + FRAME;
        };
        let lead = (self.slowest + SPARE).min(period);
        // The first beat this frame was not for: a frame starts `lead`
        // before its own, give or take what the headset's clock wavers.
        let after = start + period / 2 + lead;
        let since = after.saturating_duration_since(at).as_secs_f64();
        let beats = (since / period.as_secs_f64()).ceil();
        at + period.mul_f64(beats) - lead
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const PERIOD: Duration = Duration::from_micros(11_111);
    const MS: Duration = Duration::from_millis(1);
    #[test]
    fn a_frame_ends_just_before_each_beat() {
        let zero = Instant::now();
        let (mut pace, mut start) = (Pace::default(), zero + 5 * MS);
        for i in 0..400u32 {
            // One in fifty takes three times as long.
            let took = if i % 50 == 49 { 6 * MS } else { 2 * MS };
            let done = start + took;
            let since = done - zero;
            let last = (since.as_nanos() / PERIOD.as_nanos()) as u32;
            // Its clock wavers by up to half a millisecond.
            let waver = Duration::from_micros(u64::from(i * 7919 % 500));
            let at = (zero + PERIOD * last + waver).min(done);
            let next = pace.next(start, done, Some(Beat { at, period: PERIOD }));
            if i > 2 {
                let apart = next - start;
                assert!(apart > PERIOD / 2 && apart < PERIOD * 2, "{i}: {apart:?}");
                // It is early enough for the next beat, and not by much.
                let to_beat = PERIOD
                    - Duration::from_nanos(((next - zero).as_nanos() % PERIOD.as_nanos()) as u64);
                assert!(to_beat > 2 * MS && to_beat < 8 * MS, "{i}: {to_beat:?}");
            }
            start = next;
        }
        let frames = (start - zero).as_secs_f64() / PERIOD.as_secs_f64();
        assert!((frames - 400.).abs() < 3., "one for each beat: {frames}");
    }
    #[test]
    fn without_a_clock_it_keeps_its_own() {
        let zero = Instant::now();
        let mut pace = Pace::default();
        assert_eq!(pace.next(zero, zero + MS, None), zero + FRAME);
        let old = Beat {
            at: zero,
            period: PERIOD,
        };
        let start = zero + Duration::from_secs(1);
        assert_eq!(pace.next(start, start + MS, Some(old)), start + FRAME);
    }
    #[test]
    fn frames_that_are_too_slow_do_not_pile_up() {
        let zero = Instant::now();
        let mut pace = Pace::default();
        let beat = Beat {
            at: zero,
            period: PERIOD,
        };
        let next = pace.next(zero, zero + 30 * MS, Some(beat));
        assert!(next < zero + 45 * MS && next > zero);
    }
}
