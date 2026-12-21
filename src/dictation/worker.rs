//! The speech process: `veron --dictation-worker`. It owns the microphone
//! and the models, so loading and inference never stall a frame and a fault
//! in the native engine cannot take the desktop down with it.
//!
//! Parakeet streams through transcribe.cpp on the best device. Silero
//! filters silence on the CPU, and the model detects the language.
use super::{
    Message, Request,
    gate::{FRAME, Gate, RATE},
};
use crate::link::Link;
use anyhow::Result;
use std::{
    collections::VecDeque,
    io::{BufRead, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::Duration,
};
use transcribe_cpp::{
    Backend, DeviceType, ExtSlot, Model, ModelOptions, ParakeetBufferedStreamOptions, RunOptions,
    Session, SessionOptions, StreamExtension, StreamOptions, TimestampKind, VadSession,
    VadSessionOptions, sys::TRANSCRIBE_EXT_KIND_PARAKEET_BUFFERED_STREAM,
};

pub const FLAG: &str = "--dictation-worker";
/// The models `veron --get-speech` downloads.
const MODEL: (&str, &str) = ("VERON_SPEECH_MODEL", "parakeet-unified-en-0.6b-Q8_0.gguf");
const VAD: (&str, &str) = ("VERON_SPEECH_VAD", "silero-vad-v6.2-F32.gguf");
/// The models leave memory after this long without dictation.
const UNLOAD_AFTER: Duration = Duration::from_secs(300);
/// A smaller window finalizes sooner at several times the compute, which
/// only a discrete GPU absorbs.
const LOW_LATENCY_MS: i32 = 560;
/// A microphone peak this loud fills the level indicator.
const FULL_LEVEL: f32 = 0.3;

pub type Worker = Link<Request, Message>;
pub fn spawn() -> Result<Worker> {
    // This very program, also after its file was replaced by a newer build.
    let mut command = Command::new("/proc/self/exe");
    command.arg(FLAG);
    Link::spawn("dictation", command, Request::Quit)
}
fn path((variable, file): (&str, &str)) -> PathBuf {
    std::env::var_os(variable)
        .map_or_else(|| crate::files::user("speech").join(file), PathBuf::from)
}

/// A failure as the user is told it, short enough for a notice, with the
/// particulars in the log.
fn fault(told: &str, detail: impl std::fmt::Display) -> String {
    eprintln!("dictation: {told}: {detail}");
    told.into()
}

enum Input {
    Request(Request),
    /// One frame from the microphone opened under this number.
    Frame(u64, Vec<f32>),
    Ended(u64),
}
struct Engine {
    model: Model,
    /// Silero, when its model is there.
    vad: Option<VadSession>,
    threads: i32,
    stream: StreamOptions,
}
impl Engine {
    fn load() -> Result<Self, String> {
        let file = path(MODEL);
        if !file.is_file() {
            let hint = format!(
                "get it with veron --get-speech, or set {} to a GGUF file",
                MODEL.0
            );
            return Err(fault("Run veron --get-speech to use dictation", hint));
        }
        let cpu = ModelOptions {
            backend: Backend::Cpu,
            ..Default::default()
        };
        let model = Model::load(&file)
            .or_else(|e| {
                eprintln!("dictation: {e}; trying the CPU");
                Model::load_with(&file, &cpu)
            })
            .map_err(|e| fault("The speech model did not load", e))?;
        let streams = model.capabilities().is_ok_and(|c| c.supports_streaming);
        if !streams {
            return Err(fault("This speech model cannot stream", file.display()));
        }
        let discrete = model
            .device()
            .is_ok_and(|d| d.device_type == DeviceType::Gpu);
        let buffered = model.accepts_ext(
            ExtSlot::Stream,
            TRANSCRIBE_EXT_KIND_PARAKEET_BUFFERED_STREAM,
        );
        let low_latency = StreamExtension::ParakeetBuffered(ParakeetBufferedStreamOptions {
            left_ms: None,
            chunk_ms: Some(LOW_LATENCY_MS),
            right_ms: Some(LOW_LATENCY_MS),
        });
        let family = (discrete && buffered).then_some(low_latency);
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let vad = Self::detector(&cpu)
            .map_err(|e| eprintln!("dictation: no silence filtering: {e}"))
            .ok();
        eprintln!("dictation: {} on {}", file.display(), model.backend());
        Ok(Self {
            model,
            vad,
            threads: cores.min((cores / 2).max(2)) as i32,
            stream: StreamOptions {
                family,
                ..Default::default()
            },
        })
    }
    fn detector(cpu: &ModelOptions) -> Result<VadSession, String> {
        let text = |e: transcribe_cpp::Error| e.to_string();
        let model = Model::load_with(path(VAD), cpu).map_err(text)?;
        let info = model.vad_info().map_err(text)?;
        if (info.sample_rate as usize, info.frame_samples as usize) != (RATE, FRAME) {
            return Err("unsupported frame size".into());
        }
        model
            .vad_session_with(&VadSessionOptions { n_threads: 1 })
            .map_err(text)
    }
    /// The chance that this frame is speech, or none once the detector fails.
    fn score(&mut self, frame: &[f32]) -> Option<f32> {
        match self.vad.as_mut()?.stream_feed(frame) {
            Ok(result) if result.probs.len() == 1 => Some(result.probs[0]),
            other => {
                let why = other.map_or_else(|e| e.to_string(), |_| "frames out of step".into());
                eprintln!("dictation: silence filtering stopped: {why}");
                self.vad = None;
                None
            }
        }
    }
}
/// The microphone's stream: services/microphones.py knows it by its name, and
/// it does not take over a mute remembered from another app's.
const STREAM: &str = r#"{ node.name = "veron-dictation", state.restore-props = false }"#;
/// The default PipeWire source as 16 kHz mono frames.
struct Microphone {
    child: Child,
    id: u64,
}
impl Microphone {
    fn open(id: u64, frames: Sender<Input>) -> Result<Self, String> {
        let latency = format!("{}ms", FRAME * 1000 / RATE);
        let rate = RATE.to_string();
        let mut child = Command::new("pw-cat")
            .args(["--record", "--raw", "--format", "f32", "--channels", "1"])
            .args(["--rate", &rate, "--latency", &latency])
            .args(["--media-role", "Communication"])
            .args(["--properties", STREAM, "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| fault("No microphone without pw-cat", e))?;
        let mut audio = child.stdout.take().expect("piped");
        std::thread::spawn(move || {
            let mut bytes = [0; FRAME * 4];
            while audio.read_exact(&mut bytes).is_ok() {
                let (samples, _) = bytes.as_chunks::<4>();
                let frame = samples.iter().map(|b| f32::from_le_bytes(*b)).collect();
                if frames.send(Input::Frame(id, frame)).is_err() {
                    return;
                }
            }
            let _ = frames.send(Input::Ended(id));
        });
        Ok(Self { child, id })
    }
}
impl Drop for Microphone {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
/// How a recording ended.
#[derive(Debug, PartialEq)]
enum End {
    Stopped,
    Quit,
    /// The microphone went away.
    Lost,
}
struct Service<Out: FnMut(Message)> {
    inputs: Receiver<Input>,
    /// Inputs that arrived while the recognizer was busy.
    queue: VecDeque<Input>,
    engine: Option<Engine>,
    out: Out,
}
impl<Out: FnMut(Message)> Service<Out> {
    fn caught_up(&mut self) -> bool {
        self.queue.extend(self.inputs.try_iter());
        self.queue.is_empty()
    }
    /// The next input, waiting at most `wait` for it, or for as long as it takes.
    fn next(&mut self, wait: Option<Duration>) -> Result<Input, RecvTimeoutError> {
        match (self.queue.pop_front(), wait) {
            (Some(input), _) => Ok(input),
            (None, Some(wait)) => self.inputs.recv_timeout(wait),
            (None, None) => self
                .inputs
                .recv()
                .map_err(|_| RecvTimeoutError::Disconnected),
        }
    }
    fn serve(&mut self, frames: &Sender<Input>) {
        let mut recordings = 0;
        loop {
            match self.next(Some(UNLOAD_AFTER)) {
                Ok(Input::Request(Request::Start)) => {
                    recordings += 1;
                    match self.record(recordings, frames) {
                        Ok(End::Stopped) => (self.out)(Message::Stopped),
                        Ok(End::Quit) => return,
                        Ok(End::Lost) => (self.out)(Message::Failed {
                            message: "The microphone stopped".into(),
                        }),
                        Err(message) => (self.out)(Message::Failed { message }),
                    }
                }
                Ok(Input::Request(Request::Quit)) | Err(RecvTimeoutError::Disconnected) => return,
                // A stop with nothing recording, or a closed microphone's last frames.
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => self.engine = None,
            }
        }
    }
    fn record(&mut self, id: u64, frames: &Sender<Input>) -> Result<End, String> {
        if self.engine.is_none() {
            (self.out)(Message::Loading);
            self.engine = Some(Engine::load()?)
        }
        let microphone = Microphone::open(id, frames.clone())?;
        (self.out)(Message::Listening);
        self.listen(microphone.id)
    }
    /// Recognize frames numbered `id` until asked to stop or they run out.
    /// Every pause ends an utterance, so its text is final without waiting
    /// for more speech.
    fn listen(&mut self, id: u64) -> Result<End, String> {
        let text = |e: transcribe_cpp::Error| fault("Speech recognition failed", e);
        let engine = self.engine.as_mut().expect("loaded");
        if let Some(vad) = &mut engine.vad {
            vad.stream_reset()
        }
        let options = SessionOptions {
            n_threads: engine.threads,
            ..Default::default()
        };
        let mut session: Session = engine.model.session_with(&options).map_err(text)?;
        let run = RunOptions {
            timestamps: TimestampKind::None,
            ..Default::default()
        };
        let stream_options = engine.stream.clone();
        let mut gate = Gate::default();
        loop {
            let mut stream = session.stream(&run, &stream_options).map_err(text)?;
            let mut heard = false;
            let end = loop {
                let input = self.next(None).map_err(|_| "The desktop went away")?;
                let engine = self.engine.as_mut().expect("loaded");
                let end = match input {
                    Input::Frame(from, frame) if from == id => {
                        let peak = frame.iter().fold(0f32, |a, v| a.max(v.abs()));
                        (self.out)(Message::Level {
                            value: (peak / FULL_LEVEL).min(1.),
                        });
                        let speech = engine.score(&frame);
                        gate.push(frame, speech);
                        None
                    }
                    Input::Ended(from) if from == id => Some(End::Lost),
                    Input::Request(Request::Stop) => Some(End::Stopped),
                    Input::Request(Request::Quit) => Some(End::Quit),
                    _ => None,
                };
                // Recognize once per batch of frames, not once per frame.
                if end.is_none() && !self.caught_up() {
                    continue;
                }
                let pcm = gate.take(end.is_some());
                if !pcm.is_empty() {
                    heard = true;
                    let update = stream.feed(&pcm).map_err(text)?;
                    if update.committed_changed || update.tentative_changed {
                        let text = stream.text();
                        (self.out)(Message::Text {
                            committed: text.committed,
                            tentative: text.tentative,
                        })
                    }
                }
                if end.is_some() || heard && gate.idle() {
                    break end;
                }
            };
            if heard {
                stream.finalize().map_err(text)?;
                (self.out)(Message::Final {
                    text: stream.text().full,
                })
            }
            if let Some(end) = end {
                return Ok(end);
            }
        }
    }
}
/// The engine's warnings and errors go to standard error; its running
/// commentary on buffers and shaders is dropped.
struct Complaints;
impl log::Log for Complaints {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() <= log::Level::Warn
    }
    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            eprintln!("dictation: {}", record.args())
        }
    }
    fn flush(&self) {}
}
/// Serve requests on standard input until asked to quit or the desktop goes.
pub fn run() -> ! {
    if log::set_logger(&Complaints).is_ok() {
        log::set_max_level(log::LevelFilter::Warn)
    }
    transcribe_cpp::init_logging();
    let (frames, inputs) = mpsc::channel();
    let requests = frames.clone();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            match serde_json::from_str(&line) {
                Ok(request) => {
                    let _ = requests.send(Input::Request(request));
                }
                Err(e) => eprintln!("dictation: {e}: {line}"),
            }
        }
        let _ = requests.send(Input::Request(Request::Quit));
    });
    let mut service = Service {
        inputs,
        queue: Default::default(),
        engine: None,
        out: |message| {
            let mut out = std::io::stdout().lock();
            let line = serde_json::to_string(&message).expect("plain data");
            let _ = writeln!(out, "{line}").and_then(|_| out.flush());
        },
    };
    service.serve(&frames);
    // Tearing the engine down at exit can fault while the GPU is still
    // working, and there is nothing left to save.
    unsafe { libc::_exit(0) }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Set VERON_SPEECH_SAMPLE to a 16 kHz mono 16-bit WAV to run the real
    /// models over it, the way frames arrive from the microphone.
    #[test]
    #[ignore = "speech models"]
    fn transcribes_a_recording() {
        let Ok(sample) = std::env::var("VERON_SPEECH_SAMPLE") else {
            println!("skipped: VERON_SPEECH_SAMPLE is not set");
            return;
        };
        let bytes = std::fs::read(sample).unwrap();
        let data = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
        let (samples, _) = bytes[data..].as_chunks::<2>();
        let pcm: Vec<f32> = samples
            .iter()
            .map(|b| i16::from_le_bytes(*b) as f32 / 32768.)
            .collect();
        let (frames, inputs) = mpsc::channel();
        for frame in pcm.as_chunks::<FRAME>().0 {
            frames.send(Input::Frame(1, frame.to_vec())).unwrap()
        }
        frames.send(Input::Request(Request::Stop)).unwrap();
        let mut said = vec![];
        let mut service = Service {
            inputs,
            queue: Default::default(),
            engine: Some(Engine::load().unwrap()),
            out: |message| match message {
                Message::Level { .. } => {}
                other => said.push(other),
            },
        };
        assert_eq!(service.listen(1), Ok(End::Stopped));
        let backend = service.engine.as_ref().unwrap().model.backend();
        drop(service);
        let text: Vec<_> = said
            .iter()
            .filter_map(|m| match m {
                Message::Final { text } => Some(text.trim()),
                _ => None,
            })
            .collect();
        println!("{backend}: {text:?}");
        assert!(text.concat().split_whitespace().count() > 3, "{said:?}")
    }
}
