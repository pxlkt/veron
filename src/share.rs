//! A picture for other apps to show, of a window or of the user's whole view
//! (scene/cast.rs), as a PipeWire video stream. Whoever draws it asks the GPU
//! for a copy when it has changed, and all
//! the rest happens on the stream's own thread: waiting for the copy and
//! handing it out. Who may have it is for the user to say (ui/shell/share.rs),
//! and the app learns the stream's number from the companion
//! (services/sharing.py).
use crate::vulkan::{Gpu, Readback, Texture};
use anyhow::{Context, Result};
use pipewire as pw;
use pw::spa::{
    self,
    param::{
        ParamType,
        format::{FormatProperties, MediaSubtype, MediaType},
        video::{VideoFormat, VideoInfoRaw},
    },
    pod::{Pod, Property, Value, object, property},
    utils::{Direction, Fraction, Rectangle, SpaTypes},
};
use std::{
    cell::RefCell,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
/// A picture this often at most, a little under a sixtieth of a second, so
/// that windows that draw at 60 Hz lose none.
const PERIOD: Duration = Duration::from_millis(15);
/// The picture of a window at rest is handed out again this often. An app that
/// has only just come may have missed it.
const AGAIN: Duration = Duration::from_millis(250);
/// The most pixels in a picture. Larger windows are shared smaller.
const MOST: f32 = 2560. * 1440.;
const STRIDE: usize = 4;

/// The size that a window of `size` pixels is shared at: even, as video
/// encoders want it.
fn fit(size: [u32; 2]) -> [u32; 2] {
    let area = size[0] as f32 * size[1] as f32;
    let scale = (MOST / area).sqrt().min(1.);
    size.map(|v| ((v as f32 * scale / 2.).round() as u32 * 2).max(2))
}
enum Order {
    Picture(Readback),
    Quit,
}
/// What the stream tells of itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Told {
    /// Apps can have it now, by these numbers.
    Ready { node: u32, serial: u64 },
    /// It is over, and will not come back.
    Ended,
}
pub struct Stream {
    orders: pw::channel::Sender<Order>,
    /// Copies that were handed out, to use again.
    spare: mpsc::Receiver<Readback>,
    told: mpsc::Receiver<Told>,
    /// Whether the stream is still at the last picture it was given.
    busy: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    pub size: [u32; 2],
    last: Option<Instant>,
    /// The window has changed since the last picture.
    stale: bool,
}
impl Stream {
    pub fn new(window: [u32; 2]) -> Self {
        let (orders, taken) = pw::channel::channel();
        let (give, spare) = mpsc::channel();
        let (tell, told) = mpsc::channel();
        let busy = Arc::new(AtomicBool::new(false));
        let (size, done) = (fit(window), busy.clone());
        let thread = std::thread::spawn(move || {
            if let Err(e) = run(size, taken, give, tell.clone(), done) {
                eprintln!("sharing: {e:#}")
            }
            let _ = tell.send(Told::Ended);
        });
        Self {
            orders,
            spare,
            told,
            busy,
            thread: Some(thread),
            size,
            last: None,
            stale: true,
        }
    }
    /// Whether it is time for another picture.
    pub fn due(&self) -> bool {
        let rested = self.last.is_none_or(|at| at.elapsed() >= PERIOD);
        rested && !self.busy.load(Ordering::Acquire)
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
        if !self.stale || !self.due() {
            return Ok(());
        }
        self.size = fit([part[2] - part[0], part[3] - part[1]].map(|v| v.max(1) as u32));
        let spare = (self.spare.try_iter()).find(|r| r.size == self.size);
        let mut picture = match spare {
            Some(r) => r,
            None => Readback::new(gpu, self.size)?,
        };
        picture.shrink(window, part)?;
        self.busy.store(true, Ordering::Release);
        self.last = Some(Instant::now());
        self.stale = false;
        let _ = self.orders.send(Order::Picture(picture));
        Ok(())
    }
    pub fn told(&self) -> Option<Told> {
        self.told.try_recv().ok()
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Quit);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
/// The stream's thread's side.
struct Out {
    /// What the stream offers, and what the app on the other end has taken.
    offered: [u32; 2],
    taken: Option<VideoInfoRaw>,
    streaming: bool,
    /// The newest picture, which an app that comes later starts with.
    latest: Option<Readback>,
    give: mpsc::Sender<Readback>,
    tell: mpsc::Sender<Told>,
    announced: bool,
    /// A picture was handed out since the last look.
    pushed: bool,
}
impl Out {
    fn picture(&mut self, stream: &pw::stream::Stream, mut picture: Readback) -> Result<()> {
        picture.land()?;
        let size = picture.size;
        if let Some(old) = self.latest.replace(picture) {
            let _ = self.give.send(old);
        }
        if size != self.offered {
            // The window has another size: agree on that first.
            self.offered = size;
            self.taken = None;
            let format = formats(size);
            stream.update_params(&mut [pod(&format)?])?;
        }
        self.push(stream)
    }
    /// Hand out the newest picture.
    fn push(&mut self, stream: &pw::stream::Stream) -> Result<()> {
        let (Some(picture), Some(format), true) = (&self.latest, &self.taken, self.streaming)
        else {
            return Ok(());
        };
        if [format.size().width, format.size().height] != picture.size {
            return Ok(());
        }
        // An app that is behind misses one.
        let Some(mut buffer) = stream.dequeue_buffer() else {
            return Ok(());
        };
        let row = picture.size[0] as usize * STRIDE;
        let len = row * picture.size[1] as usize;
        if let Some(data) = buffer.datas_mut().first_mut() {
            let room = data.data().filter(|room| room.len() >= len);
            let filled = room.is_some();
            if let Some(room) = room {
                picture.read(|pixels| copy(&pixels[..len], &mut room[..len], format.format()))?
            }
            let chunk = data.chunk_mut();
            *chunk.offset_mut() = 0;
            *chunk.stride_mut() = row as i32;
            *chunk.size_mut() = if filled { len as u32 } else { 0 }
        }
        drop(buffer);
        self.pushed = true;
        if stream.is_driving() {
            stream.trigger_process()?
        }
        Ok(())
    }
}
/// The picture is BGRA already. Apps that want red first get that.
fn copy(from: &[u8], to: &mut [u8], format: VideoFormat) {
    to.copy_from_slice(from);
    if matches!(format, VideoFormat::RGBx | VideoFormat::RGBA) {
        for pixel in to.as_chunks_mut::<STRIDE>().0 {
            pixel.swap(0, 2)
        }
    }
}
fn bytes(object: spa::pod::Object) -> Result<Vec<u8>> {
    let out = std::io::Cursor::new(vec![]);
    let (out, _) = spa::pod::serialize::PodSerializer::serialize(out, &Value::Object(object))?;
    Ok(out.into_inner())
}
fn pod(bytes: &[u8]) -> Result<&Pod> {
    Pod::from_bytes(bytes).context("a parameter does not read back")
}
/// What the stream can be had as, at this size.
fn formats([width, height]: [u32; 2]) -> Vec<u8> {
    bytes(object!(
        SpaTypes::ObjectParamFormat,
        ParamType::EnumFormat,
        property!(FormatProperties::MediaType, Id, MediaType::Video),
        property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRx,
            VideoFormat::BGRx,
            VideoFormat::BGRA,
            VideoFormat::RGBx,
            VideoFormat::RGBA
        ),
        property!(
            FormatProperties::VideoSize,
            Rectangle,
            Rectangle { width, height }
        ),
        // It comes when the window changes, 60 times a second at most.
        property!(
            FormatProperties::VideoFramerate,
            Fraction,
            Fraction { num: 0, denom: 1 }
        ),
        property!(
            FormatProperties::VideoMaxFramerate,
            Choice,
            Range,
            Fraction,
            Fraction { num: 60, denom: 1 },
            Fraction { num: 1, denom: 1 },
            Fraction { num: 60, denom: 1 }
        ),
    ))
    .expect("a format can be written")
}
/// Memory for pictures of the size agreed on, which PipeWire shares out.
fn buffers(size: Rectangle) -> Vec<u8> {
    let stride = size.width as i32 * STRIDE as i32;
    let memory = (1 << spa::sys::SPA_DATA_MemFd) | (1 << spa::sys::SPA_DATA_MemPtr);
    let count = spa::utils::Choice(
        spa::utils::ChoiceFlags::empty(),
        spa::utils::ChoiceEnum::Range {
            default: 4,
            min: 2,
            max: 8,
        },
    );
    let kinds = spa::utils::Choice(
        spa::utils::ChoiceFlags::empty(),
        spa::utils::ChoiceEnum::Flags {
            default: memory,
            flags: vec![memory],
        },
    );
    let entry = |key, value| Property {
        key,
        flags: spa::pod::PropertyFlags::empty(),
        value,
    };
    bytes(spa::pod::Object {
        type_: spa::sys::SPA_TYPE_OBJECT_ParamBuffers,
        id: spa::sys::SPA_PARAM_Buffers,
        properties: vec![
            entry(
                spa::sys::SPA_PARAM_BUFFERS_buffers,
                Value::Choice(spa::pod::ChoiceValue::Int(count)),
            ),
            entry(spa::sys::SPA_PARAM_BUFFERS_blocks, Value::Int(1)),
            entry(
                spa::sys::SPA_PARAM_BUFFERS_size,
                Value::Int(stride * size.height as i32),
            ),
            entry(spa::sys::SPA_PARAM_BUFFERS_stride, Value::Int(stride)),
            entry(
                spa::sys::SPA_PARAM_BUFFERS_dataType,
                Value::Choice(spa::pod::ChoiceValue::Int(kinds)),
            ),
        ],
    })
    .expect("buffers can be described")
}
fn run(
    size: [u32; 2],
    orders: pw::channel::Receiver<Order>,
    give: mpsc::Sender<Readback>,
    tell: mpsc::Sender<Told>,
    busy: Arc<AtomicBool>,
) -> Result<()> {
    pw::init();
    let main = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main, None)?;
    let core = context.connect_rc(None)?;
    let stream = pw::stream::StreamRc::new(
        core.clone(),
        "veron-share",
        pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Video",
            *pw::keys::MEDIA_CATEGORY => "Source",
            *pw::keys::MEDIA_ROLE => "Screen",
            *pw::keys::MEDIA_CLASS => "Stream/Output/Video",
            *pw::keys::NODE_DESCRIPTION => "Shared from veron",
        },
    )?;
    let out = Rc::new(RefCell::new(Out {
        offered: size,
        taken: None,
        streaming: false,
        latest: None,
        give,
        tell,
        announced: false,
        pushed: false,
    }));
    let report = |r: Result<()>| {
        if let Err(e) = r {
            eprintln!("sharing: {e:#}")
        }
    };
    let quit = main.downgrade();
    let _heard = stream
        .add_local_listener_with_user_data(out.clone())
        .state_changed(move |stream, out, _, state| {
            use pw::stream::StreamState::*;
            let mut out = out.borrow_mut();
            out.streaming = state == Streaming;
            if state == Paused && !out.announced {
                let serial = stream.properties().get("object.serial");
                if let Some(serial) = serial.and_then(|v| v.parse().ok()) {
                    out.announced = true;
                    let node = stream.node_id();
                    let _ = out.tell.send(Told::Ready { node, serial });
                }
            }
            if matches!(state, Error(_) | Unconnected)
                && let Some(main) = quit.upgrade()
            {
                main.quit()
            }
        })
        .param_changed(move |stream, out, id, param| {
            if id != ParamType::Format.as_raw() {
                return;
            }
            let mut info = VideoInfoRaw::new();
            let mut out = out.borrow_mut();
            out.taken = param.and_then(|p| info.parse(p).ok()).map(|_| info);
            if out.taken.is_some() {
                let wanted = buffers(info.size());
                report(pod(&wanted).and_then(|p| Ok(stream.update_params(&mut [p])?)))
            }
        })
        .add_buffer(|_, _, _| {})
        .register()?;
    stream.connect(
        Direction::Output,
        None,
        pw::stream::StreamFlags::DRIVER | pw::stream::StreamFlags::MAP_BUFFERS,
        &mut [pod(&formats(size))?],
    )?;
    let (quit, held, given) = (main.downgrade(), stream.clone(), out.clone());
    let _orders = orders.attach(main.loop_(), move |order| match order {
        Order::Picture(picture) => {
            report(given.borrow_mut().picture(&held, picture));
            busy.store(false, Ordering::Release)
        }
        Order::Quit => {
            if let Some(main) = quit.upgrade() {
                main.quit()
            }
        }
    });
    let (held, resting) = (stream.clone(), out.clone());
    let again = main.loop_().add_timer(move |_| {
        let mut out = resting.borrow_mut();
        if !std::mem::take(&mut out.pushed) {
            report(out.push(&held))
        }
    });
    again.update_timer(Some(AGAIN), Some(AGAIN)).into_result()?;
    main.run();
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_window_is_shared_at_its_size_or_the_most_there_is() {
        assert_eq!(fit([1280, 801]), [1280, 802]);
        assert_eq!(fit([1, 1]), [2, 2]);
        let [w, h] = fit([3840, 2160]);
        assert_eq!([w, h], [2560, 1440]);
        let [w, h] = fit([1000, 9000]);
        assert!(w as f32 * h as f32 <= MOST * 1.01 && h / w == 9);
    }
    #[test]
    fn red_comes_first_for_apps_that_want_it() {
        let from = [1, 2, 3, 4, 5, 6, 7, 8];
        let mut to = [0; 8];
        copy(&from, &mut to, VideoFormat::BGRx);
        assert_eq!(to, from);
        copy(&from, &mut to, VideoFormat::RGBA);
        assert_eq!(to, [3, 2, 1, 4, 7, 6, 5, 8]);
    }
    /// Another program takes the stream and saves what it sees: a window at
    /// rest, then one of another size.
    #[test]
    #[ignore = "needs Vulkan, PipeWire and GStreamer"]
    fn another_app_sees_the_window() -> Result<()> {
        let gpu = Gpu::new()?;
        let mut window = Texture::new(&gpu, [320, 240])?;
        // Red on the left, blue on the right, and a rim that is not shared.
        let paint = |w: usize, h: usize| -> Vec<u8> {
            (0..w * h)
                .flat_map(|i| match i % w {
                    x if x < 10 => [0, 255, 0, 255],
                    x if x < w / 2 => [255, 0, 0, 255],
                    _ => [0, 0, 255, 255],
                })
                .collect()
        };
        window.upload(&paint(320, 240))?;
        let mut stream = Stream::new([300, 240]);
        let start = Instant::now();
        let serial = loop {
            anyhow::ensure!(start.elapsed() < Duration::from_secs(5), "never ready");
            match stream.told() {
                Some(Told::Ready { serial, .. }) => break serial,
                Some(Told::Ended) => anyhow::bail!("no stream"),
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        stream.feed(&gpu, &window, [10, 0, 310, 240], true)?;
        let dir = std::env::temp_dir().join(format!("veron-share-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let _tidy = scopeguard::guard(dir.clone(), |d| {
            let _ = std::fs::remove_dir_all(d);
        });
        for (n, size) in [[300, 240], [600, 400]].into_iter().enumerate() {
            if n == 1 {
                window = Texture::new(&gpu, [640, 400])?;
                window.upload(&paint(640, 400))?;
                // The next picture is due only after a while.
                std::thread::sleep(PERIOD);
                stream.feed(&gpu, &window, [10, 0, 610, 400], true)?;
                std::thread::sleep(Duration::from_millis(100))
            }
            let file = dir.join(format!("{n}.rgb"));
            let status = std::process::Command::new("timeout")
                .args(["10", "gst-launch-1.0", "-q", "pipewiresrc"])
                .arg(format!("target-object={serial}"))
                .args(["num-buffers=1", "!", "videoconvert", "!"])
                .args(["video/x-raw,format=RGB", "!", "filesink"])
                .arg(format!("location={}", file.display()))
                .status()?;
            anyhow::ensure!(status.success(), "{status}");
            let seen = std::fs::read(&file)?;
            let [w, h] = size;
            // Rows are padded to four bytes.
            let row = (w * 3usize).next_multiple_of(4);
            assert_eq!(seen.len(), row * h, "picture {n}");
            let at = |x: usize| &seen[row * (h / 2) + x * 3..][..3];
            assert_eq!((at(5), at(w - 5)), (&[255, 0, 0][..], &[0, 0, 255][..]))
        }
        Ok(())
    }
}
