//! When the compositor's frames start, and when the theater screen's client is
//! told to start its next one. Each compositor tick ends just before the
//! headset asks for its next picture, and the theater screen's frame callback
//! is held until just early enough for that client to finish before the tick,
//! so its picture does not sit idle with stale input.
use crate::registry::Id;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

/// Without a headset's clock to follow.
pub const FRAME: Duration = Duration::from_micros(16_667);
/// A headset that has asked for nothing for this long keeps no time.
const SILENT: Duration = Duration::from_millis(250);
/// Minimum margin between the end of a compositor tick and the headset's beat,
/// plus observed beat waver up to `MAX_SPARE`.
const BASE_SPARE: Duration = Duration::from_micros(450);
const MAX_SPARE: Duration = Duration::from_micros(1_500);
/// How much of its lead a quicker tick or steadier beat gives back.
const RELAX: f32 = 0.02;
/// How gently a later-than-predicted beat pulls the clock anchor forward, so
/// slow oscillator drift is followed without letting a single late beat push
/// the next tick past the grid.
const DRIFT_PULL: f32 = 0.05;
/// Latest point before a beat when a late theater-screen commit or fence can
/// still be composed and published in time for the presenter.
pub const CATCHUP_CUTOFF: Duration = Duration::from_micros(300);

/// Number of recent theater-screen frame durations kept for callback pacing.
const SCREEN_WINDOW: usize = 48;
/// Base safety margin between the client's expected commit and the tick start.
const CLIENT_BASE_MARGIN: Duration = Duration::from_micros(300);
/// Margin added when a client misses a beat even though its work fit in one
/// frame period, slowly relaxed on subsequent hits.
const MISS_BUMP: Duration = Duration::from_micros(400);
const MAX_EXTRA_MARGIN: Duration = Duration::from_micros(2_000);

