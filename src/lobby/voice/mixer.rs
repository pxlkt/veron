//! Everyone else's voices, as both ears hear them.
use super::{
    RATE, Scene, Tap, Third, acoustics, loud, shown,
    space::{BLOCK, Block, Path, Placed, Reverb},
};
use crate::lobby::{due::Due, track::Track, wire};
use anyhow::{Context, Result};
use std::collections::HashMap;

const fn samples(ms: usize) -> usize {
    RATE as usize * ms / 1000
}
/// How long so many take, in microseconds.
const fn length(samples: usize) -> i64 {
    samples as i64 * 1_000_000 / RATE as i64
}
/// Someone whose microphone was off counts on from another time, which is then
/// off by more than this, in microseconds.
const ANEW: i64 = 300_000;
/// They are shown to speak this long after their last sound.
const AFTER: usize = samples(180);

struct Speaker {
    track: Track<1>,
    third: Third,
    /// When what they say is due, by when they said it.
    due: Option<Due>,
    /// How long nothing was heard of them.
    quiet: usize,
    level: f32,
    placed: Placed,
}
impl Speaker {
    fn new() -> Result<Self> {
        Ok(Self {
            track: Track::new()?,
            third: Third::default(),
            due: None,
            quiet: usize::MAX,
            level: 0.,
            placed: Placed::default(),
        })
    }
    /// This came at `now` and can be played `ahead` of that, in microseconds.
    /// Gives what they say.
    fn hear(&mut self, now: i64, ahead: i64, said: &wire::Said) -> Result<Vec<[f32; 1]>> {
        // They count only so far, and then again from the beginning.
        let about = self.due.as_ref().map_or(0, |due| due.stamp(now));
        let stamp = about + said.after(about);
        // What was held back until it was sure to be a voice has not been on
        // its way for longer.
        let there = now + ahead - said.held();
        let off = |due: &Due| (due.stamp(there) - stamp).abs() > ANEW;
        let due = self.due.take().filter(|due| !off(due));
        self.due.insert(due.unwrap_or_default()).came(there, stamp);
        self.track.hear(stamp, said.opus)
    }
    /// What they say at `now`.
    fn next(&mut self, now: i64) -> Option<Block> {
        let mut block = [[0.]; BLOCK];
        let plays =
            (self.due.as_ref()).is_some_and(|due| self.track.play(due.stamp(now), &mut block));
        if !plays {
            self.quiet = self.quiet.saturating_add(BLOCK);
            return None;
        }
        let block = block.map(|[v]| v);
        self.quiet = 0;
        self.level = shown(loud(&block)).max(self.level * 0.94);
        Some(block)
    }
}
#[derive(Default)]
pub struct Mixer {
    speakers: HashMap<u16, Speaker>,
    pub scene: Scene,
    pub tap: Option<Tap>,
    /// The place there is, and the one before it while it dies away.
    reverb: Option<Reverb>,
    old: Option<(Reverb, usize)>,
    place: Option<&'static str>,
    /// Made, and not yet played.
    made: Vec<[f32; 2]>,
    /// This much is played at once, and what is played is there that much
    /// before, in samples.
    at_once: usize,
    ahead: usize,
    /// For how long nobody has spoken.
    still: usize,
}
impl Mixer {
    /// All times are in microseconds, by any clock.
    pub fn hear(&mut self, now: i64, id: u16, said: &[u8]) -> Result<()> {
        let said = wire::Said::read(said).context("nothing is said")?;
        let speaker = match self.speakers.entry(id) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(Speaker::new()?),
        };
        let heard = speaker.hear(now, length(self.ahead), &said)?;
        if let Some(tap) = &self.tap {
            tap(id, &speaker.third.pass(heard.as_flattened()))
        }
        Ok(())
    }
    /// Everyone is here now. Who is not has left, once they have been heard.
    pub fn stand(&mut self, scene: Scene) {
        if scene.place != self.place {
            self.place = scene.place;
            let next = scene.place.and_then(acoustics::of).map(Reverb::new);
            self.old = std::mem::replace(&mut self.reverb, next).map(|old| {
                let left = old.blocks();
                (old, left)
            })
        }
        self.scene = scene
    }
    /// Who is speaking, and how loud.
    pub fn levels(&self) -> impl Iterator<Item = (u16, f32)> {
        (self.speakers.iter())
            .filter(|(_, s)| s.quiet < AFTER)
            .map(|(id, s)| (*id, s.level))
    }
    pub fn play(&mut self, now: i64, out: &mut [[f32; 2]]) {
        while self.made.len() < out.len() {
            self.make(now + length(self.made.len()))
        }
        if std::mem::replace(&mut self.at_once, out.len()) != out.len() {
            self.ahead = 0
        }
        self.ahead = self.ahead.max(self.made.len());
        let count = out.len();
        for (to, v) in out.iter_mut().zip(self.made.drain(..count)) {
            *to = v
        }
    }
    fn make(&mut self, now: i64) {
        let (mut ears, mut walls) = ([[0.; BLOCK]; 2], [0.; BLOCK]);
        for (id, speaker) in &mut self.speakers {
            let Some(mut voice) = speaker.next(now) else {
                continue;
            };
            if let Some((_, volume)) = self.scene.volumes.iter().find(|v| v.0 == *id) {
                voice.iter_mut().for_each(|v| *v *= volume)
            }
            let from = self.scene.speakers.iter().find(|s| s.0 == *id);
            let path = match (from, self.scene.listener) {
                (Some((_, from)), Some(to)) => Path::between(*from, to),
                _ => Path::plain(),
            };
            speaker.placed.add(&voice, path, &mut ears, &mut walls);
            self.still = 0
        }
        self.speakers
            .retain(|_, s| s.quiet < samples(30_000) || s.track.waits());
        self.still = self.still.saturating_add(1);
        // Once it has died away there is nothing to work out.
        if let Some(reverb) = &mut self.reverb
            && self.still <= reverb.blocks() + 1
        {
            reverb.add(&walls, &mut ears)
        }
        if let Some((old, left)) = &mut self.old {
            old.add(&[0.; BLOCK], &mut ears);
            *left -= 1;
            if *left == 0 {
                self.old = None
            }
        }
        let [left, right] = ears;
        self.made.extend(left.into_iter().zip(right).map(|(l, r)| {
            // Several at once may be more than there is room for.
            [l, r].map(|v| {
                if v.abs() < 0.6 {
                    v
                } else {
                    v.signum() * (0.6 + 0.4 * ((v.abs() - 0.6) / 0.4).tanh())
                }
            })
        }))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::lobby::voice::PACKET;
    use crate::{geom::Pose, lobby::voice::mic::tests::voice};
    use std::sync::{Arc, Mutex};
    /// Each with when it was said, in microseconds, as `wire::Said`.
    fn packets(samples: &[f32]) -> Vec<(i64, Vec<u8>)> {
        let voip = opus::Application::Voip;
        let mut encoder = opus::Encoder::new(RATE, opus::Channels::Mono, voip).unwrap();
        (samples.as_chunks::<PACKET>().0.iter().enumerate())
            .map(|(i, v)| {
                let opus = encoder.encode_vec_float(v, 400).unwrap();
                let said = wire::Said::write(i as u64 * 2, 0, &opus);
                (i as i64 * 20_000, said)
            })
            .collect()
    }
    /// What is heard of packets that come at these times, over so long.
    fn run(mixer: &mut Mixer, coming: Vec<(i64, Vec<u8>)>, ms: i64) -> Vec<[f32; 2]> {
        let mut coming = coming.into_iter().peekable();
        let mut out = vec![];
        for now in (0..ms).step_by(10).map(|ms| ms * 1000) {
            while let Some((_, said)) = coming.next_if(|v| v.0 <= now) {
                mixer.hear(now, 3, &said).unwrap()
            }
            let mut part = [[0.; 2]; samples(10)];
            mixer.play(now, &mut part);
            out.extend(part)
        }
        out
    }
    /// How much later one is than the other, in milliseconds, there.
    fn behind(said: &[f32], heard: &[[f32; 2]], [from, to]: [usize; 2]) -> f32 {
        let heard: Vec<f32> = heard[samples(from)..samples(to)]
            .iter()
            .map(|v| v[0])
            .collect();
        let alike = |by: usize| -> f32 {
            let said = &said[samples(from) - by..];
            heard.iter().zip(said).map(|(a, b)| a * b).sum()
        };
        let best = (0..samples(from.min(300))).max_by(|a, b| alike(*a).total_cmp(&alike(*b)));
        best.unwrap() as f32 / samples(1) as f32
    }
    #[test]
    fn someone_on_the_left_is_heard_there_and_the_room_after_them() -> Result<()> {
        let mut mixer = Mixer::default();
        let heard = Arc::new(Mutex::new(0));
        let count = heard.clone();
        mixer.tap = Some(Arc::new(move |id, v| {
            assert_eq!(id, 3);
            *count.lock().unwrap() += v.len()
        }));
        let left = Pose::aimed([-1., 0., 0.], std::f32::consts::FRAC_PI_2, 0.);
        mixer.stand(Scene {
            listener: Some(Pose::aimed([0.; 3], 0., 0.)),
            speakers: vec![(3, left)],
            place: Some("Cinema"),
            ..Scene::default()
        });
        let spoken = packets(&voice(1.));
        let count = spoken.len();
        let out = run(&mut mixer, spoken, 3000);
        assert_eq!(*heard.lock().unwrap(), count * PACKET / 3);
        let side = |i: usize, from: usize, to: usize| {
            let v: Vec<f32> = out[samples(from)..samples(to)]
                .iter()
                .map(|v| v[i])
                .collect();
            loud(&v)
        };
        assert!(side(0, 100, 900) > side(1, 100, 900) * 1.25);
        // The room goes on, and dies away.
        let after = [
            side(0, 1100, 1200),
            side(0, 1450, 1550),
            side(0, 2700, 2900),
        ];
        eprintln!("{after:?}");
        assert!(after[0] > 1e-4 && after[1] < after[0] / 2. && after[2] < 1e-5);
        assert_eq!(mixer.levels().count(), 0);
        Ok(())
    }
    #[test]
    fn everyone_is_as_loud_as_they_were_set() -> Result<()> {
        let loudness = |volume: f32| -> Result<f32> {
            let mut mixer = Mixer::default();
            mixer.stand(Scene {
                volumes: vec![(3, volume), (4, 0.)],
                ..Scene::default()
            });
            let mut out = vec![];
            for (now, said) in packets(&voice(0.6)) {
                mixer.hear(now, 3, &said)?;
                let mut part = [[0.; 2]; PACKET];
                mixer.play(now, &mut part);
                out.extend(part.map(|v| v[0]))
            }
            // Who is not heard here still speaks.
            assert_eq!(mixer.levels().count(), 1);
            Ok(loud(&out))
        };
        let plain = loudness(1.)?;
        assert_eq!(loudness(0.)?, 0.);
        assert!((loudness(0.5)? / plain - 0.5).abs() < 0.05);
        Ok(())
    }
    #[test]
    fn someone_is_heard_as_soon_as_the_connection_lets_them() {
        let said = voice(12.);
        // The first 120 ms come at once, as they do from a microphone, and
        // then each takes 30 ms, or 60 now and then.
        let coming: Vec<_> = (packets(&said).into_iter().enumerate())
            .map(|(i, (at, mut said))| {
                let held = 5usize.saturating_sub(i);
                said[1] |= (held as u8) << 4;
                let took = if i % 40 == 39 && i > 200 {
                    60_000
                } else {
                    30_000
                };
                (at + 20_000 + took + held as i64 * 20_000, said)
            })
            .collect();
        let mut mixer = Mixer::default();
        let out = run(&mut mixer, coming, 12_000);
        let behind = |at: usize| behind(&said, &out, [at, at + 400]);
        let all = [600, 2000, 3500, 7000, 11_000].map(behind);
        eprintln!("{all:?} ms behind");
        // 20 for the packet, 6 or 7 for Opus, 10 for what is played at once.
        assert!(all[..3].iter().all(|v| (60. ..90.).contains(v)), "{all:?}");
        assert!(all[3..].iter().all(|v| (90. ..120.).contains(v)), "{all:?}")
    }
    #[test]
    fn nobody_can_make_it_fall_over() {
        let mut mixer = Mixer::default();
        for (_, said) in packets(&voice(3.)) {
            mixer.hear(0, 1, &said).unwrap()
        }
        mixer.play(0, &mut [[0.; 2]; 480]);
        for said in [&[][..], &[1], &[255; 5], &[0, 0, 0], &[255, 15, 0, 9]] {
            let _ = mixer.hear(1_000_000, 2, said);
            mixer.play(1_000_000, &mut [[0.; 2]; 480])
        }
    }
}
