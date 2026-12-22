//! The theater screen as H.264 for the guests. The frame thread asks the GPU
//! for a copy of the window at most `rate` times a second, and a thread of
//! its own has the graphics card encode it. Nothing runs while nobody watches.
use super::{
    codec::{Encoder, Way, render_nodes},
    hall::Hall,
};
use crate::vulkan::{Gpu, Readback, Texture};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

/// What the host chooses from, and the most megabits a second each height
/// takes at 60 pictures a second.
pub const HEIGHTS: [(u32, f32); 3] = [(720, 4.), (1080, 8.), (1440, 14.)];
pub const RATES: [u32; 3] = [30, 60, 90];
/// A picture that stands on its own is many times as large as one that does
/// not, and holds up what follows. There is one only when a guest needs it, and
/// no sooner than this after the last.
const WHOLE: Duration = Duration::from_secs(1);
/// A window at rest is shown again this often: it gets sharper, and whoever
/// comes has something to see.
const AGAIN: Duration = Duration::from_millis(250);
/// The frame thread is this close to on time.
const SLACK: Duration = Duration::from_millis(4);
/// An encoder that worked is started this many times again before the next one
/// has its turn.
const TRIES: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Quality {
    pub height: u32,
    pub rate: u32,
}
impl Default for Quality {
    fn default() -> Self {
        Self {
            height: 1080,
            rate: 60,
        }
    }
}
impl Quality {
    /// The next one up or down of what there is to choose from.
    pub fn step(&mut self, taller: i32, faster: i32) {
        let next = |all: &[u32], now: u32, by: i32| {
            let at = all.iter().position(|v| *v >= now).unwrap_or(all.len() - 1);
            all[(at as i32 + by).clamp(0, all.len() as i32 - 1) as usize]
        };
        self.height = next(&HEIGHTS.map(|v| v.0), self.height, taller);
        self.rate = next(&RATES, self.rate, faster)
    }
    /// Bits a second: smoother costs less than it is smoother by.
    fn bits(self) -> u32 {
        let most = HEIGHTS.iter().find(|v| v.0 >= self.height);
        let megabits = most.unwrap_or(&HEIGHTS[HEIGHTS.len() - 1]).1;
        (megabits * 1e6 * (self.rate as f32 / 60.).powf(0.6)) as u32
    }
    /// The size a window is shown at: no larger than it is, and even.
    fn fit(self, size: [u32; 2]) -> [u32; 2] {
        let most = [self.height as f32 * 16. / 9., self.height as f32];
        let scale = (most[0] / size[0] as f32).min(most[1] / size[1] as f32);
        size.map(|v| ((v as f32 * scale.min(1.) / 2. + 0.01) as u32 * 2).max(16))
    }
}
struct Picture {
    pixels: Pixels,
    stamp: u64,
}
enum Pixels {
    Window(Readback),
    /// Black, as large as this.
    Dark([u32; 2]),
}
pub struct Film {
    /// Its thread ends with these, once it is done with the last.
    pictures: mpsc::Sender<Picture>,
    spare: mpsc::Receiver<Readback>,
    /// The thread is still at the last picture it was given.
    busy: Arc<AtomicBool>,
    hall: Arc<Hall>,
    pub quality: Quality,
    due: Instant,
    /// The window has changed since the last picture.
    stale: bool,
    /// How large the last one was.
    size: [u32; 2],
}
impl Film {
    pub fn new(hall: Arc<Hall>, quality: Quality) -> Self {
        let (pictures, taken) = mpsc::channel();
        let (give, spare) = mpsc::channel();
        let busy = Arc::new(AtomicBool::new(false));
        let mut out = Out {
            hall: hall.clone(),
            film: hall.film(),
            quality,
            encoders: encoders(),
            size: [0; 2],
            at: 0,
            tries: 0,
            running: None,
        };
        let done = busy.clone();
        std::thread::spawn(move || {
            if let Err(e) = out.run(taken, give, done) {
                out.hall.fail(format!("The screen is not shown: {e:#}"))
            }
        });
        Self {
            pictures,
            spare,
            busy,
            hall,
            quality,
            due: Instant::now(),
            stale: true,
            size: quality.fit([1920, 1080]),
        }
    }
    /// Nothing is on the screen, and it is dark for everyone.
    pub fn darken(&mut self) {
        self.send(Pixels::Dark(self.size))
    }
    fn send(&self, pixels: Pixels) {
        let stamp = self.hall.stamp();
        let _ = self.pictures.send(Picture { pixels, stamp });
    }
    /// Pass on the window's picture, which is within `part` of the texture,
    /// if it is time for another. `changed` says whether it is a new one.
    pub fn feed(
        &mut self,
        gpu: &Arc<Gpu>,
        window: &Texture,
        part: [i32; 4],
        changed: bool,
    ) -> Result<()> {
        self.stale |= changed;
        let now = Instant::now();
        if !self.stale || now + SLACK < self.due || self.busy.load(Ordering::Acquire) {
            return Ok(());
        }
        let size = [part[2] - part[0], part[3] - part[1]].map(|v| v.max(1) as u32);
        let size = self.quality.fit(size);
        let spare = self.spare.try_iter().find(|r| r.size == size);
        let mut pixels = match spare {
            Some(r) => r,
            None => Readback::new(gpu, size)?,
        };
        pixels.shrink(window, part)?;
        // Late ones do not make those after them come sooner.
        let period = Duration::from_secs_f64(1. / f64::from(self.quality.rate));
        self.due = (self.due + period).max(now);
        self.stale = false;
        self.busy.store(true, Ordering::Release);
        self.size = size;
        self.send(Pixels::Window(pixels));
        Ok(())
    }
}
/// Ways to encode, best first: any graphics card's own through VA-API, then
/// NVIDIA's, then the processor.
fn encoders() -> Vec<Way> {
    let mut ways: Vec<Way> = render_nodes().into_iter().map(Way::Vaapi).collect();
    ways.extend([Way::Nvenc, Way::X264]);
    ways
}
/// The thread's side.
struct Out {
    hall: Arc<Hall>,
    film: u64,
    quality: Quality,
    encoders: Vec<Way>,
    /// How large the pictures are now, and which of the encoders takes that.
    /// Graphics cards do not take small ones, so with another size it begins
    /// at the first again.
    size: [u32; 2],
    at: usize,
    /// How often that one stopped working.
    tries: usize,
    running: Option<Running>,
}
struct Running {
    encoder: Encoder,
    /// When it last made a picture that stands on its own, if it made any.
    whole: Option<Instant>,
    /// The next one has to.
    asked: bool,
}
impl Out {
    fn run(
        &mut self,
        pictures: mpsc::Receiver<Picture>,
        give: mpsc::Sender<Readback>,
        done: Arc<AtomicBool>,
    ) -> Result<()> {
        let mut latest: Option<Picture> = None;
        loop {
            match pictures.recv_timeout(AGAIN) {
                Ok(mut picture) => {
                    if let Pixels::Window(pixels) = &mut picture.pixels {
                        pixels.land()?;
                        // The next may be asked for while this one is encoded.
                        done.store(false, Ordering::Release)
                    }
                    if let Some(Picture {
                        pixels: Pixels::Window(old),
                        ..
                    }) = latest.replace(picture)
                    {
                        let _ = give.send(old);
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(picture) = &mut latest {
                        picture.stamp = self.hall.stamp()
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
            }
            match &latest {
                Some(Picture {
                    pixels: Pixels::Window(pixels),
                    stamp,
                }) => pixels.read(|bytes| self.encode(bytes, pixels.size, *stamp))??,
                Some(Picture {
                    pixels: Pixels::Dark(size),
                    stamp,
                }) => {
                    let [w, h] = size.map(|v| v as usize);
                    self.encode(&vec![0; w * h * 4], *size, *stamp)?
                }
                None => {}
            }
        }
    }
    fn encode(&mut self, pixels: &[u8], size: [u32; 2], stamp: u64) -> Result<()> {
        if self.size != size {
            (self.size, self.at, self.tries) = (size, 0, 0);
            self.running = None
        }
        loop {
            let way = self.encoders.get(self.at);
            let way = way.context("nothing here encodes H.264")?;
            let running = match &mut self.running {
                Some(running) => running,
                None => {
                    let Quality { rate, .. } = self.quality;
                    match Encoder::new(way, size, rate, self.quality.bits()) {
                        Ok(encoder) => {
                            self.hall.configure(self.film, size, &encoder.config);
                            self.running.insert(Running {
                                encoder,
                                whole: None,
                                asked: true,
                            })
                        }
                        Err(e) => {
                            if self.tries > 0 {
                                eprintln!("lobby: {e:#}")
                            }
                            (self.at, self.tries) = (self.at + 1, 0);
                            continue;
                        }
                    }
                }
            };
            running.asked |= self.hall.asked();
            let whole = running.asked && running.whole.is_none_or(|at| at.elapsed() >= WHOLE);
            match running.encoder.encode(pixels, stamp, whole) {
                Ok(Some(done)) => {
                    if done.key {
                        (running.asked, running.whole) = (false, Some(Instant::now()))
                    }
                    self.hall.show(self.film, done.key, done.stamp, &done.data);
                    return Ok(());
                }
                Ok(None) => return Ok(()),
                Err(e) => {
                    eprintln!("lobby: {}: {e}", way.name());
                    // One that never had a picture out does not work here.
                    let worked = running.whole.is_some();
                    self.running = None;
                    self.tries += 1;
                    if !worked || self.tries > TRIES {
                        (self.at, self.tries) = (self.at + 1, 0)
                    }
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::lobby::{hall::tests::room, wire::Kind, wire::stamp};
    #[test]
    fn quality_steps_and_fits() {
        let mut q = Quality::default();
        q.step(1, 1);
        q.step(1, 1);
        assert_eq!((q.height, q.rate), (1440, 90));
        q.step(-1, -2);
        assert_eq!((q.height, q.rate), (1080, 30));
        // Settings kept by hand end up at one there is.
        let mut odd = Quality {
            height: 999,
            rate: 7,
        };
        odd.step(0, 0);
        assert_eq!((odd.height, odd.rate), (1080, 30));
        assert_eq!(q.fit([1920, 1080]), [1920, 1080]);
        assert_eq!(q.fit([3840, 2160]), [1920, 1080]);
        assert_eq!(q.fit([1280, 721]), [1280, 720]);
        assert_eq!(q.fit([1000, 4000]), [270, 1080]);
        assert!(q.bits() < Quality::default().bits())
    }
    /// Pictures of a window go in and H.264 comes out, on time, and another
    /// size starts over.
    #[test]
    #[ignore = "needs Vulkan"]
    fn the_screen_is_encoded_as_it_changes() -> Result<()> {
        let gpu = Gpu::new()?;
        let hall = Hall::new("Pxl", "", room(None), 0);
        let quality = Quality {
            height: 720,
            rate: 60,
        };
        let mut film = Film::new(hall.clone(), quality);
        let (_, mut media) = hall.watch();
        let mut sizes = vec![];
        for (n, size) in [[640, 360], [1280, 720]].into_iter().enumerate() {
            let mut window = Texture::new(&gpu, size)?;
            let (mut pictures, mut keys, mut late) = (0, 0, vec![]);
            let start = Instant::now();
            let mut frame = 0u32;
            while start.elapsed() < Duration::from_secs(3) {
                frame += 1;
                let shade = (frame * 3) as u8;
                // A slow card may still have the last one.
                if window.ready()? {
                    window.upload(&[shade, 90, 200, 255].repeat((size[0] * size[1]) as usize))?
                }
                film.feed(&gpu, &window, [0, 0, size[0] as i32, size[1] as i32], true)?;
                while let Ok(m) = media.try_recv() {
                    match Kind::of(&m.bytes) {
                        Some((Kind::Config, config)) => sizes.push((n, config.len())),
                        Some((Kind::Picture, rest)) => {
                            let (stamp, data) = stamp(&rest[1..]).unwrap();
                            assert!(!data.is_empty());
                            late.push(hall.stamp().saturating_sub(stamp));
                            pictures += 1;
                            keys += rest[0]
                        }
                        _ => {}
                    }
                }
                std::thread::sleep(Duration::from_millis(11))
            }
            late.sort();
            eprintln!(
                "{size:?}: {pictures} pictures, {keys} whole, {} µs",
                late[late.len() / 2]
            );
            assert!(pictures > 100 && keys >= 1, "{pictures} {keys}");
            assert!(late[late.len() / 2] < 100_000)
        }
        assert!(sizes.iter().any(|s| s.0 == 0) && sizes.iter().any(|s| s.0 == 1));
        drop(film);
        Ok(())
    }
    /// A window too small for one encoder does not keep it from the next.
    #[test]
    fn every_size_has_the_best_encoder_that_takes_it() -> Result<()> {
        let hall = Hall::new("Pxl", "", room(None), 0);
        let nothing = Way::Vaapi("/dev/null".into());
        let mut out = Out {
            hall: hall.clone(),
            film: hall.film(),
            quality: Quality::default(),
            encoders: vec![nothing, Way::X264],
            size: [0; 2],
            at: 0,
            tries: 0,
            running: None,
        };
        out.encode(&[60; 64 * 32 * 4], [64, 32], 0)?;
        assert_eq!(out.at, 1);
        out.encoders[0] = Way::X264;
        out.encode(&[60; 64 * 32 * 4], [64, 32], 1)?;
        assert_eq!(out.at, 1);
        out.encode(&[60; 320 * 180 * 4], [320, 180], 2)?;
        assert_eq!(out.at, 0);
        Ok(())
    }
    /// Whatever encodes them, pictures come at once, and one stands on its own
    /// when it is asked to, but not all of them if everyone asks.
    #[test]
    #[ignore = "needs a graphics card"]
    fn whole_pictures_come_when_they_are_asked_for() -> Result<()> {
        let mut worked = 0;
        for encoder in encoders() {
            let hall = Hall::new("Pxl", "", room(None), 0);
            let (_, mut media) = hall.watch();
            let name = encoder.name();
            let mut out = Out {
                hall: hall.clone(),
                film: hall.film(),
                quality: Quality::default(),
                encoders: vec![encoder],
                size: [0; 2],
                at: 0,
                tries: 0,
                running: None,
            };
            let mut keys = vec![];
            for i in 0..15 {
                // Two ask at once, and one while there is none to be had.
                if [3, 6, 7].contains(&i) {
                    hall.ask()
                }
                if out
                    .encode(&[60; 640 * 360 * 4], [640, 360], hall.stamp())
                    .is_err()
                {
                    break;
                }
                let taken = std::iter::from_fn(|| media.try_recv().ok());
                let taken: Vec<_> = taken.filter(|m| m.picture).collect();
                assert_eq!(taken.len(), 1, "{name}");
                if taken[0].fresh {
                    keys.push(i)
                }
                std::thread::sleep(AGAIN)
            }
            eprintln!("{name}: {keys:?} are whole");
            if keys.is_empty() {
                continue;
            }
            worked += 1;
            assert_eq!(keys, [0, 4, 8], "{name}")
        }
        assert!(worked > 0);
        Ok(())
    }
}
