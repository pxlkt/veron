//! Captions for a lobby: `veron --captions-worker` writes down what several
//! people say at once, with dictation's models. A model follows one stream at
//! a time, and two would take twice the memory, so instead everyone takes
//! turns: what they have said since they last paused is read again whenever
//! there is more of it.
use super::{
    gate::{FRAME, Gate, RATE},
    worker::{Engine, complain, detector},
};
use crate::link::Link;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, Write},
    process::Command,
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};
use transcribe_cpp::{RunOptions, SessionOptions, TimestampKind, VadSession};

pub const FLAG: &str = "--captions-worker";
/// Only speech comes in, so when nothing does for this long they have paused.
const PAUSE: Duration = Duration::from_millis(900);
const IDLE: Duration = Duration::from_millis(100);
/// Who says nothing for this long is forgotten.
const GONE: Duration = Duration::from_secs(120);
/// This much more speech is worth reading it all again, and this is as much
/// as is read at once.
const STEP: usize = RATE * 6 / 10;
const LONGEST: usize = RATE * 14;

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    /// What this speaker says, 16000 samples a second.
    Hear(u16, Vec<i16>),
    Quit,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Message {
    /// What they have said since they last paused.
    Said(u16, String),
    /// There are no captions, and why.
    Failed(String),
}
pub type Worker = Link<Request, Message>;
pub fn spawn() -> Result<Worker> {
    // This very program, also after its file was replaced by a newer build.
    let mut command = Command::new("/proc/self/exe");
    if cfg!(test) {
        // Which is the tests, one of them a worker.
        let name = "dictation::captions::as_a_worker";
        command.args([name, "--exact", "--ignored", "--nocapture"]);
        command.env(FLAG, "");
    } else {
        command.arg(FLAG);
    }
    Link::spawn("captions", command, Request::Quit)
}
/// What someone has said since they last paused.
struct Speaker {
    id: u16,
    vad: Option<VadSession>,
    gate: Gate,
    /// Not yet a frame.
    coming: Vec<f32>,
    /// What is worth reading, and how much of it was the last time.
    speech: Vec<f32>,
    read: usize,
    /// What they said before that, if it was too long to read at once.
    before: String,
    heard: Instant,
    /// When it was last their turn.
    turn: Instant,
    paused: bool,
}
impl Speaker {
    fn new(id: u16) -> Self {
        let now = Instant::now();
        Self {
            id,
            vad: detector().map_err(|e| eprintln!("captions: {e}")).ok(),
            gate: Gate::default(),
            coming: vec![],
            speech: vec![],
            read: 0,
            before: String::new(),
            heard: now,
            turn: now,
            paused: false,
        }
    }
    fn hear(&mut self, samples: &[i16]) {
        self.heard = Instant::now();
        let samples = samples.iter().map(|v| *v as f32 / 32768.);
        self.coming.extend(samples);
        self.sort()
    }
    /// Keep what is speech.
    fn sort(&mut self) {
        let whole = self.coming.len() / FRAME * FRAME;
        for frame in self.coming[..whole].as_chunks::<FRAME>().0 {
            let score = self.vad.as_mut().and_then(|v| v.stream_feed(frame).ok());
            let score = score.and_then(|r| r.probs.first().copied());
            self.gate.push(frame.to_vec(), score)
        }
        self.coming.drain(..whole);
        self.speech.extend(self.gate.take(false));
        self.paused |= !self.speech.is_empty() && self.gate.idle()
    }
    /// Nothing has come for a while.
    fn pause(&mut self) {
        let some = !self.coming.is_empty();
        self.coming.resize(if some { FRAME } else { 0 }, 0.);
        self.sort();
        self.speech.extend(self.gate.take(true));
        self.gate = Gate::default();
        if let Some(vad) = &mut self.vad {
            vad.stream_reset()
        }
        self.paused = !self.speech.is_empty();
        if !self.paused {
            self.before.clear()
        }
    }
    /// Whether there is enough that is new.
    fn waits(&self) -> bool {
        self.paused || self.speech.len() >= self.read + STEP
    }
    /// Read it all again, as what comes later may change what was before. What
    /// is too long is read once and for all, up to where it is most quiet.
    fn write(&mut self, mut read: impl FnMut(&[f32]) -> Result<String>) -> Result<String> {
        self.turn = Instant::now();
        while self.speech.len() > LONGEST {
            let from = LONGEST / 2;
            let part = self.speech[from..LONGEST].chunks(FRAME);
            let loud = |v: &[f32]| v.iter().map(|v| v * v).sum::<f32>();
            let (i, _) = (part.map(loud).enumerate())
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or_default();
            let end = from + i * FRAME + FRAME / 2;
            let text = read(&self.speech[..end])?;
            self.before = join(&self.before, &text);
            self.speech.drain(..end);
        }
        self.read = self.speech.len();
        let text = join(&self.before, &read(&self.speech)?);
        if std::mem::take(&mut self.paused) {
            (self.read, self.before) = (0, String::new());
            self.speech.clear()
        }
        Ok(text)
    }
}
fn join(a: &str, b: &str) -> String {
    format!("{} {}", a.trim(), b.trim()).trim().into()
}
/// Write down what everyone says, one after the other, until asked to quit.
fn serve(requests: Receiver<Request>, mut tell: impl FnMut(Message)) -> Result<(), String> {
    let engine = Engine::load()?;
    let options = SessionOptions {
        n_threads: engine.threads,
        ..Default::default()
    };
    let session = engine.model.session_with(&options);
    let mut session = session.map_err(|e| format!("Captions do not start: {e}"))?;
    let run = RunOptions {
        timestamps: TimestampKind::None,
        ..Default::default()
    };
    let mut speakers: Vec<Speaker> = vec![];
    loop {
        let wait = if speakers.iter().any(Speaker::waits) {
            Duration::ZERO
        } else {
            IDLE
        };
        let mut next = match requests.recv_timeout(wait) {
            Ok(request) => Some(request),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        while let Some(request) = next {
            let Request::Hear(id, samples) = request else {
                return Ok(());
            };
            let known = speakers.iter().position(|s| s.id == id);
            let i = known.unwrap_or_else(|| {
                speakers.push(Speaker::new(id));
                speakers.len() - 1
            });
            speakers[i].hear(&samples);
            next = requests.try_recv().ok()
        }
        for s in &mut speakers {
            if s.heard.elapsed() > PAUSE && !s.paused {
                s.pause()
            }
        }
        speakers.retain(|s| s.heard.elapsed() < GONE);
        // Whoever has waited longest is next.
        let next = speakers
            .iter_mut()
            .filter(|s| s.waits())
            .min_by_key(|s| s.turn);
        if let Some(s) = next {
            match s.write(|pcm| Ok(session.run(pcm, &run)?.text)) {
                Ok(text) if text.is_empty() => {}
                Ok(text) => tell(Message::Said(s.id, text)),
                Err(e) => {
                    eprintln!("captions: {e:#}");
                    s.speech.clear();
                    (s.read, s.paused) = (0, false)
                }
            }
        }
    }
}
/// Serve requests on standard input until asked to quit or the desktop goes.
pub fn run() -> ! {
    complain();
    let (give, requests) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(request) = serde_json::from_str(&line) {
                let _ = give.send(request);
            }
        }
        let _ = give.send(Request::Quit);
    });
    let mut tell = |message: Message| {
        let mut out = std::io::stdout().lock();
        let line = serde_json::to_string(&message).expect("plain data");
        let _ = writeln!(out, "{line}").and_then(|_| out.flush());
    };
    if let Err(why) = serve(requests, &mut tell) {
        tell(Message::Failed(why))
    }
    // As in dictation, there is nothing left to tear down in order.
    unsafe { libc::_exit(0) }
}
#[test]
#[ignore = "for tests that need a worker"]
fn as_a_worker() {
    if std::env::var_os(FLAG).is_some() {
        run()
    }
}
/// Set VERON_SPEECH_SAMPLE to a 16 kHz mono 16-bit WAV. Two people say it, one
/// a little after the other.
#[test]
#[ignore = "speech models"]
fn two_people_at_once_are_told_apart() {
    let Some(samples) = super::recording() else {
        return;
    };
    let (give, requests) = mpsc::channel();
    let (tell, told) = mpsc::channel();
    let serving = std::thread::spawn(move || {
        serve(requests, |message| {
            let _ = tell.send((Instant::now(), message));
        })
    });
    let hears = |id, part: &[i16]| Request::Hear(id, part.to_vec());
    let began = Instant::now();
    // As it comes from a lobby, 20 ms at a time.
    for i in 0..samples.len() / 320 + 20 {
        let parts = |i: usize| samples.chunks(320).nth(i);
        if let Some(part) = parts(i) {
            give.send(hears(1, part)).unwrap()
        }
        if let Some(part) = i.checked_sub(20).and_then(parts) {
            give.send(hears(2, part)).unwrap()
        }
        let due = Duration::from_millis(20 * i as u64);
        std::thread::sleep(due.saturating_sub(began.elapsed()))
    }
    std::thread::sleep(Duration::from_secs(3));
    drop(give);
    serving.join().unwrap().unwrap();
    let said: Vec<_> = told.iter().collect();
    for (at, message) in &said {
        println!(
            "{:.1} s: {message:?}",
            at.duration_since(began).as_secs_f32()
        )
    }
    for who in [1, 2] {
        let last = said.iter().rev().find_map(|(_, m)| match m {
            Message::Said(id, text) if *id == who => Some(text),
            _ => None,
        });
        assert!(last.unwrap().split_whitespace().count() > 5, "{last:?}")
    }
}