/// The headset's clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beat {
    /// When it last asked for a picture.
    pub at: Instant,
    pub period: Duration,
}
/// Timing plan produced at the end of a compositor tick.
#[derive(Debug, Clone, Copy)]
pub struct Plan {
    /// When the next compositor tick should start.
    pub next_tick: Instant,
    /// The upcoming beat that the tick just finished was preparing for, if it
    /// has not passed yet.
    pub current_beat: Option<Instant>,
    /// The beat that `next_tick` will prepare for, when following a headset.
    pub target_beat: Option<Instant>,
    pub period: Duration,
    /// How far before `target_beat` the compositor starts its tick.
    pub lead: Duration,
}
fn apart(a: Instant, b: Instant) -> Duration {
    a.max(b) - a.min(b)
}
/// Phase-locked estimate of the headset's beat grid and its observed waver.
struct Clock {
    origin: Instant,
    period: Duration,
    waver: Duration,
    last: Instant,
}
impl Clock {
    fn observe(&mut self, beat: Beat) {
        if self.period.abs_diff(beat.period) > Duration::from_micros(500) {
            *self = Self::new(beat);
            return;
        }
        if beat.at == self.last {
            return;
        }
        self.last = beat.at;
        self.period = beat.period;
        let pred = if beat.at >= self.origin {
            let steps = ((beat.at - self.origin).as_secs_f64() / beat.period.as_secs_f64()).round();
            self.origin + beat.period.mul_f64(steps)
        } else {
            self.origin = beat.at;
            self.waver = Duration::ZERO;
            return;
        };
        let err = apart(beat.at, pred);
        if err > beat.period / 4 {
            self.origin = beat.at;
            self.waver = Duration::ZERO;
            return;
        }
        if beat.at < pred {
            self.origin = beat.at;
        } else {
            self.origin = pred + err.mul_f32(DRIFT_PULL);
        }
        self.waver = if err > self.waver {
            err
        } else {
            self.waver - (self.waver - err).mul_f32(RELAX)
        };
    }
    fn new(beat: Beat) -> Self {
        Self {
            origin: beat.at,
            period: beat.period,
            waver: Duration::ZERO,
            last: beat.at,
        }
    }
}
#[derive(Default)]
pub struct Pace {
    /// How long frames take of late: the slowest, slowly forgotten.
    slowest: Duration,
    clock: Option<Clock>,
}
impl Pace {
    fn spare(&self) -> Duration {
        let waver = self.clock.as_ref().map_or(Duration::ZERO, |c| c.waver);
        (BASE_SPARE + waver).min(MAX_SPARE)
    }
    /// Plan the next tick and report the headset beats around a tick that ran
    /// from `start` to `done`.
    pub fn plan(&mut self, start: Instant, done: Instant, beat: Option<Beat>) -> Plan {
        let took = done.saturating_duration_since(start);
        self.slowest = if took > self.slowest {
            took
        } else {
            self.slowest - (self.slowest - took).mul_f32(RELAX)
        };
        let Some(beat) = beat.filter(|b| done.saturating_duration_since(b.at) < SILENT) else {
            self.clock = None;
            return Plan {
                next_tick: start + FRAME,
                current_beat: None,
                target_beat: None,
                period: FRAME,
                lead: self.slowest,
            };
        };
        match &mut self.clock {
            Some(c) => c.observe(beat),
            None => self.clock = Some(Clock::new(beat)),
        }
        let origin = self.clock.as_ref().unwrap().origin;
        let period = beat.period;
        let lead = (self.slowest + self.spare()).min(period);
        // The first beat this frame was not for: a frame starts `lead`
        // before its own, give or take what the headset's clock wavers.
        let after = start + period / 2 + lead;
        let since = after.saturating_duration_since(origin).as_secs_f64();
        let beats = (since / period.as_secs_f64()).ceil();
        let target_beat = origin + period.mul_f64(beats);
        let current_beat = (beats >= 1.0)
            .then(|| origin + period.mul_f64(beats - 1.0))
            .filter(|&b| done < b);
        Plan {
            next_tick: target_beat - lead,
            current_beat,
            target_beat: Some(target_beat),
            period,
            lead,
        }
    }
    /// When to start the frame after one that ran from `start` to `done`.
    #[cfg(test)]
    pub fn next(&mut self, start: Instant, done: Instant, beat: Option<Beat>) -> Instant {
        self.plan(start, done, beat).next_tick
    }
}

