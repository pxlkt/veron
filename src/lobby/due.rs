//! When a guest shows a picture and plays a sound: as soon as they can while
//! nearly everything that comes is still on time. The page does the same in
//! web/src/app/due.ts. All times are in microseconds.
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Instant,
};

/// How long things take is remembered for this many times this long.
const SLICES: usize = 20;
const SLICE: i64 = 500_000;
/// What is there this long before it is due is on time.
const SPARE: i64 = 4_000;
/// For this long after the beginning nobody minds a jump.
const SETTLE: i64 = 1_500_000;
/// Later on it moves by this much of the time that passes, which nobody hears
/// in the sound, unless it is this much too soon or too late.
const SLOW: f64 = 0.005;
const SOON: i64 = 15_000;
const LATE: i64 = 150_000;

/// Pictures and sound have one of these in common, and stay together.
#[derive(Default)]
pub struct Due {
    /// The longest that something took in each slice, the latest last. The
    /// host's clock is another, and how far off it is counts as well.
    worst: VecDeque<i64>,
    slice: i64,
    began: Option<i64>,
    /// Something with this stamp is due so much later by our clock.
    after: i64,
    moved: i64,
}
impl Due {
    /// Something with this stamp could be shown or played at `now`.
    pub fn came(&mut self, now: i64, stamp: i64) {
        let took = now - stamp;
        let began = *self.began.get_or_insert_with(|| {
            (self.slice, self.moved) = (now, now);
            now
        });
        if self.worst.is_empty() || now - self.slice >= SLICE {
            self.slice = now;
            self.worst.push_back(took);
            if self.worst.len() > SLICES {
                self.worst.pop_front();
            }
        }
        let last = self.worst.back_mut().expect("just made");
        *last = took.max(*last);
        let passed = (now - self.moved).max(0);
        self.moved += passed;
        let by = self.wanted() - self.after;
        if now - began < SETTLE || !(-LATE..SOON).contains(&by) {
            self.after += by
        } else {
            let most = (passed as f64 * SLOW) as i64;
            self.after += by.clamp(-most, most)
        }
    }
    /// One slice may be worse than this. What happens once in ten seconds is
    /// no reason to be late all the time, and the first of all waited for the
    /// connection to get going. Where it stopped altogether, the slices beside
    /// that have some of it as well.
    fn wanted(&self) -> i64 {
        let slices = || self.worst.iter().copied().enumerate();
        let Some((at, most)) = slices().max_by_key(|v| v.1) else {
            return 0;
        };
        let but = |near: usize| {
            let others = slices().filter(|v| v.0.abs_diff(at) > near);
            others.map(|v| v.1).max()
        };
        let rest = but(1).filter(|rest| most - rest > LATE);
        SPARE + rest.or(but(0)).unwrap_or(most)
    }
    pub fn at(&self, stamp: i64) -> i64 {
        stamp + self.after
    }
    /// What has this stamp is due at `now`.
    pub fn stamp(&self, now: i64) -> i64 {
        now - self.after
    }
}
/// What the pictures' window and the sound's stream go by together.
#[derive(Clone)]
pub struct Clock(Arc<(Instant, Mutex<Due>)>);
impl Default for Clock {
    fn default() -> Self {
        Self(Arc::new((Instant::now(), Default::default())))
    }
}
impl Clock {
    pub fn now(&self) -> i64 {
        self.0.0.elapsed().as_micros() as i64
    }
    pub fn due(&self) -> MutexGuard<'_, Due> {
        self.0.1.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const MS: i64 = 1000;
    /// Pictures 16 ms apart from here on, each on its way for so long.
    fn run(due: &mut Due, from: i64, ms: i64, took: impl Fn(i64) -> i64) -> i64 {
        for i in 0..ms / 16 {
            let stamp = from + i * 16 * MS;
            due.came(stamp + took(i) * MS, stamp)
        }
        from + ms * MS
    }
    #[test]
    fn it_waits_for_nearly_all_and_no_longer() {
        let mut due = Due::default();
        let after = |due: &Due| due.at(0) / MS;
        // The connection is slow at first, and then steady.
        let t = run(&mut due, 0, 1000, |i| (200 - i * 8).max(40));
        let t = run(&mut due, t, 1000, |_| 40);
        assert_eq!(after(&due), 44);
        // Something late now and then is waited for, and is not worse for it.
        let t = run(&mut due, t, 9000, |i| if i % 100 == 99 { 70 } else { 40 });
        assert_eq!(after(&due), 74);
        // Better again, it goes back slowly, and is not told by one alone.
        let t = run(&mut due, t, 10_500, |_| 40);
        let before = due.at(0);
        let t = run(&mut due, t, 2000, |i| if i == 50 { 90 } else { 40 });
        assert!((before - due.at(0) - 10 * MS).abs() < MS);
        let t = run(&mut due, t, 6000, |_| 40);
        assert_eq!(after(&due), 44);
        // Everything stops for a while, and then comes at once.
        let stop = |i: i64| (900 - i * 16).max(40);
        due.came(t + 20 * MS, t - 20 * MS);
        let t = run(&mut due, t, 2000, stop);
        // It is due as after the one that was late by itself.
        assert_eq!(after(&due), 94);
        let t = run(&mut due, t, 12_000, |_| 40);
        // All of it later, it follows at once, both ways.
        let t = run(&mut due, t, 1500, |_| 300);
        assert_eq!(after(&due), 304);
        run(&mut due, t, 11_000, |_| 40);
        assert_eq!(after(&due), 44);
        assert_eq!(due.stamp(due.at(77)), 77)
    }
    #[test]
    fn a_stall_is_forgotten() {
        // What waited comes within 250 to 850 ms, so that more or less of it
        // is in the second slice.
        for faster in 16..=24 {
            let mut due = Due::default();
            let t = run(&mut due, 0, 12_000, |_| 40);
            run(&mut due, t, 2000, |i| (900 - i * faster / 2).max(40));
            assert_eq!(due.at(0) / MS, 44, "{faster}")
        }
    }
}
