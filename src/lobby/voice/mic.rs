//! What the microphone hears, on its way out: without the noise, about as loud
//! for everyone, and only while someone speaks.
use super::{PACKET, RATE, Third, loud, shown};
use crate::lobby::wire::{Said as Packet, VOICE};
use anyhow::Result;
use bytes::Bytes;
use nnnoiseless::DenoiseState;
use std::collections::VecDeque;

const BITRATE: i32 = 32_000;
/// The filter takes 10 ms at a time, as whole numbers of 16 bits.
const FRAME: usize = DenoiseState::FRAME_SIZE;
const FULL: f32 = 32768.;
/// This sure that it is a voice, for this many frames, and it is let out.
const SURE: f32 = 0.75;
const ONSET: usize = 3;
/// Speech goes on while it is this sure, and for this many frames after.
const LIKELY: f32 = 0.35;
const HOLD: usize = 40;
/// What came this many frames before is let out as well.
const LEAD: usize = 12;
/// How loud a voice is to be, how much louder it may be made, and how much of
/// the way there it gets each frame.
const LEVEL: f32 = 0.08;
const GAINS: [f32; 2] = [0.4, 10.];
const FOLLOW: f32 = 0.015;

pub struct Mic {
    filter: Box<DenoiseState<'static>>,
    encoder: opus::Encoder,
    /// Not yet enough for a frame.
    coming: Vec<f32>,
    /// Frames that wait for whether they are speech.
    lead: VecDeque<Vec<f32>>,
    /// Speech, not yet enough for a packet.
    speech: Vec<f32>,
    /// How many frames there were.
    time: u64,
    onset: usize,
    hold: usize,
    gain: f32,
    third: Third,
}
/// What there is to send.
#[derive(Default)]
pub struct Said {
    /// As `wire::Said` has it.
    pub packets: Vec<Bytes>,
    /// The same for whoever writes along, 16000 samples a second.
    pub text: Vec<f32>,
    /// How loud, while speaking.
    pub level: Option<f32>,
}
impl Mic {
    pub fn new() -> Result<Self> {
        let voip = opus::Application::Voip;
        let mut encoder = opus::Encoder::new(RATE, opus::Channels::Mono, voip)?;
        encoder.set_bitrate(opus::Bitrate::Bits(BITRATE))?;
        Ok(Self {
            filter: DenoiseState::new(),
            encoder,
            coming: vec![],
            lead: VecDeque::new(),
            speech: vec![],
            time: 0,
            onset: 0,
            hold: 0,
            gain: 1.,
            third: Third::default(),
        })
    }
    /// Nothing that was heard so far is to be said.
    pub fn forget(&mut self) {
        self.coming.clear();
        self.lead.clear();
        self.speech.clear();
        (self.onset, self.hold) = (0, 0)
    }
    pub fn hear(&mut self, samples: &[f32]) -> Said {
        self.coming.extend(samples);
        let mut said = Said::default();
        let whole = self.coming.len() / FRAME * FRAME;
        let coming: Vec<f32> = self.coming.drain(..whole).collect();
        for frame in coming.as_chunks::<FRAME>().0 {
            self.frame(frame, &mut said);
            while self.speech.len() >= PACKET {
                let packet: Vec<f32> = self.speech.drain(..PACKET).collect();
                self.send(&packet, &mut said)
            }
            if self.hold == 0 {
                // Half a packet of silence.
                self.speech.clear()
            }
        }
        said
    }
    fn send(&mut self, packet: &[f32], said: &mut Said) {
        said.level = Some(shown(loud(packet)));
        said.text.extend(self.third.pass(packet));
        // What was heard after it is what is left of the speech.
        let since = self.speech.len() / FRAME;
        let time = self.time - (since + PACKET / FRAME) as u64;
        match self.encoder.encode_vec_float(packet, VOICE) {
            Ok(bytes) => (said.packets).push(Packet::write(time, since / 2, &bytes).into()),
            Err(e) => eprintln!("lobby: the microphone: {e}"),
        }
    }
    fn frame(&mut self, frame: &[f32], said: &mut Said) {
        self.time += 1;
        let input: Vec<f32> = frame.iter().map(|v| v * FULL).collect();
        let mut clean = vec![0.; FRAME];
        let sure = self.filter.process_frame(&mut clean, &input);
        clean.iter_mut().for_each(|v| *v /= FULL);
        let level = loud(&clean);
        if sure > SURE && level > 1e-4 {
            let [least, most] = GAINS;
            let wanted = (LEVEL / level).clamp(least, most);
            self.gain += (wanted - self.gain) * FOLLOW
        }
        for v in &mut clean {
            // Bent rather than cut where it is too loud.
            *v = (*v * self.gain * 0.9).tanh()
        }
        if self.hold > 0 {
            self.hold = if sure > LIKELY { HOLD } else { self.hold - 1 };
            self.speech.extend(clean);
            if self.hold > 0 {
                said.level.get_or_insert(shown(level * self.gain));
            }
            return;
        }
        self.onset = if sure > SURE { self.onset + 1 } else { 0 };
        self.lead.push_back(clean);
        if self.lead.len() > LEAD {
            self.lead.pop_front();
        }
        if self.onset >= ONSET {
            (self.onset, self.hold) = (0, HOLD);
            self.speech.extend(self.lead.drain(..).flatten())
        }
    }
}
#[cfg(test)]
pub mod tests {
    use super::*;
    /// Something like a voice: a buzz through a mouth that moves, in words.
    pub fn voice(seconds: f32) -> Vec<f32> {
        use std::f32::consts::TAU;
        let mut ring = [[0f32; 2]; 3];
        let mut phase = 0f32;
        (0..(seconds * RATE as f32) as usize)
            .map(|i| {
                let t = i as f32 / RATE as f32;
                phase += (120. + 25. * (t * 2.3 * TAU).sin()) / RATE as f32;
                let click = if phase >= 1. {
                    phase -= 1.;
                    1.
                } else {
                    0.
                };
                let open = (
                    0.5 + 0.5 * (t * 1.7 * TAU).sin(),
                    0.5 + 0.5 * (t * 2.9 * TAU).cos(),
                );
                let tones = [300. + 500. * open.0, 900. + 1300. * open.1, 2500.];
                let mut v = 0.;
                for (ring, hz) in ring.iter_mut().zip(tones) {
                    let r = (-std::f32::consts::PI * 90. / RATE as f32).exp();
                    let out =
                        click + 2. * r * (TAU * hz / RATE as f32).cos() * ring[0] - r * r * ring[1];
                    *ring = [out, ring[0]];
                    v += out
                }
                let word = (t * 3.1 * TAU / 2.).sin().abs().powf(0.4);
                v * 0.012 * word
            })
            .collect()
    }
    #[test]
    fn it_speaks_only_when_spoken_to() -> Result<()> {
        let mut mic = Mic::new()?;
        let mut seed = 7u32;
        let mut noise = |len: usize| -> Vec<f32> {
            (0..len)
                .map(|_| {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    (seed as f32 / u32::MAX as f32 - 0.5) * 0.02
                })
                .collect()
        };
        let mut hear = |samples: Vec<f32>| {
            let mut all = (0, 0);
            for part in samples.chunks(441) {
                let said = mic.hear(part);
                all.0 += said.packets.len();
                all.1 += said.text.len();
                assert!(said.packets.iter().all(|p| p.len() < 400))
            }
            all
        };
        let quiet = hear(noise(RATE as usize * 2));
        assert_eq!(quiet.0, 0, "noise is not speech");
        let (packets, text) = hear(voice(3.));
        eprintln!("{packets} packets of a voice");
        assert!(packets > 100, "{packets}");
        assert_eq!(text, packets * PACKET / 3);
        // It stops a moment after they do.
        assert!(hear(noise(RATE as usize * 2)).0 < 30);
        assert_eq!(hear(noise(RATE as usize)).0, 0);
        Ok(())
    }
}
