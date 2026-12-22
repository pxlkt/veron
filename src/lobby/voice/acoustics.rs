//! How each place sounds: what a clap in it leaves behind, for each ear. The
//! first reflections come from its walls, one by one, and what follows them
//! is noise that dies away as fast as the place lets it. Browsers get the same
//! from the host, as a WAV file.
use super::{EAR, RATE, SOUND};
use crate::{
    environment::{Environment, World},
    lobby::wire::Room,
};

pub struct Acoustics {
    /// What it is called in the address browsers find it at.
    pub name: &'static str,
    /// From wall to wall, floor to ceiling and front to back, in meters, and
    /// where in that one listens from.
    size: [f32; 3],
    ears: [f32; 3],
    /// How much of a sound comes back from the walls beside, below and above,
    /// and before and behind.
    walls: [[f32; 2]; 3],
    /// How long low, middle and high tones take to die away by 60 dB.
    times: [f32; 3],
    /// How loud it all is, for a voice that is as loud as 1 from a meter.
    wet: f32,
    /// A single one from far away: how long it takes, and how loud it is.
    echo: Option<(f32, f32)>,
}
const PLACES: [Acoustics; 10] = [
    // Large, with a carpet, curtains and a hundred soft seats.
    Acoustics {
        name: "Cinema",
        size: [10.4, 5.6, 10.4],
        ears: [5.2, 2., 6.2],
        walls: [[0.55, 0.55], [0.2, 0.6], [0.35, 0.5]],
        times: [1., 0.7, 0.42],
        wet: 0.34,
        echo: None,
    },
    // Open air: the wood below, the glass behind, and the city.
    Acoustics {
        name: "Deck",
        size: [14., 60., 9.],
        ears: [7., 1.2, 5.],
        walls: [[0.05, 0.05], [0.6, 0.], [0.1, 0.75]],
        times: [0.35, 0.25, 0.15],
        wet: 0.13,
        echo: None,
    },
    Acoustics {
        name: "Living",
        size: [9., 3., 7.],
        ears: [5., 1.2, 3.6],
        walls: [[0.7, 0.8], [0.4, 0.75], [0.8, 0.6]],
        times: [0.65, 0.52, 0.38],
        wet: 0.3,
        echo: None,
    },
    // Small, and mostly bed.
    Acoustics {
        name: "Bedroom",
        size: [5., 2.9, 7.],
        ears: [2.5, 1.1, 4.],
        walls: [[0.6, 0.5], [0.25, 0.65], [0.55, 0.5]],
        times: [0.4, 0.3, 0.2],
        wet: 0.2,
        echo: None,
    },
    // Open water around, slats behind, and mountains that answer late.
    Acoustics {
        name: "Lake",
        size: [90., 80., 90.],
        ears: [45., 1.2, 84.],
        walls: [[0., 0.], [0.7, 0.], [0., 0.3]],
        times: [1.1, 0.8, 0.35],
        wet: 0.11,
        echo: Some((0.94, 0.07)),
    },
    // Nowhere there is, so it may be as large as it looks.
    Acoustics {
        name: "Sclimmer",
        size: [24., 14., 30.],
        ears: [12., 5., 16.],
        walls: [[0.5, 0.5], [0.5, 0.5], [0.5, 0.5]],
        times: [2.2, 1.9, 1.1],
        wet: 0.32,
        echo: None,
    },
    // Deep water swallows what is high.
    Acoustics {
        name: "Undertow",
        size: [30., 20., 30.],
        ears: [15., 6., 15.],
        walls: [[0.4, 0.4], [0.7, 0.5], [0.4, 0.4]],
        times: [2.6, 1.1, 0.25],
        wet: 0.45,
        echo: None,
    },
    // A planetarium's dome.
    Acoustics {
        name: "Orrery",
        size: [26., 16., 26.],
        ears: [13., 2., 15.],
        walls: [[0.75, 0.75], [0.5, 0.85], [0.75, 0.75]],
        times: [2.8, 2.4, 1.4],
        wet: 0.34,
        echo: None,
    },
    // A lake at night, and hills on its far side.
    Acoustics {
        name: "Lanterns",
        size: [80., 80., 80.],
        ears: [40., 1.4, 40.],
        walls: [[0., 0.], [0.85, 0.], [0., 0.]],
        times: [0.9, 0.7, 0.3],
        wet: 0.12,
        echo: Some((0.52, 0.09)),
    },
    // As good as nowhere.
    Acoustics {
        name: "Black",
        size: [4., 3., 4.],
        ears: [2., 1.2, 2.],
        walls: [[0.2, 0.2], [0.2, 0.2], [0.2, 0.2]],
        times: [0.2, 0.15, 0.1],
        wet: 0.06,
        echo: None,
    },
];
/// The place's name, for ears in this part of the room. The real world has a
/// sound of its own already.
pub fn name(room: &Room, part: usize) -> Option<&'static str> {
    match (room.world, room.environment) {
        (Some(World::Cinema), _) => Some("Cinema"),
        (Some(World::Penthouse), _) => Some(["Deck", "Living", "Bedroom"][part]),
        (Some(World::Lake), _) => Some("Lake"),
        (None, Environment::Passthrough) => None,
        (None, e) => Some(e.name()),
    }
}
pub fn of(name: &str) -> Option<&'static Acoustics> {
    PLACES.iter().find(|p| p.name == name)
}
/// Reflections of up to this many walls are told apart, and for this long.
const BOUNCES: i32 = 2;
const EARLY: f32 = 0.08;
/// A voice is this far away on its way to the walls.
const AWAY: f32 = 1.4;
/// Low, middle and high tones meet at these.
const BANDS: [f32; 2] = [450., 3200.];

