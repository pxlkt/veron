//! The theater screen as H.264 for the guests. The frame thread asks the GPU
//! for a copy of the window at most `rate` times a second, and a thread of
//! its own hands it to ffmpeg, which has the graphics card encode it. Nothing
//! runs while nobody watches.
use super::{hall::Hall, tunnel::bound};
use crate::vulkan::{Gpu, Readback, Texture};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    io::{Read, Write},
    os::fd::AsRawFd,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// What the host chooses from, and the most megabits a second each height
/// takes at 60 pictures a second.
pub const HEIGHTS: [(u32, f32); 3] = [(720, 4.), (1080, 8.), (1440, 14.)];
pub const RATES: [u32; 3] = [30, 60, 90];
/// A picture stands on its own this often, in seconds by the clock: a window at
/// rest has few pictures. Who has just come, or fell behind, waits no longer.
const WHOLE: u32 = 2;
/// A window at rest is shown again this often: the encoder keeps the last
/// picture to itself until it gets another.
const AGAIN: Duration = Duration::from_millis(250);
/// The frame thread is this close to on time.
const SLACK: Duration = Duration::from_millis(4);
/// An encoder that worked is started this many times again before it is given
/// up on.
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
/// NVIDIA's, then the processor. Each is what goes before the input, the
/// filter, and what goes after it.
fn encoders() -> Vec<[Vec<String>; 3]> {
    let words = |text: &str| {
        text.split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>()
    };
    const COLOR: &str = "out_color_matrix=bt709:out_range=tv";
    let mut nodes: Vec<_> = (std::fs::read_dir("/dev/dri")
        .into_iter()
        .flatten()
        .flatten())
    .map(|e| e.path())
    .filter(|p| p.to_string_lossy().contains("renderD"))
    .collect();
    nodes.sort();
    let cards = nodes.iter().map(|node| {
        [
            words(&format!("-vaapi_device {}", node.display())),
            words(&format!(
                "hwupload,scale_vaapi=format=nv12:{COLOR}\
                 :out_color_primaries=bt709:out_color_transfer=bt709"
            )),
            words("-c:v h264_vaapi -async_depth 1 -rc_mode VBR"),
        ]
    });
    let software = format!("scale={COLOR},format=yuv420p");
    let others = [
        "-c:v h264_nvenc -preset p3 -tune ull -delay 0 -rc vbr -forced-idr 1",
        "-c:v libx264 -preset veryfast -tune zerolatency",
    ];
    let others = others.map(|encoder| [vec![], words(&software), words(encoder)]);
    cards.chain(others).collect()
}
/// The thread's side.
struct Out {
    hall: Arc<Hall>,
    film: u64,
    quality: Quality,
    /// The first of these is the one in use.
    encoders: Vec<[Vec<String>; 3]>,
    tries: usize,
    running: Option<Encoder>,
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
        self.running.take_if(|e| e.size != size);
        loop {
            let encoder = match &mut self.running {
                Some(encoder) => encoder,
                None => {
                    let way = self
                        .encoders
                        .first()
                        .context("nothing here encodes H.264")?;
                    let encoder =
                        Encoder::start((self.hall.clone(), self.film), way, self.quality, size)?;
                    self.running.insert(encoder)
                }
            };
            if encoder.write(pixels, stamp).is_ok() {
                return Ok(());
            }
            // One that never had a picture out does not work here.
            let worked = encoder.worked.load(Ordering::Acquire);
            self.running = None;
            self.tries += 1;
            if !worked || self.tries > TRIES {
                self.encoders.remove(0);
                self.tries = 0
            }
        }
    }
}
/// Pictures that are being encoded: how many went in, and when each was
/// shown.
#[derive(Default)]
struct Stamps {
    next: u64,
    waiting: VecDeque<(u64, u64)>,
}
struct Encoder {
    child: Child,
    input: Option<ChildStdin>,
    size: [u32; 2],
    stamps: Arc<Mutex<Stamps>>,
    worked: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
}
impl Encoder {
    fn start(
        to: (Arc<Hall>, u64),
        [device, filter, encoder]: &[Vec<String>; 3],
        quality: Quality,
        size: [u32; 2],
    ) -> Result<Self> {
        let rate = quality.rate.to_string();
        let bits = quality.bits();
        // What the window shows is taken for BT.709, as video players do.
        let filter = format!(
            "setparams=color_primaries=bt709:color_trc=bt709:range=pc,{}",
            filter.concat()
        );
        let whole = format!("expr:if(gte(time(0)-ld(0),{WHOLE}),st(0,time(0)),0)");
        let mut command = Command::new("ffmpeg");
        command
            .args(["-hide_banner", "-nostdin", "-loglevel", "error"])
            .args(device)
            .args(["-probesize", "32", "-analyzeduration", "0"])
            .args(["-fflags", "nobuffer", "-f", "rawvideo", "-pix_fmt", "bgra"])
            .args(["-s", &format!("{}x{}", size[0], size[1]), "-r", &rate])
            .args(["-i", "-", "-vf", &filter, "-fps_mode", "passthrough"])
            .args(encoder)
            .args(["-bf", "0", "-g", "100000", "-force_key_frames", &whole])
            .args(["-b:v", &bits.to_string()])
            .args(["-maxrate", &(bits / 2 * 3).to_string()])
            .args(["-bufsize", &bits.to_string()])
            .args(["-flush_packets", "1", "-f", "flv", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut child = bound(&mut command)
            .spawn()
            .context("ffmpeg does not start")?;
        let input = child.stdin.take().context("ffmpeg's input")?;
        let output = child.stdout.take().context("ffmpeg's output")?;
        // Room for more of a picture at a time. Without, it only takes longer.
        unsafe { libc::fcntl(input.as_raw_fd(), libc::F_SETPIPE_SZ, 1 << 20) };
        let stamps = Arc::new(Mutex::new(Stamps::default()));
        let worked = Arc::new(AtomicBool::new(false));
        let (theirs, works) = (stamps.clone(), worked.clone());
        let reader = std::thread::spawn(move || {
            // It ends with the encoder.
            let _ = read(output, &to, size, quality.rate, &theirs, &works);
        });
        Ok(Self {
            child,
            input: Some(input),
            size,
            stamps,
            worked,
            reader: Some(reader),
        })
    }
    fn write(&mut self, pixels: &[u8], stamp: u64) -> Result<()> {
        let mut stamps = self.stamps.lock().unwrap_or_else(PoisonError::into_inner);
        let index = stamps.next;
        stamps.waiting.push_back((index, stamp));
        stamps.next += 1;
        drop(stamps);
        let len = self.size[0] as usize * self.size[1] as usize * 4;
        ensure!(pixels.len() >= len, "a picture of another size");
        let input = self.input.as_mut().context("closed")?;
        Ok(input.write_all(&pixels[..len])?)
    }
}
impl Drop for Encoder {
    fn drop(&mut self) {
        self.input = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}
/// Take the pictures out of ffmpeg's FLV, whose tags say how long they are,
/// and pass them on.
fn read(
    mut from: ChildStdout,
    (hall, film): &(Arc<Hall>, u64),
    size: [u32; 2],
    rate: u32,
    stamps: &Mutex<Stamps>,
    worked: &AtomicBool,
) -> Result<()> {
    const VIDEO: u8 = 9;
    from.read_exact(&mut [0; 13])?;
    loop {
        let mut head = [0; 11];
        from.read_exact(&mut head)?;
        let number = |b: [u8; 3]| u32::from_be_bytes([0, b[0], b[1], b[2]]);
        let mut data = vec![0; number([head[1], head[2], head[3]]) as usize];
        from.read_exact(&mut data)?;
        from.read_exact(&mut [0; 4])?;
        if head[0] != VIDEO || data.len() <= 5 {
            continue;
        }
        let key = data[0] >> 4 == 1;
        match data[1] {
            0 => hall.configure(*film, size, &data[5..]),
            1 => {
                // Its time says which picture it is, whatever was left out.
                let time = number([head[4], head[5], head[6]]) | u32::from(head[7]) << 24;
                let index = (f64::from(time) * f64::from(rate) / 1000.).round() as u64;
                let mut stamps = stamps.lock().unwrap_or_else(PoisonError::into_inner);
                while stamps.waiting.front().is_some_and(|v| v.0 < index) {
                    stamps.waiting.pop_front();
                }
                let Some((_, stamp)) = stamps.waiting.pop_front() else {
                    bail!("more pictures came out than went in")
                };
                drop(stamps);
                worked.store(true, Ordering::Release);
                hall.show(*film, key, stamp, &data[5..])
            }
            _ => {}
        }
    }
}
#[cfg(test)]
pub mod tests {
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
    #[ignore = "needs Vulkan and ffmpeg"]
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
                window.upload(&[shade, 90, 200, 255].repeat((size[0] * size[1]) as usize))?;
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
    /// A window at rest is shown four times a second. Whole pictures of it come
    /// as often as of any other, whatever encodes them.
    #[test]
    #[ignore = "needs ffmpeg"]
    fn a_window_at_rest_has_whole_pictures() -> Result<()> {
        let mut worked = 0;
        for encoder in encoders() {
            let hall = Hall::new("Pxl", "", room(None), 0);
            let (_, mut media) = hall.watch();
            let name = encoder[2][1].clone();
            let mut out = Out {
                hall: hall.clone(),
                film: hall.film(),
                quality: Quality::default(),
                encoders: vec![encoder],
                tries: 0,
                running: None,
            };
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(5500) {
                if out
                    .encode(&[60; 640 * 360 * 4], [640, 360], hall.stamp())
                    .is_err()
                {
                    break;
                }
                std::thread::sleep(AGAIN)
            }
            let taken: Vec<_> = std::iter::from_fn(|| media.try_recv().ok()).collect();
            let kinds = taken.iter().filter_map(|m| Kind::of(&m.bytes));
            let whole = |(kind, rest): &(Kind, &[u8])| *kind == Kind::Picture && rest[0] == 1;
            let keys = kinds.filter(whole).count();
            eprintln!("{name}: {keys} whole of {}", taken.len());
            if taken.is_empty() {
                continue;
            }
            worked += 1;
            assert!((3..=4).contains(&keys), "{name}: {keys}")
        }
        assert!(worked > 0);
        Ok(())
    }
    /// The messages of a few seconds' film at two sizes, encoded here.
    pub fn sample() -> Result<Vec<Vec<u8>>> {
        let hall = Hall::new("Pxl", "", room(None), 0);
        let (_, mut media) = hall.watch();
        let quality = Quality {
            height: 360,
            rate: 30,
        };
        let mut out = Out {
            hall: hall.clone(),
            film: hall.film(),
            quality,
            encoders: encoders().split_off(encoders().len() - 1),
            tries: 0,
            running: None,
        };
        for (n, size) in [[640, 360], [480, 360]].into_iter().enumerate() {
            for i in 0..70u32 {
                let shade = [(i * 3) as u8, 90, 200, 255];
                let pixels = shade.repeat((size[0] * size[1]) as usize);
                out.encode(&pixels, size, (n as u64 * 100 + u64::from(i)) * 33_333)?
            }
            // Let it finish: an encoder that is dropped is stopped.
            std::thread::sleep(Duration::from_millis(700))
        }
        let taken = std::iter::from_fn(|| media.try_recv().ok());
        Ok(taken.map(|m| m.bytes.to_vec()).collect())
    }
}
