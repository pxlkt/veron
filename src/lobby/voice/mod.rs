//! Everyone in a lobby hears each other. The microphone goes through a filter
//! that knows voices from noise, and out as Opus while someone speaks. What
//! comes in is played from where whoever says it is (`space.rs`), in a place
//! that sounds as it looks (`acoustics.rs`).
pub mod acoustics;
mod mic;
mod mixer;
mod space;
mod streams;
use super::{due::Clock, wire::Room};
use crate::geom::Matrix;
use bytes::Bytes;
use pipewire as pw;
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};
/// Someone talking, with a pause at the end. Without a recording it only
/// sounds a little like it.
#[cfg(test)]
pub fn speech() -> Vec<f32> {
    let Some(samples) = crate::dictation::recording() else {
        return mic::tests::voice(10.);
    };
    let between = |v: &[i16; 2]| {
        let [a, b] = v.map(|v| v as f32 / 32768.);
        [a, a + (b - a) / 3., b + (a - b) / 3.]
    };
    let mut out: Vec<f32> = samples.array_windows().flat_map(between).collect();
    out.resize(out.len() + 4 * RATE as usize, 0.);
    out
}
#[cfg(test)]
pub use streams::Stage;
pub use streams::{fill, format};

pub const RATE: u32 = 48000;
/// Every packet is this many samples: 20 ms.
pub const PACKET: usize = RATE as usize / 50;
/// How far an ear is from the middle of the head, in meters, and how far sound
/// gets in a second.
const EAR: f32 = 0.0875;
const SOUND: f32 = 343.;

