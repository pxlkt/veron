//! Knocking the two controllers together, told from the controller poses.
//! A knock is the tips coming into contact while closing fast; they must
//! part again before the next one counts, so holding them together or
//! easing them together is never a knock.
use std::collections::VecDeque;

/// Controller tips closer than this are touching.
pub const CONTACT: f32 = 0.12;
/// Tips this far apart have parted after a knock.
pub const APART: f32 = 0.16;
/// The closing speed, in m/s from the farthest point in the last
/// `SPEED_WINDOW` seconds, that makes contact a knock rather than the hands
/// meeting.
pub const KNOCK_SPEED: f32 = 0.5;
pub const SPEED_WINDOW: f32 = 0.1;
/// A second knock within this many seconds makes a double knock. A single
/// knock is only told once this has passed without a second.
pub const DOUBLE: f32 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tap {
    Single,
    Double,
}
#[derive(Default)]
pub struct Taps {
    /// Recent tip distances, oldest first, reaching back `SPEED_WINDOW`.
    history: VecDeque<(f32, f32)>,
    /// In contact since the last knock or meeting.
    touching: bool,
    /// When a knock happened that may still get its second.
    pending: Option<f32>,
}
impl Taps {
    /// Feed one frame: the time in seconds and both controller tip
    /// positions, when both are tracked.
    pub fn feed(&mut self, now: f32, tips: Option<[[f32; 3]; 2]>) -> Option<Tap> {
        let expired = self
            .pending
            .filter(|t| now - t > DOUBLE)
            .map(|_| Tap::Single);
        if expired.is_some() {
            self.pending = None
        }
        let Some([a, b]) = tips else {
            self.history.clear();
            return expired;
        };
        let distance = (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt();
        self.history.push_back((now, distance));
        while self
            .history
            .front()
            .is_some_and(|h| h.0 < now - SPEED_WINDOW)
        {
            self.history.pop_front();
        }
        if self.touching {
            self.touching = distance < APART;
            return expired;
        }
        if distance >= CONTACT {
            return expired;
        }
        self.touching = true;
        // Closing speed from the farthest point in the window, so a bounce
        // away between two knocks does not hide the second approach.
        let speed = (self.history.iter())
            .filter(|h| h.0 < now)
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(0., |&(then, before)| (before - distance) / (now - then));
        if speed < KNOCK_SPEED {
            return expired;
        }
        match self.pending.take() {
            Some(_) => Some(Tap::Double),
            None => {
                self.pending = Some(now);
                expired
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Tip distance through straight segments between `(time, distance)`
    /// keys, sampled at 90 Hz until `end`, and the taps that come out.
    fn run(keys: &[(f32, f32)], end: f32) -> Vec<(Tap, f32)> {
        let mut taps = Taps::default();
        let mut out = vec![];
        for frame in 0..=(end * 90.) as usize {
            let now = frame as f32 / 90.;
            let i = keys.iter().rposition(|k| k.0 <= now).unwrap_or(0);
            let (t0, d0) = keys[i];
            let distance = keys.get(i + 1).map_or(d0, |&(t1, d1)| {
                d0 + (d1 - d0) * ((now - t0) / (t1 - t0)).clamp(0., 1.)
            });
            if let Some(tap) = taps.feed(now, Some([[0., 1.2, -0.3], [distance, 1.2, -0.3]])) {
                out.push((tap, now))
            }
        }
        out
    }
    #[test]
    fn one_knock_is_told_once_the_double_window_has_passed() {
        // 1 m/s in, a bounce and back out.
        let taps = run(&[(0., 0.4), (0.3, 0.08), (0.45, 0.3)], 2.);
        assert_eq!(taps.len(), 1);
        let (tap, at) = taps[0];
        assert_eq!(tap, Tap::Single);
        let contact = 0.3 * (0.4 - CONTACT) / (0.4 - 0.08);
        assert!(
            at > contact + DOUBLE && at < contact + DOUBLE + 0.03,
            "{at}"
        )
    }
    #[test]
    fn two_quick_knocks_are_a_double_and_nothing_else() {
        let taps = run(
            &[
                (0., 0.4),
                (0.3, 0.08),
                (0.42, 0.22),
                (0.55, 0.08),
                (0.75, 0.35),
            ],
            2.,
        );
        assert_eq!(taps.len(), 1);
        assert_eq!(taps[0].0, Tap::Double);
        // Told at the second contact, not after a wait.
        assert!(taps[0].1 < 0.55, "{}", taps[0].1);
        // A full swing apart between them, inside the speed window.
        let taps = run(
            &[
                (0., 0.4),
                (0.3, 0.08),
                (0.38, 0.4),
                (0.46, 0.08),
                (0.6, 0.4),
            ],
            2.,
        );
        assert_eq!(taps.iter().map(|t| t.0).collect::<Vec<_>>(), [Tap::Double]);
    }
    #[test]
    fn knocks_further_apart_are_two_singles() {
        let taps = run(
            &[
                (0., 0.4),
                (0.3, 0.08),
                (0.5, 0.4),
                (1.2, 0.4),
                (1.5, 0.08),
                (1.7, 0.4),
            ],
            3.,
        );
        assert_eq!(
            taps.iter().map(|t| t.0).collect::<Vec<_>>(),
            [Tap::Single, Tap::Single]
        );
    }
    #[test]
    fn hands_easing_together_do_not_knock() {
        // 0.15 m/s: bringing the hands together, not knocking them.
        assert_eq!(run(&[(0., 0.4), (2.2, 0.07), (3., 0.4)], 4.), [])
    }
    #[test]
    fn holding_them_together_is_one_knock() {
        // A knock, then resting together with a little wobble that stays
        // inside the parting distance.
        let mut keys = vec![(0., 0.4), (0.3, 0.08)];
        for i in 0..20 {
            let t = 0.4 + i as f32 * 0.1;
            keys.push((t, if i % 2 == 0 { 0.13 } else { 0.06 }))
        }
        let taps = run(&keys, 3.);
        assert_eq!(taps.len(), 1);
        assert_eq!(taps[0].0, Tap::Single)
    }
    #[test]
    fn losing_tracking_forgets_the_approach() {
        let mut taps = Taps::default();
        let at = |d: f32| Some([[0., 0., 0.], [d, 0., 0.]]);
        assert_eq!(taps.feed(0., at(0.4)), None);
        assert_eq!(taps.feed(0.05, None), None);
        // Reappearing already close is not a knock.
        assert_eq!(taps.feed(0.1, at(0.05)), None);
        assert_eq!(taps.feed(1., at(0.05)), None)
    }
}
