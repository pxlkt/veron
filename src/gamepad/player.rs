//! Plays game mode's pad on a thread of its own, so what the hands do
//! reaches the game within a couple of milliseconds, however long a frame of
//! the compositor takes, and can also be refreshed right before a game's
//! frame begins. A game that uploads a rumble effect waits in the kernel
//! until it is taken, so that is served here too.
use super::{Controls, Device, Layer, map};
use anyhow::{Context, Result};
use std::{
    io::{ErrorKind, Read, Write},
    os::fd::AsRawFd,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Reads the controllers now. `None` while the game does not have them.
pub type Controllers = Arc<dyn Fn() -> Option<Controls> + Send + Sync>;
/// Between periodic looks at the controllers, for games that read the pad
/// outside their frame callback.
const EVERY: Duration = Duration::from_millis(2);
/// Upper bound on waiting for an on-demand refresh, so a stalled VR runtime
/// never holds up the compositor thread.
const REFRESH_LIMIT: Duration = Duration::from_millis(1);

#[derive(Default)]
struct Shared {
    /// The mapping, or `None` for a pad at rest.
    layer: Option<Layer>,
    motors: [f32; 2],
    stop: bool,
    failed: Option<anyhow::Error>,
    /// Incremented to ask for an immediate read; `done` catches up once that
    /// read has been sent to the device.
    wanted: u64,
    done: u64,
}
/// The pad, which is there as long as this is.
pub struct Player {
    shared: Arc<Mutex<Shared>>,
    ready: Arc<Condvar>,
    wake: std::io::PipeWriter,
    thread: Option<JoinHandle<()>>,
}
fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}
fn set_nonblock(fd: i32) -> Result<()> {
    // SAFETY: `fd` is a live pipe end owned by `Player`.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        anyhow::ensure!(flags >= 0, "fcntl F_GETFL failed");
        anyhow::ensure!(
            libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) >= 0,
            "fcntl F_SETFL failed"
        );
    }
    Ok(())
}
impl Player {
    pub fn start(mut device: Box<dyn Device>, controllers: Controllers) -> Result<Self> {
        let (sleep, wake) = std::io::pipe().context("gamepad wake pipe")?;
        set_nonblock(sleep.as_raw_fd())?;
        set_nonblock(wake.as_raw_fd())?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let ready = Arc::new(Condvar::new());
        let ours = shared.clone();
        let notify = ready.clone();
        let thread = std::thread::Builder::new()
            .name("gamepad".into())
            .spawn(move || {
                if let Err(e) = play(&mut *device, &controllers, &ours, &notify, sleep) {
                    let mut s = lock(&ours);
                    s.failed = Some(e);
                    s.done = s.wanted;
                    notify.notify_all();
                }
            })?;
        Ok(Self {
            shared,
            ready,
            wake,
            thread: Some(thread),
        })
    }
    /// Map the controllers this way from now on, or let the pad rest.
    pub fn set(&self, layer: Option<Layer>) {
        lock(&self.shared).layer = layer
    }
    /// Poll the controllers and write to the pad right now, waiting briefly
    /// for the write to finish. Called just before the game's frame callback
    /// so it starts with fresh input.
    pub fn refresh(&self) {
        let target = {
            let mut s = lock(&self.shared);
            if s.layer.is_none() || s.stop || s.failed.is_some() {
                return;
            }
            s.wanted += 1;
            s.wanted
        };
        let _ = (&self.wake).write_all(&[1]);
        let deadline = Instant::now() + REFRESH_LIMIT;
        let mut s = lock(&self.shared);
        while s.done < target && !s.stop && s.failed.is_none() {
            let Some(left) = deadline.checked_duration_since(Instant::now()) else {
                break;
            };
            let (guard, timeout) = self
                .ready
                .wait_timeout(s, left)
                .unwrap_or_else(PoisonError::into_inner);
            s = guard;
            if timeout.timed_out() {
                break;
            }
        }
    }
    /// How hard the game runs each motor now, or why the pad has stopped.
    pub fn motors(&self) -> Result<[f32; 2]> {
        let mut s = lock(&self.shared);
        s.failed.take().map_or(Ok(s.motors), Err)
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        {
            let mut s = lock(&self.shared);
            s.stop = true;
            self.ready.notify_all();
        }
        let _ = (&self.wake).write_all(&[0]);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
fn wait(device: &dyn Device, sleep: &mut std::io::PipeReader, longest: Duration) -> Result<()> {
    let mut fds = [
        libc::pollfd {
            fd: sleep.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: device.fd().map_or(-1, |fd| fd.as_raw_fd()),
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    let count = if fds[1].fd >= 0 { 2 } else { 1 };
    let ts = libc::timespec {
        tv_sec: longest.as_secs() as libc::time_t,
        tv_nsec: longest.subsec_nanos() as libc::c_long,
    };
    // SAFETY: `fds[..count]` are live `pollfd` entries and `ts` is valid.
    if unsafe { libc::ppoll(fds.as_mut_ptr(), count, &ts, std::ptr::null()) } < 0 {
        let e = std::io::Error::last_os_error();
        if e.kind() != ErrorKind::Interrupted {
            return Err(e).context("gamepad poll");
        }
    }
    if fds[0].revents & libc::POLLIN != 0 {
        let mut buf = [0u8; 64];
        loop {
            match sleep.read(&mut buf) {
                Ok(0) => break,
                Ok(_) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e).context("gamepad wake read"),
            }
        }
    }
    Ok(())
}
fn play(
    device: &mut dyn Device,
    controllers: &Controllers,
    shared: &Mutex<Shared>,
    ready: &Condvar,
    mut sleep: std::io::PipeReader,
) -> Result<()> {
    let start = Instant::now();
    loop {
        let (layer, stop, wanted) = {
            let s = lock(shared);
            (s.layer, s.stop, s.wanted)
        };
        if stop {
            return Ok(());
        }
        let played = layer.and_then(|layer| Some(map(layer, &controllers()?)));
        device.send(&played.unwrap_or_default())?;
        let motors = device.rumble(start.elapsed().as_secs_f32())?;
        {
            let mut s = lock(shared);
            s.motors = motors;
            if wanted > s.done {
                s.done = wanted;
                ready.notify_all();
            }
            // Another refresh arrived while we were reading: loop at once.
            if s.wanted > s.done || s.stop {
                continue;
            }
        }
        wait(device, &mut sleep, EVERY)?
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::gamepad::{Pad, Quest, Xbox};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Record(Arc<AtomicBool>);
    impl Device for Record {
        fn send(&mut self, pad: &Pad) -> Result<()> {
            self.0.store(pad.pressed(Xbox::A), Ordering::Release);
            Ok(())
        }
        fn rumble(&mut self, _: f32) -> Result<[f32; 2]> {
            Ok([0.; 2])
        }
    }
    #[test]
    fn refresh_delivers_a_press_without_waiting_for_the_poll_period() -> Result<()> {
        let pressed = Arc::new(AtomicBool::new(false));
        let seen = Arc::new(AtomicBool::new(false));
        let src = pressed.clone();
        let controllers: Controllers = Arc::new(move || {
            let mut c = Controls::default();
            if src.load(Ordering::Acquire) {
                c.set(Quest::A, [1., 0.]);
            }
            Some(c)
        });
        let player = Player::start(Box::new(Record(seen.clone())), controllers)?;
        player.set(Some(Layer::Base));
        player.refresh();
        assert!(!seen.load(Ordering::Acquire));

        let start = Instant::now();
        pressed.store(true, Ordering::Release);
        player.refresh();
        let took = start.elapsed();
        assert!(seen.load(Ordering::Acquire), "refresh delivered the press");
        assert!(took < EVERY, "refresh took {took:?}");
        Ok(())
    }
}
