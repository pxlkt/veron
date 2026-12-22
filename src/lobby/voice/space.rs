//! Voices where whoever speaks is: which ear hears one first and louder, how
//! dull it is from behind or turned away, how far it is, and what the place
//! makes of it.
use super::{
    EAR, RATE, SOUND,
    acoustics::{Acoustics, Low},
};
use crate::geom::{Matrix, Pose, dot};
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex};
use std::{f32::consts::PI, sync::Arc};

/// Sound is made this many samples at a time.
pub const BLOCK: usize = 256;
pub type Block = [f32; BLOCK];
/// As far as an ear can be behind the other, in samples, with room to spare.
const LAG: usize = 64;
/// Each meter further away takes this much off a voice.
const FADE: f32 = 0.6;
/// A voice from right beside the ear is no louder than this.
const LOUDEST: f32 = 1.25;

/// How one ear hears a voice.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Way {
    /// In samples.
    late: f32,
    gain: f32,
    /// What the head does to high tones: 2 toward the voice, near 0 behind it.
    bright: f32,
}
/// How a voice reaches a listener.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Path {
    ears: [Way; 2],
    /// 0 is clear, 1 has nothing high left.
    dull: f32,
    /// How much of it goes to the walls.
    room: f32,
}
impl Path {
    /// From someone whose head is at `from` to one at `to`.
    pub fn between(from: Matrix, to: Matrix) -> Self {
        let v = Pose(Pose(from).within(to)).origin();
        let away = dot(v, v).sqrt();
        let toward = v.map(|v| v / away.max(1e-3));
        // Heard from within the head, it comes from everywhere.
        let sure = (away / 0.25).min(1.);
        let gain = (1. / (1. + FADE * (away - 1.).max(-0.5))).min(LOUDEST);
        // Which way they face, seen from the listener.
        let facing = Pose(Pose(to).within(from)).origin();
        let turned = (1. + facing[2] / away.max(1e-3)) / 2. * sure;
        let behind = toward[2].max(0.) * sure;
        let ears = [-1., 1.].map(|side: f32| {
            let across = (side * toward[0] * sure).clamp(-1., 1.);
            // Straight to the near ear, and round the head to the far one.
            let angle = across.acos();
            let way = if angle < PI / 2. {
                -angle.cos()
            } else {
                angle - PI / 2.
            };
            Way {
                late: (1. + way) * EAR / SOUND * RATE as f32,
                gain: gain * (1. + 0.22 * across) * (1. - 0.25 * turned),
                bright: 1.05 + 0.95 * (angle / (PI * 5. / 6.) * PI).cos(),
            }
        });
        Self {
            ears,
            dull: (0.6 * turned + 0.3 * behind + 0.012 * away).min(0.85),
            // The walls answer less to who is far off too, or all one would
            // hear of them is the room.
            room: 1. / (1. + 0.35 * (away - 1.).max(0.)),
        }
    }
    /// Someone who is nowhere speaks from a meter ahead.
    pub fn plain() -> Self {
        let away = [[-1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., -1., -1.]];
        Self::between(away, Pose::aimed([0.; 3], 0., 0.))
    }
}
/// What the head does to a sound on its way to one ear (Brown and Duda).
#[derive(Clone, Copy, Default)]
struct Shadow {
    input: f32,
    output: f32,
}
impl Shadow {
    fn pass(&mut self, v: f32, bright: f32) -> f32 {
        const EDGE: f32 = 2. * SOUND / EAR;
        const TWICE: f32 = 2. * RATE as f32;
        let out = ((EDGE + bright * TWICE) * v
            + (EDGE - bright * TWICE) * self.input
            + (TWICE - EDGE) * self.output)
            / (TWICE + EDGE);
        (self.input, self.output) = (v, out);
        out
    }
}
/// One voice on its way to both ears.
pub struct Placed {
    past: [f32; LAG],
    at: usize,
    muffle: Low,
    shadows: [Shadow; 2],
    was: Option<Path>,
}
impl Default for Placed {
    fn default() -> Self {
        Self {
            past: [0.; LAG],
            at: 0,
            muffle: Low::at(1800.),
            shadows: Default::default(),
            was: None,
        }
    }
}
impl Placed {
    /// Add `voice` to what each ear and the walls hear, `path` being where it
    /// is by the end.
    pub fn add(&mut self, voice: &Block, path: Path, ears: &mut [Block; 2], walls: &mut Block) {
        let was = self.was.replace(path).unwrap_or(path);
        for (i, v) in voice.iter().enumerate() {
            let k = (i + 1) as f32 / BLOCK as f32;
            let mix = |from: f32, to: f32| from + (to - from) * k;
            walls[i] += v * mix(was.room, path.room);
            let dull = mix(was.dull, path.dull);
            let clear = v + (self.muffle.pass(*v) - v) * dull;
            self.past[self.at] = clear;
            for (ear, out) in ears.iter_mut().enumerate() {
                let (from, to) = (was.ears[ear], path.ears[ear]);
                let late = mix(from.late, to.late).clamp(0., LAG as f32 - 2.);
                let (whole, part) = (late as usize, late.fract());
                let past = |by: usize| self.past[(self.at + LAG - by) % LAG];
                let heard = past(whole) * (1. - part) + past(whole + 1) * part;
                let bright = mix(from.bright, to.bright);
                out[i] += self.shadows[ear].pass(heard, bright) * mix(from.gain, to.gain)
            }
            self.at = (self.at + 1) % LAG
        }
    }
}
type Spectrum = Vec<Complex<f32>>;
/// What the place makes of all voices together: each part of its answer, as
/// long as a block, is laid over the block that far back.
pub struct Reverb {
    forward: Arc<dyn RealToComplex<f32>>,
    back: Arc<dyn ComplexToReal<f32>>,
    parts: [Vec<Spectrum>; 2],
    past: Vec<Spectrum>,
    at: usize,
    before: Block,
}
impl Reverb {
    pub fn new(place: &Acoustics) -> Self {
        let mut planner = RealFftPlanner::new();
        let (forward, back) = (
            planner.plan_fft_forward(2 * BLOCK),
            planner.plan_fft_inverse(2 * BLOCK),
        );
        let parts = place.answer().map(|answer| {
            answer
                .chunks(BLOCK)
                .map(|part| {
                    let mut padded = vec![0.; 2 * BLOCK];
                    // The way back is not divided by its length.
                    for (to, v) in padded.iter_mut().zip(part) {
                        *to = v / (2 * BLOCK) as f32
                    }
                    let mut out = forward.make_output_vec();
                    forward.process(&mut padded, &mut out).expect("its size");
                    out
                })
                .collect::<Vec<_>>()
        });
        Self {
            past: vec![forward.make_output_vec(); parts[0].len()],
            forward,
            back,
            parts,
            at: 0,
            before: [0.; BLOCK],
        }
    }
    /// How many blocks it goes on for.
    pub fn blocks(&self) -> usize {
        self.past.len()
    }
    pub fn add(&mut self, walls: &Block, ears: &mut [Block; 2]) {
        let mut both = [&self.before[..], walls].concat();
        self.before = *walls;
        let count = self.past.len();
        self.at = (self.at + 1) % count;
        self.forward
            .process(&mut both, &mut self.past[self.at])
            .expect("its size");
        for (parts, out) in self.parts.iter().zip(ears) {
            let mut sum = self.forward.make_output_vec();
            for (i, part) in parts.iter().enumerate() {
                let past = &self.past[(self.at + count - i) % count];
                for ((sum, a), b) in sum.iter_mut().zip(part).zip(past) {
                    *sum += a * b
                }
            }
            // There is nothing imaginary at either end.
            (sum[0].im, sum[BLOCK].im) = (0., 0.);
            self.back.process(&mut sum, &mut both).expect("its size");
            for (out, v) in out.iter_mut().zip(&both[BLOCK..]) {
                *out += v
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::lobby::voice::acoustics;
    /// A second of noise from there, for someone at the middle looking ahead.
    fn heard(from: Matrix) -> [Vec<f32>; 2] {
        let path = Path::between(from, Pose::aimed([0.; 3], 0., 0.));
        let (mut placed, mut out) = (Placed::default(), [vec![], vec![]]);
        let mut seed = 1u32;
        for _ in 0..RATE as usize / BLOCK {
            let voice = std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                seed as f32 / u32::MAX as f32 - 0.5
            });
            let mut ears = [[0.; BLOCK]; 2];
            placed.add(&voice, path, &mut ears, &mut [0.; BLOCK]);
            for (out, ear) in out.iter_mut().zip(ears) {
                out.extend(ear)
            }
        }
        out
    }
    fn loud(v: &[f32]) -> f32 {
        (v.iter().map(|v| v * v).sum::<f32>() / v.len() as f32).sqrt()
    }
    /// How many samples the right ear is behind the left.
    fn behind([left, right]: &[Vec<f32>; 2]) -> i32 {
        let alike = |by: i32| -> f32 {
            (100..20000)
                .map(|i| left[i] * right[(i as i32 + by) as usize])
                .sum()
        };
        (-50..50)
            .max_by(|a, b| alike(*a).total_cmp(&alike(*b)))
            .unwrap()
    }
    #[test]
    fn a_voice_comes_from_where_it_is() {
        // Turned to the listener, from each side.
        let at = |x: f32, z: f32| Pose::aimed([x, 0., z], (-x).atan2(z), 0.);
        let [left, right, ahead, back] =
            [at(-1., 0.), at(1., 0.), at(0., -1.), at(0., 1.)].map(heard);
        assert!(loud(&left[0]) > loud(&left[1]) * 1.6);
        assert!(loud(&right[1]) > loud(&right[0]) * 1.6);
        assert!((loud(&ahead[0]) / loud(&ahead[1]) - 1.).abs() < 0.01);
        assert!((25..40).contains(&behind(&left)), "{}", behind(&left));
        assert!((-40..-25).contains(&behind(&right)));
        assert!(behind(&ahead).abs() <= 1);
        // Duller from behind, and when they face away.
        assert!(loud(&back[0]) < loud(&ahead[0]) * 0.95);
        let away = heard(Pose::aimed([0., 0., -1.], 0., 0.));
        assert!(loud(&away[0]) < loud(&ahead[0]) * 0.75);
        // And fainter from far away.
        let far = heard(at(0., -5.));
        let ratio = loud(&far[0]) / loud(&ahead[0]);
        assert!((0.2..0.4).contains(&ratio), "{ratio}")
    }
    #[test]
    fn it_never_jumps() {
        let mut placed = Placed::default();
        let (mut last, mut most) = (0f32, 0f32);
        for block in 0..400 {
            let voice = std::array::from_fn(|i| {
                ((block * BLOCK + i) as f32 * 220. * std::f32::consts::TAU / RATE as f32).sin()
            });
            // Round the head every second, and through it.
            let turn = block as f32 / 30.;
            let from = Pose::aimed([turn.sin(), 0., turn.cos() * 0.5], turn, 0.);
            let path = Path::between(from, Pose::aimed([0.; 3], 0., 0.));
            let mut ears = [[0.; BLOCK]; 2];
            placed.add(&voice, path, &mut ears, &mut [0.; BLOCK]);
            for v in ears[0] {
                assert!(v.is_finite());
                if block > 0 {
                    most = most.max((v - last).abs())
                }
                last = v
            }
        }
        assert!(most < 0.12, "{most}")
    }
    #[test]
    fn a_clap_gets_the_places_answer() {
        let place = acoustics::of("Living").unwrap();
        let (mut reverb, mut out) = (Reverb::new(place), [vec![], vec![]]);
        for i in 0..reverb.blocks() {
            let mut walls = [0.; BLOCK];
            if i == 0 {
                walls[7] = 1.
            }
            let mut ears = [[0.; BLOCK]; 2];
            reverb.add(&walls, &mut ears);
            for (out, ear) in out.iter_mut().zip(ears) {
                out.extend(ear)
            }
        }
        for (out, answer) in out.iter().zip(place.answer()) {
            for (a, b) in out[7..].iter().zip(&answer) {
                assert!((a - b).abs() < 1e-4, "{a} {b}")
            }
        }
    }
}
