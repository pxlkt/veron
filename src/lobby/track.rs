//! Sound that comes in packets, played when it is due: the film's with its
//! pictures, and what each of the others says. Where that changes, a little
//! of it is left out or heard twice, where it hides best, and what is late is
//! guessed. web/src/app/track.ts does the same for browsers.
use super::sound::RATE;
use anyhow::Result;
use std::collections::VecDeque;

/// Microseconds in a sample.
const SAMPLE: f64 = 1e6 / RATE as f64;
const fn samples(ms: usize) -> usize {
    RATE as usize * ms / 1000
}
/// Sounds follow each other unless they are off by this much, in microseconds.
const APART: f64 = 5_000.;
/// This far from when it is due it is played a little faster or slower, at the
/// most by `BEND`, to be there this soon.
const NEAR: f64 = 2_000.;
const BEND: f64 = 0.01;
const SOON: f64 = 500_000.;
/// Further than this some of it is left out or repeated, and further than
/// `FAR` it jumps.
const OFF: f64 = 8_000.;
const FAR: f64 = 200_000.;
/// How much of it: a voice's pitch is somewhere in this. What comes together
/// there is blended for `BLEND`, and it plays for `REST` before the next.
const PITCH: [usize; 2] = [samples(1) * 5 / 2, samples(14)];
const BLEND: usize = samples(5);
const REST: usize = samples(15);
/// Nobody hears what is left out where it is as quiet as this.
const QUIET: f32 = 0.002;
/// What stops or begins within a sound fades for this many samples.
const FADE: usize = samples(2);
/// This much is guessed when it is late, from what came before.
const GUESS: usize = samples(60);
/// If it is not played, no more than this waits.
const FULL: usize = samples(1000);
/// No packet is longer.
const MOST: usize = samples(20);