/// Where everyone is, and where that is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub listener: Option<Matrix>,
    pub speakers: Vec<(u16, Matrix)>,
    /// How loud some are to be, where that is not as they are.
    pub volumes: Vec<(u16, f32)>,
    pub place: Option<&'static str>,
}
impl Scene {
    pub fn in_room(room: Option<&Room>, part: usize) -> Self {
        Self {
            place: room.and_then(|r| acoustics::name(r, part)),
            ..Default::default()
        }
    }
}
/// Hears what each speaker says, 16000 samples a second.
pub type Tap = Arc<dyn Fn(u16, &[f32]) + Send + Sync>;
pub enum Order {
    /// 20 ms of what they say.
    Hear(u16, Bytes),
    /// 10 ms of the film's sound, and its stamp.
    Film(i64, Bytes),
    Scene(Scene),
    Muted(bool),
    /// Have this hear everyone too, or no longer.
    Tap(Option<Tap>),
    Quit,
}
/// Whatever brings voices has one of these, and the film's sound comes with
/// them.
#[derive(Clone)]
pub struct Ears {
    orders: pw::channel::Sender<Order>,
    /// Nobody listens any more, and what is sent would wait forever.
    deaf: Arc<AtomicBool>,
    /// When the film is due.
    pub clock: Clock,
}
impl Ears {
    fn send(&self, order: Order) {
        if !self.deaf.load(Ordering::Relaxed) {
            let _ = self.orders.send(order);
        }
    }
    pub fn hear(&self, id: u16, said: Bytes) {
        self.send(Order::Hear(id, said))
    }
    pub fn film(&self, stamp: i64, opus: Bytes) {
        self.send(Order::Film(stamp, opus))
    }
}
/// What the interface shows of it.
#[derive(Default)]
pub struct Told {
    /// Who is speaking, and how loud, 0 to 1.
    pub levels: HashMap<u16, f32>,
    pub trouble: Option<String>,
}
type Shared = Arc<Mutex<Told>>;
fn lock(told: &Shared) -> MutexGuard<'_, Told> {
    told.lock().unwrap_or_else(PoisonError::into_inner)
}
/// Says what the microphone hears, 20 ms at a time.
pub type Mouth = Box<dyn Fn(Bytes) + Send>;
pub struct Voice {
    orders: pw::channel::Sender<Order>,
    waiting: Option<pw::channel::Receiver<Order>>,
    deaf: Arc<AtomicBool>,
    clock: Clock,
    told: Shared,
    scene: Scene,
    muted: bool,
    thread: Option<JoinHandle<()>>,
    #[cfg(test)]
    pub stage: Stage,
}
impl Default for Voice {
    fn default() -> Self {
        let (orders, waiting) = pw::channel::channel();
        Self {
            orders,
            waiting: Some(waiting),
            deaf: Default::default(),
            clock: Default::default(),
            told: Default::default(),
            scene: Default::default(),
            muted: false,
            thread: None,
            #[cfg(test)]
            stage: Stage::default(),
        }
    }
}
impl Voice {
    pub fn ears(&self) -> Ears {
        Ears {
            orders: self.orders.clone(),
            deaf: self.deaf.clone(),
            clock: self.clock.clone(),
        }
    }
    /// Open the microphone and play what comes. We are `own`.
    pub fn start(&mut self, own: u16, mouth: Mouth) {
        let Some(orders) = self.waiting.take() else {
            return;
        };
        let (told, clock) = (self.told.clone(), self.clock.clone());
        let deaf = self.deaf.clone();
        #[cfg(test)]
        let stage = self.stage.clone();
        self.thread = Some(std::thread::spawn(move || {
            #[cfg(not(test))]
            let over = streams::run(own, mouth, orders, told.clone(), clock);
            #[cfg(test)]
            let over = streams::rehearse(own, mouth, orders, told.clone(), clock, stage);
            deaf.store(true, Ordering::Relaxed);
            if let Err(e) = over {
                eprintln!("lobby: voices: {e:#}");
                lock(&told).trouble = Some("Voices need PipeWire".into())
            }
        }));
    }
    /// Have them speak this loud, and nobody else.
    #[cfg(test)]
    pub fn pretend(&self, levels: &[(u16, f32)]) {
        lock(&self.told).levels = levels.iter().copied().collect()
    }
    pub fn scene(&mut self, scene: Scene) {
        if self.scene != scene {
            self.scene = scene.clone();
            let _ = self.orders.send(Order::Scene(scene));
        }
    }
    pub fn mute(&mut self, muted: bool) {
        if std::mem::replace(&mut self.muted, muted) != muted {
            let _ = self.orders.send(Order::Muted(muted));
        }
    }
    pub fn tap(&self, tap: Option<Tap>) {
        let _ = self.orders.send(Order::Tap(tap));
    }
    pub fn told(&self) -> MutexGuard<'_, Told> {
        lock(&self.told)
    }
}
impl Drop for Voice {
    fn drop(&mut self) {
        let _ = self.orders.send(Order::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
/// How loud these samples are.
fn loud(samples: &[f32]) -> f32 {
    let sum: f32 = samples.iter().map(|v| v * v).sum();
    (sum / samples.len().max(1) as f32).sqrt()
}
/// The same as it is shown: 1 is someone speaking up.
fn shown(loud: f32) -> f32 {
    (loud / 0.12).min(1.).sqrt()
}
/// A third of the samples, without what they cannot hold.
struct Third {
    taps: [f32; Self::TAPS],
    past: Vec<f32>,
}
impl Default for Third {
    fn default() -> Self {
        use std::f32::consts::{PI, TAU};
        let middle = (Self::TAPS - 1) as f32 / 2.;
        let mut taps = std::array::from_fn(|i| {
            let x = i as f32 - middle;
            let edge = 2. * 7200. / RATE as f32;
            let sinc = if x == 0. {
                edge
            } else {
                (PI * edge * x).sin() / (PI * x)
            };
            sinc * (0.5 - 0.5 * (TAU * i as f32 / (Self::TAPS - 1) as f32).cos())
        });
        let sum: f32 = taps.iter().sum();
        taps = taps.map(|v| v / sum);
        Self {
            taps,
            past: vec![0.; Self::TAPS - 1],
        }
    }
}
impl Third {
    const TAPS: usize = 63;
    fn pass(&mut self, samples: &[f32]) -> Vec<f32> {
        self.past.extend(samples);
        let out = (self.past.windows(Self::TAPS).step_by(3))
            .map(|w| w.iter().zip(&self.taps).map(|(a, b)| a * b).sum())
            .collect();
        self.past.drain(..samples.len());
        out
    }
}
#[test]
fn a_third_keeps_what_it_can_hold() {
    let tone = |hz: f32| {
        let mut third = Third::default();
        let samples: Vec<f32> = (0..PACKET * 10)
            .map(|i| (i as f32 * hz * std::f32::consts::TAU / RATE as f32).sin())
            .collect();
        let out: Vec<f32> = samples.chunks(PACKET).flat_map(|v| third.pass(v)).collect();
        assert_eq!(out.len(), samples.len() / 3);
        loud(&out[100..])
    };
    assert!((tone(1000.) - 0.707).abs() < 0.01);
    assert!(tone(10000.) < 0.01)
}