struct Sent {
    at: Instant,
    target_beat: Instant,
    period: Duration,
}
#[derive(Clone, Copy)]
struct Pending {
    release_at: Instant,
    target_beat: Instant,
}
/// Adaptive frame-callback pacer for the theater screen's window. Measures how
/// long that client takes from callback to ready commit (including any DMA-BUF
/// writer fence) and delays its next callback so the frame finishes just before
/// the compositor tick, with a safety margin and immediate fallback on misses.
#[derive(Default)]
pub struct ScreenPace {
    screen: Option<Id>,
    sent: Option<Sent>,
    history: VecDeque<Duration>,
    extra_margin: Duration,
    pending: Option<Pending>,
    satisfied_beat: Option<Instant>,
}
/// Nearest beat on the grid anchored at `grid_beat` that is strictly after
/// `now + CATCHUP_CUTOFF`.
fn upcoming_beat(now: Instant, grid_beat: Instant, period: Duration) -> Instant {
    let cutoff = now + CATCHUP_CUTOFF;
    let mut b = grid_beat;
    while let Some(prev) = b.checked_sub(period) {
        if prev > cutoff {
            b = prev;
        } else {
            break;
        }
    }
    while b <= cutoff {
        b += period;
    }
    b
}
impl ScreenPace {
    /// Keep pace state aligned with the current theater screen. Returns `true`
    /// if the screen changed or closed and any held callbacks should be flushed.
    pub fn sync(&mut self, screen: Option<Id>) -> bool {
        if self.screen == screen {
            return false;
        }
        self.reset();
        self.screen = screen;
        true
    }
    pub fn reset(&mut self) {
        self.sent = None;
        self.history.clear();
        self.extra_margin = Duration::ZERO;
        self.pending = None;
        self.satisfied_beat = None;
    }
    /// Whether `beat` still needs a fresh picture from the theater screen.
    pub fn needs_catchup(&self, beat: Instant, period: Duration) -> bool {
        self.satisfied_beat
            .is_none_or(|s| apart(s, beat) >= period / 2)
    }
    pub fn mark_satisfied(&mut self, beat: Instant) {
        self.satisfied_beat = Some(beat);
    }
    /// Record a commit from the theater screen's client at `now`. Only commits
    /// carrying a new buffer update the measured render time and beat status.
    pub fn on_commit(&mut self, now: Instant, has_buffer: bool, has_callback: bool, plan: &Plan) {
        let Some(grid_beat) = plan.target_beat else {
            self.pending = None;
            return;
        };
        let period = plan.period;
        let upcoming = upcoming_beat(now, grid_beat, period);
        let missed = if has_buffer {
            let missed = if let Some(sent) = self.sent.take() {
                let work = now.saturating_duration_since(sent.at);
                if self.history.len() == SCREEN_WINDOW {
                    self.history.pop_front();
                }
                self.history.push_back(work);
                let missed = now + CATCHUP_CUTOFF >= sent.target_beat;
                if missed && work < sent.period {
                    self.extra_margin = (self.extra_margin + MISS_BUMP).min(MAX_EXTRA_MARGIN);
                } else if !missed {
                    self.extra_margin = self.extra_margin.mul_f32(0.95);
                    if self.extra_margin < Duration::from_micros(20) {
                        self.extra_margin = Duration::ZERO;
                    }
                }
                missed
            } else {
                false
            };
            self.satisfied_beat = Some(upcoming);
            missed
        } else {
            false
        };
        if !has_callback {
            return;
        }
        // On a hit, `upcoming` is the beat this commit satisfies, so the next
        // frame aims for `upcoming + period`. On a miss, aim straight for
        // `upcoming` (fast fallback) so a quick follow-up frame can replace the
        // late one before `upcoming` and never sits idle for an extra beat.
        let target_beat = if missed { upcoming } else { upcoming + period };
        let release_at = self.schedule_release(now, target_beat, period, plan.lead);
        self.pending = Some(Pending {
            release_at,
            target_beat,
        });
    }
    /// If the client has held callbacks with no scheduled release (e.g. a
    /// callback-only commit without a prior `on_commit` schedule), schedule it
    /// immediately so the client can never stall.
    pub fn ensure_scheduled(&mut self, now: Instant, plan: &Plan) {
        if self.pending.is_some() {
            return;
        }
        if let Some(grid_beat) = plan.target_beat {
            let target_beat = upcoming_beat(now, grid_beat, plan.period);
            self.pending = Some(Pending {
                release_at: now,
                target_beat,
            });
        }
    }
    fn schedule_release(
        &self,
        now: Instant,
        target_beat: Instant,
        period: Duration,
        tick_lead: Duration,
    ) -> Instant {
        let mut in_budget: Vec<Duration> = self
            .history
            .iter()
            .copied()
            .filter(|&w| w < period)
            .collect();
        if in_budget.is_empty() {
            // No in-budget history yet (startup, or GPU-bound < headset rate):
            // release immediately.
            return now;
        }
        in_budget.sort_unstable();
        let high = *in_budget.last().unwrap();
        let margin = CLIENT_BASE_MARGIN + self.extra_margin;
        let total_lead = tick_lead + high + margin;
        target_beat.checked_sub(total_lead).unwrap_or(now).max(now)
    }
    pub fn next_release(&self) -> Option<Instant> {
        self.pending.map(|p| p.release_at)
    }
    pub fn due(&self, now: Instant) -> bool {
        self.pending.is_some_and(|p| now >= p.release_at)
    }
    /// Record that the scheduled callback was just sent at `now`.
    pub fn on_sent(&mut self, now: Instant, period: Duration) {
        if let Some(pending) = self.pending.take() {
            self.sent = Some(Sent {
                at: now,
                target_beat: pending.target_beat,
                period,
            });
        }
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
    #[test]
    fn pace_and_screen_pace_work_across_refresh_rates() {
        for hz in [60u32, 72, 90, 120] {
            let period = Duration::from_secs_f64(1.0 / f64::from(hz));
            let zero = Instant::now();
            let mut pace = Pace::default();
            let mut screen = ScreenPace::default();
            screen.sync(Some(1));
            let render = Duration::from_millis(2);
            let tick_dur = Duration::from_micros(300);

            let mut start = zero + period - Duration::from_millis(1);
            let mut hits = 0u32;
            for i in 0..80u32 {
                let done = start + tick_dur;
                let last_idx = ((done - zero).as_secs_f64() / period.as_secs_f64()).floor() as u32;
                let beat = Beat {
                    at: zero + period * last_idx,
                    period,
                };
                let plan = pace.plan(start, done, Some(beat));
                if i == 0 {
                    screen.on_commit(done, true, true, &plan);
                }
                if let Some(rel) = screen.next_release()
                    && rel < plan.next_tick
                {
                    screen.on_sent(rel, period);
                    let commit_at = rel + render;
                    let target = plan.target_beat.unwrap();
                    if commit_at < target - CATCHUP_CUTOFF {
                        hits += 1;
                    }
                    // Commit arrives close to the tick, not right after the previous beat.
                    if i > 5 {
                        let idle = target.saturating_duration_since(commit_at);
                        assert!(
                            idle < Duration::from_millis(2),
                            "{hz} Hz frame {i}: idle {idle:?}"
                        );
                    }
                    screen.on_commit(commit_at, true, true, &plan);
                }
                start = plan.next_tick;
            }
            assert!(hits >= 75, "{hz} Hz: only {hits} hits");
        }
    }
    #[test]
    fn screen_pace_recovers_fast_from_overruns_and_adapts_to_load_step() {
        let period = PERIOD;
        let zero = Instant::now();
        let mut screen = ScreenPace::default();
        screen.sync(Some(1));
        let lead = Duration::from_micros(800);
        let plan_for = |beat_idx: u32| Plan {
            next_tick: zero + period * beat_idx - lead,
            current_beat: Some(zero + period * (beat_idx - 1)),
            target_beat: Some(zero + period * beat_idx),
            period,
            lead,
        };
        // Warm up at 2 ms.
        screen.on_commit(zero + period - MS, true, true, &plan_for(2));
        for k in 2..12u32 {
            let rel = screen.next_release().unwrap();
            screen.on_sent(rel, period);
            screen.on_commit(rel + 2 * MS, true, true, &plan_for(k));
        }
        // Now a 10 ms overrun hits on beat 12: arrives mid-way between beat 12 and 13.
        let rel = screen.next_release().unwrap();
        screen.on_sent(rel, period);
        let late = rel + 10 * MS;
        assert!(late > zero + period * 12 && late + 3 * MS < zero + period * 13);
        screen.on_commit(late, true, true, &plan_for(13));
        // Fast fallback targets beat 13 (not 14), so a 2 ms next frame makes beat 13.
        let next_rel = screen.next_release().unwrap();
        assert!(
            next_rel + 2 * MS < zero + period * 13,
            "fast fallback should make beat 13: next_rel={:?}",
            next_rel - zero
        );
        // Step up to 7 ms: after one 7 ms sample, release shifts earlier to fit 7 ms.
        screen.on_sent(next_rel, period);
        screen.on_commit(next_rel + 7 * MS, true, true, &plan_for(14));
        let stepped = screen.next_release().unwrap();
        let target = zero + period * 14;
        assert!(
            stepped + 7 * MS + lead <= target,
            "adapted to 7 ms step: lead={:?}",
            target.saturating_duration_since(stepped)
        );
    }
}
