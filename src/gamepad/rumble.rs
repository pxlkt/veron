//! The game's force feedback. Games upload rumble effects to the pad and
//! start and stop them; this keeps them and says how hard each motor runs
//! at a given moment. Left is the Xbox pad's strong, low motor and right
//! its weak, high one, so each plays on the Quest controller on its side.
use std::collections::BTreeMap;

/// Each frame's rumble is played as a pulse this long, a little over two
/// frames, so a late frame leaves no gap and a stop is felt promptly.
pub const SLICE: f32 = 0.04;
/// Pulse frequencies: a low buzz for the strong motor, a higher one for
/// the weak motor.
pub const HZ: [f32; 2] = [80., 160.];
/// Motors weaker than this are off.
const FLOOR: f32 = 0.01;

/// A rumble effect as uploaded, in the units of `struct ff_effect`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Effect {
    pub strong: u16,
    pub weak: u16,
    /// Milliseconds per play; 0 plays until stopped.
    pub length: u16,
    /// Milliseconds before each play starts.
    pub delay: u16,
}
#[derive(Default)]
pub struct Rumble {
    effects: BTreeMap<i16, (Effect, Option<Play>)>,
}
#[derive(Clone, Copy)]
struct Play {
    start: f32,
    count: i32,
}
impl Rumble {
    /// Store or replace an effect. A replaced effect that was playing keeps
    /// playing with its new strength.
    pub fn upload(&mut self, id: i16, effect: Effect) {
        let play = self.effects.get(&id).and_then(|e| e.1);
        self.effects.insert(id, (effect, play));
    }
    pub fn erase(&mut self, id: i16) {
        self.effects.remove(&id);
    }
    /// Play an effect `count` times from `now`, or stop it with 0.
    pub fn play(&mut self, id: i16, count: i32, now: f32) {
        if let Some((_, play)) = self.effects.get_mut(&id) {
            *play = (count > 0).then_some(Play { start: now, count })
        }
    }
    /// Each motor's strength at `now`, 0 to 1.
    pub fn motors(&self, now: f32) -> [f32; 2] {
        let mut out = [0f32; 2];
        for (effect, play) in self.effects.values() {
            let Some(play) = play else { continue };
            let delay = f32::from(effect.delay) / 1000.;
            let length = f32::from(effect.length) / 1000.;
            let into = now - play.start;
            let period = delay + length;
            let on = if effect.length == 0 {
                into >= delay
            } else {
                into < period * play.count as f32 && into % period >= delay
            };
            if on {
                for (motor, level) in out.iter_mut().zip([effect.strong, effect.weak]) {
                    *motor += f32::from(level) / f32::from(u16::MAX)
                }
            }
        }
        out.map(|v| v.min(1.))
    }
}
/// The haptic pulse, `[delay, duration, frequency, amplitude]`, that plays
/// each motor on its controller for one frame, if it is running.
pub fn pulses(motors: [f32; 2]) -> [Option<[f32; 4]>; 2] {
    std::array::from_fn(|hand| {
        let amplitude = motors[hand].clamp(0., 1.);
        (amplitude > FLOOR).then_some([0., SLICE, HZ[hand], amplitude])
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn effects_play_for_their_length_and_stop() {
        let mut r = Rumble::default();
        let quake = Effect {
            strong: u16::MAX,
            weak: u16::MAX / 4,
            length: 200,
            delay: 0,
        };
        r.upload(0, quake);
        assert_eq!(r.motors(0.), [0., 0.]);
        r.play(0, 1, 1.);
        let [left, right] = r.motors(1.1);
        assert_eq!(left, 1.);
        assert!((right - 0.25).abs() < 0.01);
        assert_eq!(r.motors(1.25), [0., 0.]);
        // Played twice, with a delay before each.
        r.upload(
            0,
            Effect {
                delay: 100,
                ..quake
            },
        );
        r.play(0, 2, 2.);
        assert_eq!(r.motors(2.05), [0., 0.]);
        assert!(r.motors(2.15)[0] > 0.);
        assert_eq!(r.motors(2.35), [0., 0.]);
        assert!(r.motors(2.45)[0] > 0.);
        assert_eq!(r.motors(2.65), [0., 0.]);
    }
    #[test]
    fn endless_effects_add_up_until_stopped_or_erased() {
        let mut r = Rumble::default();
        let half = |strong, weak| Effect {
            strong,
            weak,
            ..Default::default()
        };
        r.upload(1, half(u16::MAX / 2, 0));
        r.upload(2, half(u16::MAX / 2, u16::MAX / 2));
        r.play(1, 1, 0.);
        r.play(2, 1, 0.);
        let [left, right] = r.motors(30.);
        assert!(left > 0.99 && left <= 1.);
        assert!((right - 0.5).abs() < 0.01);
        // A replacement upload changes a playing effect in place.
        r.upload(2, half(0, 0));
        assert!((r.motors(31.)[0] - 0.5).abs() < 0.01);
        r.play(1, 0, 32.);
        assert_eq!(r.motors(32.), [0., 0.]);
        r.play(2, 1, 33.);
        r.erase(2);
        assert_eq!(r.motors(33.), [0., 0.]);
        // Unknown effects are ignored.
        r.play(9, 1, 34.);
        assert_eq!(r.motors(34.), [0., 0.])
    }
    #[test]
    fn each_motor_plays_on_its_own_hand() {
        assert_eq!(pulses([0., 0.]), [None, None]);
        let [left, right] = pulses([1., 0.3]);
        assert_eq!(left, Some([0., SLICE, HZ[0], 1.]));
        assert_eq!(right, Some([0., SLICE, HZ[1], 0.3]));
        assert_eq!(pulses([0.005, 2.])[1].unwrap()[3], 1.);
        assert!(pulses([0.005, 2.])[0].is_none());
    }
}
