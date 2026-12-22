//! Everyone else's voices, as both ears hear them.
use super::{
    PACKET, RATE, Scene, Tap, Third, acoustics, loud, shown,
    space::{BLOCK, Block, Path, Placed, Reverb},
};
use anyhow::Result;
use std::collections::{HashMap, VecDeque};

const fn samples(ms: usize) -> usize {
    RATE as usize * ms / 1000
}
/// So much of what someone says is there before it is played, or this long
/// after its beginning came, so that what comes late is still on time.
const READY: usize = samples(100);
const PATIENCE: usize = samples(140);
/// More than this never waits: what is too much of it is left out.
const FULL: usize = samples(500);
/// The last bit of what someone says fades, should more be late.
const TAIL: usize = 96;
/// They are shown to speak this long after their last sound.
const AFTER: usize = samples(180);

struct Speaker {
    decoder: opus::Decoder,
    third: Third,
    waiting: VecDeque<f32>,
    /// How long the first of it has waited, until it is played.
    waited: usize,
    playing: bool,
    /// How long nothing was heard of them.
    quiet: usize,
    level: f32,
    placed: Placed,
}
impl Speaker {
    fn new() -> Result<Self> {
        Ok(Self {
            decoder: opus::Decoder::new(RATE, opus::Channels::Mono)?,
            third: Third::default(),
            waiting: VecDeque::new(),
            waited: 0,
            playing: false,
            quiet: usize::MAX,
            level: 0.,
            placed: Placed::default(),
        })
    }
    /// The next of what they say.
    fn next(&mut self) -> Option<Block> {
        if !self.playing && !self.waiting.is_empty() {
            self.waited += BLOCK;
            self.playing = self.waiting.len() >= READY || self.waited >= PATIENCE
        }
        if !self.playing {
            self.quiet = self.quiet.saturating_add(BLOCK);
            return None;
        }
        let there = self.waiting.len().min(BLOCK);
        let mut block = [0.; BLOCK];
        for (to, v) in block.iter_mut().zip(self.waiting.drain(..there)) {
            *to = v
        }
        if there < BLOCK || self.waiting.is_empty() {
            // They have paused, or the rest is late.
            (self.playing, self.waited) = (false, 0);
            let fade = there.min(TAIL);
            for i in 0..fade {
                block[there - 1 - i] *= i as f32 / fade as f32
            }
        }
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
    /// For how long nobody has spoken.
    still: usize,
}
impl Mixer {
    pub fn hear(&mut self, id: u16, opus: &[u8]) -> Result<()> {
        let speaker = match self.speakers.entry(id) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => e.insert(Speaker::new()?),
        };
        let mut samples = [0.; PACKET];
        let count = speaker.decoder.decode_float(opus, &mut samples, false)?;
        let samples = &samples[..count];
        if let Some(tap) = &self.tap {
            tap(id, &speaker.third.pass(samples))
        }
        speaker.waiting.extend(samples);
        if speaker.waiting.len() > FULL {
            let over = speaker.waiting.len() - READY;
            speaker.waiting.drain(..over);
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
    pub fn play(&mut self, out: &mut [[f32; 2]]) {
        while self.made.len() < out.len() {
            self.make()
        }
        let count = out.len();
        for (to, v) in out.iter_mut().zip(self.made.drain(..count)) {
            *to = v
        }
    }
    fn make(&mut self) {
        let (mut ears, mut walls) = ([[0.; BLOCK]; 2], [0.; BLOCK]);
        for (id, speaker) in &mut self.speakers {
            let Some(mut voice) = speaker.next() else {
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
            .retain(|_, s| s.quiet < samples(30_000) || !s.waiting.is_empty());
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
    use crate::{geom::Pose, lobby::voice::mic::tests::voice};
    use std::sync::{Arc, Mutex};
    fn packets(samples: &[f32]) -> Vec<Vec<u8>> {
        let voip = opus::Application::Voip;
        let mut encoder = opus::Encoder::new(RATE, opus::Channels::Mono, voip).unwrap();
        (samples.as_chunks::<PACKET>().0.iter())
            .map(|v| encoder.encode_vec_float(v, 400).unwrap())
            .collect()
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
        let mut out = vec![];
        let mut speaking = vec![];
        for packet in spoken.iter().map(Some).chain(vec![None; 100]) {
            if let Some(packet) = packet {
                mixer.hear(3, packet)?
            }
            let mut part = [[0.; 2]; PACKET];
            mixer.play(&mut part);
            out.extend(part);
            speaking.push(mixer.levels().count())
        }
        assert_eq!(*heard.lock().unwrap(), count * PACKET / 3);
        let side = |i: usize, from: usize, to: usize| {
            let v: Vec<f32> = out[samples(from)..samples(to)]
                .iter()
                .map(|v| v[i])
                .collect();
            loud(&v)
        };
        // Not before enough of it is there.
        assert_eq!(side(0, 0, 60), 0.);
        assert!(side(0, 200, 1000) > side(1, 200, 1000) * 1.25);
        // The room goes on, and dies away.
        let after = [
            side(0, 1150, 1250),
            side(0, 1500, 1600),
            side(0, 2700, 2900),
        ];
        eprintln!("{after:?}");
        assert!(after[0] > 1e-4 && after[1] < after[0] / 2. && after[2] < 1e-5);
        assert!(speaking[20] == 1 && speaking[90] == 0);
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
            for packet in packets(&voice(0.6)) {
                mixer.hear(3, &packet)?;
                let mut part = [[0.; 2]; PACKET];
                mixer.play(&mut part);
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
    fn what_piles_up_is_left_out() -> Result<()> {
        let mut mixer = Mixer::default();
        for packet in packets(&voice(3.)) {
            mixer.hear(1, &packet)?
        }
        assert!(mixer.speakers[&1].waiting.len() <= FULL);
        // Nobody can make it fall over.
        assert!(mixer.hear(2, &[]).is_ok() || mixer.hear(2, &[255; 3]).is_err());
        Ok(())
    }
}
