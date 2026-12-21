//! Plays game mode's pad on a thread of its own, so what the hands do
//! reaches the game within a few milliseconds, however long a frame of the
//! compositor takes. A game that uploads a rumble effect waits in the kernel
//! until it is taken, so that is served here too.
use super::{Controls, Device, Layer, map};
use anyhow::Result;
use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Reads the controllers now. `None` while the game does not have them.
pub type Controllers = Arc<dyn Fn() -> Option<Controls> + Send + Sync>;
/// Between looks at the controllers, as a wired Xbox pad reports.
const EVERY: Duration = Duration::from_millis(4);

#[derive(Default)]
struct Shared {
    /// The mapping, or `None` for a pad at rest.
    layer: Option<Layer>,
    motors: [f32; 2],
    stop: bool,
    failed: Option<anyhow::Error>,
}
/// The pad, which is there as long as this is.
pub struct Player {
    shared: Arc<Mutex<Shared>>,
    thread: Option<JoinHandle<()>>,
}
fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}
impl Player {
    pub fn start(mut device: Box<dyn Device>, controllers: Controllers) -> Result<Self> {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let ours = shared.clone();
        let thread = std::thread::Builder::new()
            .name("gamepad".into())
            .spawn(move || {
                if let Err(e) = play(&mut *device, &controllers, &ours) {
                    lock(&ours).failed = Some(e)
                }
            })?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }
    /// Map the controllers this way from now on, or let the pad rest.
    pub fn set(&self, layer: Option<Layer>) {
        lock(&self.shared).layer = layer
    }
    /// How hard the game runs each motor now, or why the pad has stopped.
    pub fn motors(&self) -> Result<[f32; 2]> {
        let mut s = lock(&self.shared);
        s.failed.take().map_or(Ok(s.motors), Err)
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        lock(&self.shared).stop = true;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
fn play(device: &mut dyn Device, controllers: &Controllers, shared: &Mutex<Shared>) -> Result<()> {
    let start = Instant::now();
    loop {
        let (layer, stop) = {
            let s = lock(shared);
            (s.layer, s.stop)
        };
        if stop {
            return Ok(());
        }
        let played = layer.and_then(|layer| Some(map(layer, &controllers()?)));
        device.send(&played.unwrap_or_default())?;
        let motors = device.rumble(start.elapsed().as_secs_f32())?;
        lock(shared).motors = motors;
        device.wait(EVERY)?
    }
}