/// Plain noise, the same each time.
struct Noise(u64);
impl Noise {
    fn next(&mut self) -> f32 {
        // xorshift, twelve of which come close to a bell curve.
        let mut one = || {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 40) as f32 / (1 << 24) as f32
        };
        (0..12).map(|_| one()).sum::<f32>() - 6.
    }
}
/// What is left of a sound below `hz`, sample by sample.
#[derive(Clone, Copy, Default)]
pub struct Low {
    keep: f32,
    pub now: f32,
}
impl Low {
    pub fn at(hz: f32) -> Self {
        Self {
            keep: (-std::f32::consts::TAU * hz / RATE as f32).exp(),
            now: 0.,
        }
    }
    pub fn pass(&mut self, v: f32) -> f32 {
        self.now = v + (self.now - v) * self.keep;
        self.now
    }
}
impl Acoustics {
    /// What each ear hears of a clap of 1 a meter away, after the clap.
    pub fn answer(&self) -> [Vec<f32>; 2] {
        let longest = self.times.into_iter().fold(0.15, f32::max);
        let far = self.echo.map_or(0., |(after, _)| after + 0.4);
        let len = (longest.max(far) * RATE as f32) as usize;
        let mut out = [vec![0.; len], vec![0.; len]];
        self.reflect(&mut out);
        self.linger(&mut out);
        // As loud in every place as it says, whatever made it up.
        let energy = out.iter().flatten().map(|v| v * v).sum::<f32>() / 2.;
        let gain = self.wet / energy.sqrt().max(1e-9);
        for v in out.iter_mut().flatten() {
            *v *= gain
        }
        out
    }
    /// One by one, as if from behind each wall.
    fn reflect(&self, out: &mut [Vec<f32>; 2]) {
        let around = |axis: usize| {
            let (size, at) = (self.size[axis], self.ears[axis]);
            let [near, far] = self.walls[axis];
            (-BOUNCES..=BOUNCES).map(move |n| {
                // Mirrored an odd number of times, it is on its other side.
                let place = if n % 2 == 0 {
                    n as f32 * size
                } else {
                    (n + 1) as f32 * size - 2. * at
                };
                let (a, b) = (n.unsigned_abs() / 2, n.unsigned_abs().div_ceil(2));
                let (nears, fars) = if n < 0 { (b, a) } else { (a, b) };
                (
                    n.abs(),
                    place,
                    near.powi(nears as i32) * far.powi(fars as i32),
                )
            })
        };
        for (i, x, a) in around(0) {
            for (j, y, b) in around(1) {
                for (k, z, c) in around(2) {
                    if i + j + k == 0 || i + j + k > BOUNCES {
                        continue;
                    }
                    let z = z - AWAY;
                    let way = (x * x + y * y + z * z).sqrt().max(0.3);
                    for (side, out) in [-1., 1.].into_iter().zip(out.iter_mut()) {
                        // The ear on the other side hears it later and less.
                        let toward = side * x / way;
                        let after = (way - AWAY).max(0.) / SOUND - toward * EAR / SOUND;
                        if !(0. ..EARLY).contains(&after) {
                            continue;
                        }
                        let loud = a * b * c / way * (1. + 0.45 * toward);
                        let at = after * RATE as f32;
                        let (whole, part) = (at as usize, at.fract());
                        if let Some([v, next]) = out.get_mut(whole..whole + 2) {
                            *v += loud * (1. - part);
                            *next += loud * part
                        }
                    }
                }
            }
        }
    }
    /// All the later ones at once.
    fn linger(&self, out: &mut [Vec<f32>; 2]) {
        let [w, h, d] = self.size;
        let volume = w * h * d;
        // By when so many have come that they are one.
        let mixed = (volume.sqrt() / 1000.).clamp(0.008, 0.05);
        // They carry on from where the walls left off.
        let mean = |out: &[Vec<f32>; 2]| {
            let sum: f32 = out.iter().flatten().map(|v| v * v).sum();
            (sum / 2. / (EARLY * RATE as f32)).sqrt()
        };
        let level = mean(out).max(0.0008) * 1.6;
        for (ear, out) in out.iter_mut().enumerate() {
            let mut noise = Noise(0x9e37_79b9_7f4a_7c15 ^ ((ear as u64 + 1) * 0x5851_f42d));
            let mut cut = BANDS.map(Low::at);
            for (i, v) in out.iter_mut().enumerate() {
                let t = i as f32 / RATE as f32;
                let n = noise.next();
                let (low, below) = (cut[0].pass(n), cut[1].pass(n));
                // Each band as loud as the others to begin with.
                let bands = [low * 4., (below - low) * 1.4, (n - below) * 0.8];
                let die = |at: f32, time: f32| (-6.91 * at / time).exp();
                let all: f32 = (bands.iter().zip(self.times))
                    .map(|(v, time)| v * die(t, time))
                    .sum();
                *v += all * level * (t / mixed).min(1.).powi(2);
                if let Some((after, loud)) = self.echo
                    && t > after
                {
                    let swell = ((t - after) / 0.06).min(1.);
                    *v += (below + low) * loud * level * 12. * swell * die(t - after, 0.5)
                }
            }
        }
    }
    /// The same as a file, as loud as `answer`.
    pub fn wav(&self) -> Vec<u8> {
        let [left, right] = self.answer();
        let len = (left.len() * 4) as u32;
        let mut out = Vec::with_capacity(44 + len as usize);
        out.extend(b"RIFF");
        out.extend((36 + len).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend([1u16, 2].into_iter().flat_map(u16::to_le_bytes));
        out.extend([RATE, RATE * 4].into_iter().flat_map(u32::to_le_bytes));
        out.extend([4u16, 16].into_iter().flat_map(u16::to_le_bytes));
        out.extend(b"data");
        out.extend(len.to_le_bytes());
        for pair in left.iter().zip(&right) {
            for v in [pair.0, pair.1] {
                out.extend(((v * 32767.).clamp(-32767., 32767.) as i16).to_le_bytes())
            }
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_place_answers_as_it_should() {
        let mut lengths = vec![];
        for place in &PLACES {
            let answer = place.answer();
            let energy = |part: &[f32]| part.iter().map(|v| v * v).sum::<f32>();
            for ear in &answer {
                assert!(
                    ear.iter().all(|v| v.is_finite() && v.abs() < 1.),
                    "{}",
                    place.name
                );
                let whole = energy(ear).sqrt();
                assert!(
                    (whole / place.wet - 1.).abs() < 0.2,
                    "{}: {whole}",
                    place.name
                )
            }
            // How long until all but a thousandth is over.
            let all = energy(&answer[0]);
            let mut left = all;
            let end = answer[0].iter().position(|v| {
                left -= v * v;
                left < all / 1000.
            });
            let end = end.unwrap() as f32 / RATE as f32;
            eprintln!("{}: {end:.2} s", place.name);
            lengths.push((place.name, end));
            // The ears do not hear the same.
            let both: f32 = answer[0].iter().zip(&answer[1]).map(|(a, b)| a * b).sum();
            assert!(both / all < 0.9, "{}: {}", place.name, both / all);
            let wav = place.wav();
            assert_eq!(wav.len(), 44 + answer[0].len() * 4)
        }
        let long = |name| lengths.iter().find(|v| v.0 == name).unwrap().1;
        assert!(long("Black") < long("Bedroom") && long("Bedroom") < long("Living"));
        assert!(long("Living") < long("Cinema") && long("Cinema") < long("Orrery"));
        for world in World::ALL {
            let room = crate::lobby::hall::tests::room(Some(world));
            for part in 0..world.plan().parts.len() {
                assert!(of(name(&room, part).unwrap()).is_some())
            }
        }
        for environment in Environment::ALL {
            let mut room = crate::lobby::hall::tests::room(None);
            room.environment = environment;
            assert_eq!(
                name(&room, 0).and_then(of).is_none(),
                environment == Environment::Passthrough
            )
        }
    }
}