/// It has this many channels.
pub struct Track<const N: usize> {
    decoder: opus::Decoder,
    /// How long the last packet was.
    packet: usize,
    waiting: VecDeque<[f32; N]>,
    /// So many at the end of them, and played after them, were guessed.
    guessed: usize,
    /// The stamp of the first of these, how far into it we are, and what was
    /// played before it.
    first: f64,
    into: f64,
    before: [f32; N],
    playing: bool,
    /// How late it is, more or less, and whether it is bent.
    off: f64,
    bending: bool,
    /// How much was played since some was left out.
    since: usize,
}
impl<const N: usize> Track<N> {
    pub fn new() -> Result<Self> {
        let channels = match N {
            1 => opus::Channels::Mono,
            _ => opus::Channels::Stereo,
        };
        Ok(Self {
            decoder: opus::Decoder::new(RATE, channels)?,
            packet: 0,
            waiting: VecDeque::new(),
            guessed: 0,
            first: 0.,
            into: 0.,
            before: [0.; N],
            playing: false,
            off: 0.,
            bending: false,
            since: 0,
        })
    }
    /// This has the stamp, and comes after what came last. Gives what it says.
    pub fn hear(&mut self, stamp: i64, opus: &[u8]) -> Result<Vec<[f32; N]>> {
        let mut heard = vec![[0.; N]; MOST];
        let count = (self.decoder).decode_float(opus, heard.as_flattened_mut(), false)?;
        heard.truncate(count);
        self.packet = count;
        self.add(stamp as f64, &heard);
        let over = self.waiting.len().saturating_sub(FULL);
        self.skip(over);
        Ok(heard)
    }
    fn add(&mut self, stamp: f64, mut samples: &[[f32; N]]) {
        let apart = stamp - self.first - self.waiting.len() as f64 * SAMPLE;
        let guessed = std::mem::take(&mut self.guessed);
        if guessed > 0 && (-APART - guessed as f64 * SAMPLE..APART).contains(&apart) {
            // It takes the place of the guess, which may have been played.
            let over = ((-apart / SAMPLE).max(0.) as usize).min(guessed);
            let left = over.min(self.waiting.len());
            let Some(rest) = samples.get(over - left..) else {
                self.guessed = over - samples.len();
                return;
            };
            let at = self.waiting.len() - left;
            let fade = FADE.min(left).min(rest.len());
            for i in 0..fade {
                self.waiting[at + i] = blend(self.waiting[at + i], rest[i], i as f32 / fade as f32)
            }
            self.waiting.truncate(at + fade);
            samples = &rest[fade..]
        } else if self.waiting.is_empty() || !(-APART..1e6).contains(&apart) {
            self.waiting.clear();
            self.first = stamp
        } else if apart > APART {
            // It was silent.
            let silent = (apart / SAMPLE) as usize;
            self.waiting.extend(std::iter::repeat_n([0.; N], silent))
        } else {
            self.first += apart / 16.
        }
        self.waiting.extend(samples)
    }
    /// There is something to play, now or soon.
    pub fn waits(&self) -> bool {
        self.playing || !self.waiting.is_empty()
    }
    fn skip(&mut self, count: usize) {
        if let Some(last) = self.waiting.drain(..count).next_back() {
            self.before = last;
            self.first += count as f64 * SAMPLE
        }
    }
    /// Play what is due, which begins with this stamp. `false` if that is
    /// nothing.
    pub fn play(&mut self, due: i64, out: &mut [[f32; N]]) -> bool {
        out.fill([0.; N]);
        let mut late = due as f64 - self.first - self.into * SAMPLE;
        if self.playing && late.abs() > FAR {
            // It fades, and goes on next time from where it should be.
            let part = FADE.min(out.len());
            let part = &mut out[..part];
            let count = self.part(part, 1.);
            fade(&mut part[..count], true);
            self.playing = false;
            return true;
        }
        let begins = !self.playing;
        let mut from = 0;
        if begins {
            if late > FAR {
                let count = ((late / SAMPLE) as usize).min(self.waiting.len());
                self.skip(count);
                late -= count as f64 * SAMPLE
            } else if late < 0. {
                from = (-late / SAMPLE) as usize
            }
            if self.waiting.len() < FADE || from >= out.len() {
                return false;
            }
            (self.playing, self.into, self.bending) = (true, 0., false);
            (self.off, self.since) = (late.clamp(0., FAR), REST)
        } else {
            // When it is asked for is not exact.
            self.off += (late - self.off) * out.len() as f64 / samples(160) as f64
        }
        self.shift();
        self.bending = self.off.abs() > if self.bending { NEAR / 8. } else { NEAR };
        let speed = if self.bending {
            1. + (self.off / SOON).clamp(-BEND, BEND)
        } else {
            self.into = self.into.round();
            1.
        };
        let out = &mut out[from..];
        let wanted = (out.len() as f64 * speed) as usize + 3;
        if self.waiting.len() < wanted {
            // With some to spare, for what comes to fade in from.
            while self.waiting.len() < wanted + FADE && self.guess() {}
        }
        let count = self.part(out, speed);
        self.since += count;
        if begins {
            fade(&mut out[..FADE.min(count)], false)
        }
        if count < out.len() {
            // It is over, or very late.
            self.playing = false;
            fade(&mut out[count.saturating_sub(FADE)..count], true)
        }
        true
    }
    /// Leave some out, or have it twice, to be nearer to when it is due.
    fn shift(&mut self) {
        while self.off.abs() > OFF && self.guessed == 0 {
            let most = self.waiting.len().saturating_sub(BLEND).min(PITCH[1]);
            if most < PITCH[0] {
                return;
            }
            let sounds = self.waiting.range(..most + BLEND);
            let quiet = sounds.flatten().all(|v| v.abs() < QUIET);
            let by = if quiet {
                most.min((self.off.abs() / SAMPLE) as usize)
            } else {
                if self.since < REST {
                    return;
                }
                let (by, alike) = self.alike(most);
                // The later it is, the less it matters how that sounds.
                if f64::from(alike) < 0.9 - self.off.abs() / 100_000. {
                    return;
                }
                self.since = 0;
                by
            };
            let gone = |i: usize| i as f32 / BLEND as f32;
            let time = by as f64 * SAMPLE;
            if self.off > 0. {
                for i in 0..BLEND {
                    self.waiting[i] = blend(self.waiting[i], self.waiting[by + i], gone(i))
                }
                self.waiting.drain(BLEND..BLEND + by);
                (self.first, self.off) = (self.first + time, self.off - time)
            } else {
                // Up to `by` and the blend back to the beginning, and then all
                // that followed the beginning.
                let again: Vec<_> = (0..by + BLEND)
                    .map(|i| match i.checked_sub(by) {
                        Some(k) => blend(self.waiting[i], self.waiting[k], gone(k)),
                        None => self.waiting[i],
                    })
                    .collect();
                self.waiting.drain(..BLEND);
                for v in again.into_iter().rev() {
                    self.waiting.push_front(v)
                }
                (self.first, self.off) = (self.first - time, self.off + time)
            }
        }
    }
    /// How much later it sounds most like now, and how much so, up to 1.
    fn alike(&self, most: usize) -> (usize, f32) {
        // Every fourth sample tells enough.
        let sounds: Vec<f32> = (self.waiting.range(..most + BLEND).step_by(4))
            .map(|v| v.iter().sum())
            .collect();
        let (here, count) = (&sounds[..BLEND / 4], BLEND / 4);
        let power = |v: &[f32]| v.iter().map(|v| v * v).sum::<f32>();
        let own = power(here);
        let mut best = (PITCH[0], f32::MIN);
        for at in PITCH[0] / 4..=most / 4 {
            let Some(there) = sounds.get(at..at + count) else {
                break;
            };
            let both: f32 = here.iter().zip(there).map(|(a, b)| a * b).sum();
            let alike = both / (own * power(there)).sqrt().max(1e-9);
            if alike > best.1 {
                best = (at * 4, alike)
            }
        }
        best
    }
    /// What may have come next. `false` once nobody can tell.
    fn guess(&mut self) -> bool {
        if self.guessed >= GUESS || self.packet == 0 {
            return false;
        }
        let mut guess = vec![[0.; N]; self.packet];
        // Without anything to decode, it is made up.
        let made = (self.decoder).decode_float(&[], guess.as_flattened_mut(), false);
        self.waiting.extend(&guess[..made.unwrap_or(0)]);
        self.guessed += self.packet;
        true
    }
    /// The next samples at this speed. Says how many there were.
    fn part(&mut self, out: &mut [[f32; N]], speed: f64) -> usize {
        for (i, to) in out.iter_mut().enumerate() {
            let whole = self.into as usize;
            self.into -= whole as f64;
            if whole > self.waiting.len() {
                self.into = 0.;
                return i;
            }
            self.skip(whole);
            let at = |i: usize| self.waiting.get(i).copied();
            let Some(here) = at(0) else {
                self.into = 0.;
                return i;
            };
            let next = at(1).unwrap_or(here);
            let after = at(2).unwrap_or(next);
            let t = self.into as f32;
            *to = if t == 0. {
                here
            } else {
                // A curve through all four.
                std::array::from_fn(|c| {
                    let [a, b, c, d] = [self.before[c], here[c], next[c], after[c]];
                    let bend = 2. * a - 5. * b + 4. * c - d + t * (3. * (b - c) + d - a);
                    b + 0.5 * t * (c - a + t * bend)
                })
            };
            self.into += speed
        }
        out.len()
    }
}
fn blend<const N: usize>(from: [f32; N], to: [f32; N], gone: f32) -> [f32; N] {
    std::array::from_fn(|c| from[c] * (1. - gone) + to[c] * gone)
}
fn fade<const N: usize>(part: &mut [[f32; N]], out: bool) {
    let count = part.len() as f32;
    for (i, v) in part.iter_mut().enumerate() {
        let gone = i as f32 / count;
        let gain = if out { 1. - gone } else { gone };
        *v = v.map(|v| v * gain)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    type Sample = [f32; 2];
    const PACKET: usize = samples(10);
    /// A tone from this stamp on, in packets, each with its stamp.
    fn tone(from: i64, packets: usize) -> Vec<(i64, Vec<u8>)> {
        let low = opus::Application::LowDelay;
        let mut encoder = opus::Encoder::new(RATE, opus::Channels::Stereo, low).unwrap();
        encoder.set_bitrate(opus::Bitrate::Bits(128_000)).unwrap();
        (0..packets)
            .map(|p| {
                let samples: Vec<f32> = (p * PACKET..(p + 1) * PACKET)
                    .flat_map(|i| {
                        [(i as f32 * 440. * std::f32::consts::TAU / RATE as f32).sin() * 0.3; 2]
                    })
                    .collect();
                let bytes = encoder.encode_vec_float(&samples, 1500).unwrap();
                (from + p as i64 * 10_000, bytes)
            })
            .collect()
    }
    /// The biggest step from one sample to the next, and how much is silent.
    fn look(out: &[Sample]) -> (f32, usize) {
        let steps = out.array_windows().map(|[a, b]| (a[0] - b[0]).abs());
        let silent = out.iter().filter(|v| **v == [0.; 2]).count();
        (steps.fold(0., f32::max), silent)
    }
    /// No step of the tone is bigger than this, but for where it is blended.
    const STEP: f32 = 0.3 * 440. * std::f32::consts::TAU / RATE as f32 * 1.6;
    #[test]
    fn it_goes_where_it_is_due_and_nobody_hears() -> Result<()> {
        let mut track = Track::<2>::new()?;
        let (mut out, mut due) = (vec![], 980_000);
        for (i, (stamp, bytes)) in tone(1_000_000, 400).into_iter().enumerate() {
            track.hear(stamp, &bytes)?;
            let mut part = [[0.; 2]; PACKET];
            // It is due 20 ms after it comes, later on 26, 100, and 20 again.
            let slower = match i {
                0..100 => 0,
                100..200 => 6_000,
                200..300 => 80_000,
                _ => 0,
            };
            track.play(due - slower, &mut part);
            due += 10_000;
            out.extend(part);
            if [99, 199, 240, 340, 399].contains(&i) {
                assert!(track.off.abs() < OFF, "{i} {}", track.off)
            }
        }
        let begins = look(&out[..PACKET * 3]).1;
        assert!((PACKET * 2..PACKET * 2 + 200).contains(&begins), "{begins}");
        let (most, silent) = look(&out[PACKET * 3..]);
        assert!(most < STEP && silent < 10, "{most} {STEP} {silent}");
        assert!(track.off.abs() < NEAR, "{}", track.off);
        Ok(())
    }
    #[test]
    fn what_is_late_is_guessed() -> Result<()> {
        let mut track = Track::<2>::new()?;
        let (mut out, mut waiting) = (vec![], VecDeque::from(tone(0, 200)));
        for i in 0..200 {
            // It comes just in time, but for 35 ms once, and 5 later on.
            let late = match i {
                60..64 => 4,
                120 => 1,
                _ => 0,
            };
            while waiting.front().is_some_and(|p| p.0 / 10_000 <= i - late) {
                let (stamp, bytes) = waiting.pop_front().unwrap();
                track.hear(stamp, &bytes)?;
            }
            let mut part = [[0.; 2]; PACKET];
            track.play(i * 10_000 - 1_000, &mut part);
            out.extend(part)
        }
        let (most, silent) = look(&out[PACKET..]);
        assert!(most < STEP && silent < 10, "{most} {STEP} {silent}");
        let quiet = (out[PACKET..].chunks(PACKET))
            .map(|v| (v.iter().map(|v| v[0] * v[0]).sum::<f32>() / v.len() as f32).sqrt())
            .fold(1., f32::min);
        assert!(quiet > 0.05, "{quiet}");
        Ok(())
    }
    /// Everything stops for a second and then comes at once: it goes on from
    /// where it should be, with as much waiting as before.
    #[test]
    fn after_a_stall_it_is_on_time_again() -> Result<()> {
        let mut track = Track::<2>::new()?;
        let (mut out, mut waiting) = (vec![], VecDeque::from(tone(0, 300)));
        for i in 0..300 {
            while (waiting.front()).is_some_and(|p| p.0 / 10_000 <= i && !(100..200).contains(&i)) {
                let (stamp, bytes) = waiting.pop_front().unwrap();
                track.hear(stamp, &bytes)?;
            }
            let mut part = [[0.; 2]; PACKET];
            track.play(i * 10_000 - 40_000, &mut part);
            out.extend(part);
            if i >= 200 {
                assert!(track.off.abs() < OFF, "{i} {}", track.off);
                assert!(track.waiting.len() > samples(30), "{i}")
            }
        }
        let (most, silent) = look(&out[PACKET * 201..]);
        assert!(most < STEP && silent < 10, "{most} {STEP} {silent}");
        Ok(())
    }
    #[test]
    fn silence_is_not_sent_and_takes_as_long() -> Result<()> {
        let mut track = Track::<2>::new()?;
        let late = tone(500_000, 5);
        for (stamp, bytes) in tone(0, 5).iter().chain(&late) {
            track.hear(*stamp, bytes)?;
        }
        let mut out = vec![[0.; 2]; RATE as usize * 6 / 10];
        for (i, part) in out.chunks_mut(300).enumerate() {
            track.play(i as i64 * 6_250, part);
        }
        let loud = |from: usize, to: usize| {
            let part = &out[from * 48..to * 48];
            (part.iter().map(|v| v[0] * v[0]).sum::<f32>() / part.len() as f32).sqrt()
        };
        assert!(loud(10, 45) > 0.15 && loud(510, 545) > 0.15);
        assert!(loud(60, 495) < 1e-3);
        // Someone who does not play it does not fill up.
        for (stamp, bytes) in tone(1_000_000, 300) {
            track.hear(stamp, &bytes)?;
        }
        assert!(track.waiting.len() <= FULL);
        Ok(())
    }
}
