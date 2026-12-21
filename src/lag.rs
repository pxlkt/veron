//! End-to-end game input-to-headset lag measurement: a real Wayland client
//! paced by frame callbacks, reading a fake gamepad driven by `Player`,
//! rendered through `App` and taken by `Presenter` on a 90 Hz grid.
use crate::{
    App, gamepad, pace,
    scene::presenter,
    ui,
    vr::{
        headset::{Headset, Pace as HeadsetPace, Standing},
        stand_in::{LIBRARY, steam},
    },
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    os::{
        fd::{AsFd, AsRawFd, FromRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, Dispatch, EventQueue, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_buffer::{self, WlBuffer},
        wl_callback::{self, WlCallback},
        wl_compositor::WlCompositor,
        wl_registry::WlRegistry,
        wl_shm::{self, WlShm},
        wl_shm_pool::WlShmPool,
        wl_surface::WlSurface,
    },
};
use wayland_protocols::xdg::shell::client::{
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::{self, XdgToplevel},
    xdg_wm_base::{self, XdgWmBase},
};

const WIDTH: i32 = 64;
const HEIGHT: i32 = 64;
const STRIDE: i32 = WIDTH * 4;
const BUF_BYTES: usize = (STRIDE * HEIGHT) as usize;
const RING: usize = 4;

/// Deterministic PRNG so workloads and press schedules repeat cleanly.
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
}

/// Sleep until `target`, spinning only the final fraction of a millisecond so
/// simulated frame work is not distorted by OS timer slack.
fn wait_until(target: Instant) {
    let margin = Duration::from_micros(250);
    if let Some(nap) = target.checked_duration_since(Instant::now() + margin) {
        std::thread::sleep(nap);
    }
    while Instant::now() < target {
        std::hint::spin_loop();
    }
}

#[derive(Clone, Copy)]
enum Workload {
    Fixed(f64),
    /// 90% frames in [4, 9] ms, 10% overrunning a 90 Hz frame in [12, 15] ms.
    Jitter,
}
impl Workload {
    fn name(self) -> &'static str {
        match self {
            Self::Fixed(2.0) => "R=2ms",
            Self::Fixed(5.0) => "R=5ms",
            Self::Fixed(8.0) => "R=8ms",
            Self::Fixed(_) => "R=fixed",
            Self::Jitter => "jitter",
        }
    }
    fn next_ms(self, rng: &mut Rng) -> f64 {
        match self {
            Self::Fixed(ms) => ms,
            Self::Jitter => {
                if rng.unit() < 0.10 {
                    rng.range(12.0, 15.0)
                } else {
                    rng.range(4.0, 9.0)
                }
            }
        }
    }
}

struct FakePad(Arc<AtomicBool>);
impl gamepad::Device for FakePad {
    fn send(&mut self, pad: &gamepad::Pad) -> Result<()> {
        self.0
            .store(pad.pressed(gamepad::Xbox::A), Ordering::Release);
        Ok(())
    }
    fn rumble(&mut self, _: f32) -> Result<[f32; 2]> {
        Ok([0.; 2])
    }
}

/// Shared memory mapping for the fake game's Wayland buffers.
struct ShmMap {
    _file: File,
    ptr: *mut u8,
    len: usize,
}
// SAFETY: `ShmMap` owns the mapping exclusively and is never cloned or aliased.
unsafe impl Send for ShmMap {}
impl ShmMap {
    fn new(len: usize) -> Result<Self> {
        let fd = unsafe { libc::memfd_create(c"veron-lag-client".as_ptr(), libc::MFD_CLOEXEC) };
        ensure!(fd >= 0, "memfd_create failed");
        let file = File::from(unsafe { OwnedFd::from_raw_fd(fd) });
        file.set_len(len as u64)?;
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        ensure!(ptr != libc::MAP_FAILED, "mmap failed");
        Ok(Self {
            _file: file,
            ptr: ptr.cast(),
            len,
        })
    }
    fn fd(&self) -> std::os::fd::BorrowedFd<'_> {
        self._file.as_fd()
    }
    fn write_tag(&mut self, slot: usize, tag: u64) {
        let offset = slot * BUF_BYTES;
        let bytes = tag.to_ne_bytes();
        // SAFETY: `offset + 8 <= self.len` and no other Rust reference aliases this region.
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.ptr.add(offset), 8);
        }
    }
}
impl Drop for ShmMap {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.ptr.cast(), self.len);
        }
    }
}

struct GameClient {
    surface: WlSurface,
    _xdg_surface: XdgSurface,
    _toplevel: XdgToplevel,
    _pool: WlShmPool,
    buffers: Vec<WlBuffer>,
    busy: [bool; RING],
    shm: ShmMap,
    configured: bool,
    started: bool,
    seq: u32,
    pad_a: Arc<AtomicBool>,
    workload: Workload,
    rng: Rng,
    renders: Arc<Mutex<Vec<Duration>>>,
    /// Set when a frame callback fired and the client should render the next frame.
    frame_due: bool,
}
impl GameClient {
    fn commit_frame(&mut self, qh: &QueueHandle<Self>, render: bool) {
        let pad_a = self.pad_a.load(Ordering::Acquire);
        let actual_r = if render {
            let ms = self.workload.next_ms(&mut self.rng);
            let started = Instant::now();
            wait_until(started + Duration::from_secs_f64(ms * 1e-3));
            started.elapsed()
        } else {
            Duration::ZERO
        };
        self.seq += 1;
        {
            let mut renders = self.renders.lock().unwrap();
            if renders.len() <= self.seq as usize {
                renders.resize(self.seq as usize + 1, Duration::ZERO);
            }
            renders[self.seq as usize] = actual_r;
        }
        let slot = self
            .busy
            .iter()
            .position(|&b| !b)
            .unwrap_or((self.seq as usize) % RING);
        self.busy[slot] = true;
        let tag = (u64::from(self.seq) << 1) | u64::from(pad_a);
        self.shm.write_tag(slot, tag);
        self.surface.attach(Some(&self.buffers[slot]), 0, 0);
        self.surface.damage_buffer(0, 0, WIDTH, HEIGHT);
        self.surface.frame(qh, ());
        self.surface.commit();
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for GameClient {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as wayland_client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlCompositor, ()> for GameClient {
    fn event(
        _: &mut Self,
        _: &WlCompositor,
        _: <WlCompositor as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlShm, ()> for GameClient {
    fn event(
        _: &mut Self,
        _: &WlShm,
        _: wl_shm::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlShmPool, ()> for GameClient {
    fn event(
        _: &mut Self,
        _: &WlShmPool,
        _: <WlShmPool as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlSurface, ()> for GameClient {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        _: <WlSurface as wayland_client::Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
impl Dispatch<WlBuffer, usize> for GameClient {
    fn event(
        state: &mut Self,
        _: &WlBuffer,
        event: wl_buffer::Event,
        &slot: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_buffer::Event::Release) {
            state.busy[slot] = false;
        }
    }
}
impl Dispatch<WlCallback, ()> for GameClient {
    fn event(
        state: &mut Self,
        _: &WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(event, wl_callback::Event::Done { .. }) {
            state.frame_due = true;
        }
    }
}
impl Dispatch<XdgWmBase, ()> for GameClient {
    fn event(
        _: &mut Self,
        wm: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm.pong(serial);
        }
    }
}
impl Dispatch<XdgSurface, ()> for GameClient {
    fn event(
        state: &mut Self,
        xdg: &XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            xdg.ack_configure(serial);
            state.configured = true;
        }
    }
}
impl Dispatch<XdgToplevel, ()> for GameClient {
    fn event(
        _: &mut Self,
        _: &XdgToplevel,
        _: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

fn spawn_client(
    socket_path: PathBuf,
    pad_a: Arc<AtomicBool>,
    workload: Workload,
    seed: u64,
    renders: Arc<Mutex<Vec<Duration>>>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<Result<()>> {
    std::thread::Builder::new()
        .name("fake-game".into())
        .spawn(move || {
            let stream = UnixStream::connect(&socket_path)
                .with_context(|| format!("connect {}", socket_path.display()))?;
            let conn = Connection::from_socket(stream)?;
            let (globals, mut queue): (_, EventQueue<GameClient>) =
                registry_queue_init::<GameClient>(&conn)?;
            let qh = queue.handle();
            let compositor: WlCompositor = globals.bind(&qh, 1..=6, ())?;
            let shm: WlShm = globals.bind(&qh, 1..=1, ())?;
            let wm_base: XdgWmBase = globals.bind(&qh, 1..=6, ())?;
            let surface = compositor.create_surface(&qh, ());
            let xdg_surface = wm_base.get_xdg_surface(&surface, &qh, ());
            let toplevel = xdg_surface.get_toplevel(&qh, ());
            toplevel.set_app_id("steam_app_999".into());
            toplevel.set_title("Lag Test Game".into());
            surface.commit();

            let shm_map = ShmMap::new(BUF_BYTES * RING)?;
            let pool = shm.create_pool(shm_map.fd(), (BUF_BYTES * RING) as i32, &qh, ());
            let buffers: Vec<_> = (0..RING)
                .map(|i| {
                    pool.create_buffer(
                        (i * BUF_BYTES) as i32,
                        WIDTH,
                        HEIGHT,
                        STRIDE,
                        wl_shm::Format::Argb8888,
                        &qh,
                        i,
                    )
                })
                .collect();

            let mut client = GameClient {
                surface,
                _xdg_surface: xdg_surface,
                _toplevel: toplevel,
                _pool: pool,
                buffers,
                busy: [false; RING],
                shm: shm_map,
                configured: false,
                started: false,
                seq: 0,
                pad_a,
                workload,
                rng: Rng::new(seed),
                renders,
                frame_due: false,
            };
            conn.flush()?;

            while !stop.load(Ordering::Relaxed) {
                queue.dispatch_pending(&mut client)?;
                if client.configured && !client.started {
                    client.started = true;
                    client.commit_frame(&qh, false);
                    conn.flush()?;
                    continue;
                }
                if client.frame_due {
                    client.frame_due = false;
                    client.commit_frame(&qh, true);
                    conn.flush()?;
                    continue;
                }
                conn.flush()?;
                let Some(guard) = queue.prepare_read() else {
                    continue;
                };
                let mut pfd = libc::pollfd {
                    fd: guard.connection_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                let rc = unsafe { libc::poll(&mut pfd, 1, 20) };
                if rc > 0 && pfd.revents != 0 {
                    if let Err(e) = guard.read() {
                        let blocked = matches!(
                            &e,
                            wayland_client::backend::WaylandError::Io(io)
                                if io.kind() == std::io::ErrorKind::WouldBlock
                        );
                        if !blocked {
                            return Err(e.into());
                        }
                    }
                } else {
                    drop(guard);
                }
            }
            Ok(())
        })
        .expect("spawn fake-game")
}

struct RunStats {
    mean_ms: f64,
    p99_ms: f64,
    missed_pct: f64,
    presses: usize,
    beats: usize,
    missed_beats: usize,
}

fn measure_run(workload: Workload, run_idx: usize) -> Result<RunStats> {
    {
        let mut s = steam();
        s.server = Some(1);
        s.headset = true;
        s.game = false;
        s.quit = false;
        s.broken = false;
        s.hand = None;
        s.game_a = false;
    }
    let hpace = HeadsetPace {
        retry: Duration::from_millis(20),
        settle: Duration::from_millis(20),
        patience: Duration::from_secs(20),
    };
    let mut app = App::new(Some(|gpu| Headset::new(LIBRARY, gpu, hpace)))?;
    app.server.initial_size = Some(crate::geom::OUTPUT);

    let pad_a = Arc::new(AtomicBool::new(false));
    let controllers = app.backend.headset.as_ref().unwrap().controllers.pad();
    let pad_writer = pad_a.clone();
    app.server.registry.desktop.shell.game.open = Some(Box::new(move || {
        gamepad::player::Player::start(Box::new(FakePad(pad_writer.clone())), controllers.clone())
    }));

    let runtime_dir =
        PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR").context("missing XDG_RUNTIME_DIR")?);
    let socket_path = runtime_dir.join(app.socket.socket_name().context("no socket name")?);
    let renders = Arc::new(Mutex::new(vec![Duration::ZERO]));
    let stop_client = Arc::new(AtomicBool::new(false));
    let seed = 0x5EED_CAFE_0000_0001u64
        .wrapping_add((run_idx as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    let client_handle = spawn_client(
        socket_path,
        pad_a.clone(),
        workload,
        seed,
        renders.clone(),
        stop_client.clone(),
    );

    let start = Instant::now();
    let mut pace = pace::Pace::default();
    let mut screen = pace::ScreenPace::default();
    let mut ready_at: Option<Instant> = None;
    let mut explained = false;
    let mut recording_started: Option<Instant> = None;
    let mut press_handle: Option<JoinHandle<Vec<(Instant, bool)>>> = None;

    const WARMUP: Duration = Duration::from_millis(1500);
    const MEASURE: Duration = Duration::from_millis(5000);
    const PRESS_WINDOW: Duration = Duration::from_millis(4850);

    loop {
        let tick = Instant::now();
        app.frame(start.elapsed().as_millis() as _)?;

        if !explained && app.server.registry.desktop.shell.game.on() {
            ui::shell::click(&mut app.server.registry, ui::shell::Btn::Explained);
            explained = true;
        }

        if ready_at.is_none()
            && app.standing() == Standing::In
            && app.server.registry.desktop.shell.game.playing()
            && app.server.registry.desktop.shell.theater.screen.is_some()
            && renders.lock().unwrap().len() >= 10
        {
            ready_at = Some(Instant::now());
        }

        if let Some(ready) = ready_at {
            if recording_started.is_none() && ready.elapsed() >= WARMUP {
                presenter::PRESENTED.lock().unwrap().clear();
                presenter::RECORDING.store(true, Ordering::SeqCst);
                let started = Instant::now();
                recording_started = Some(started);
                let press_seed = seed ^ 0xA5A5_5A5A_1234_5678;
                press_handle = Some(
                    std::thread::Builder::new()
                        .name("fake-finger".into())
                        .spawn(move || {
                            let mut rng = Rng::new(press_seed);
                            let mut presses = vec![];
                            let mut state = false;
                            loop {
                                let gap = rng.range(55.0, 80.0);
                                let target = Instant::now() + Duration::from_secs_f64(gap * 1e-3);
                                if target >= started + PRESS_WINDOW {
                                    break;
                                }
                                wait_until(target);
                                state = !state;
                                let at = Instant::now();
                                steam().game_a = state;
                                presses.push((at, state));
                            }
                            presses
                        })
                        .expect("spawn fake-finger"),
                );
            }
            if let Some(rec) = recording_started
                && rec.elapsed() >= MEASURE
            {
                break;
            }
        } else {
            ensure!(
                start.elapsed() < Duration::from_secs(10),
                "timed out waiting for game client + headset"
            );
        }

        app.wait_between_ticks(start, tick, &mut pace, &mut screen, false)?;
    }

    presenter::RECORDING.store(false, Ordering::SeqCst);
    let presented = std::mem::take(&mut *presenter::PRESENTED.lock().unwrap());
    let presses = press_handle
        .expect("press thread started")
        .join()
        .expect("press thread panicked");
    stop_client.store(true, Ordering::Relaxed);
    client_handle.join().expect("client panicked")?;
    drop(app);
    {
        let mut s = steam();
        s.server = None;
        s.headset = false;
        s.game_a = false;
    }

    ensure!(
        presented.len() > 100,
        "too few beats recorded: {}",
        presented.len()
    );
    ensure!(
        presses.len() > 20,
        "too few presses recorded: {}",
        presses.len()
    );

    let missed_beats = presented
        .windows(2)
        .filter(|w| (w[1].1 >> 1) == (w[0].1 >> 1))
        .count();
    let missed_pct = missed_beats as f64 / (presented.len() - 1) as f64 * 100.0;

    let renders = renders.lock().unwrap();
    let mut lags = Vec::with_capacity(presses.len());
    for (idx, &(pressed_at, target_state)) in presses.iter().enumerate() {
        let next_press = presses.get(idx + 1).map(|p| p.0);
        let (beat_at, tag) = presented
            .iter()
            .copied()
            .find(|&(at, tag)| at >= pressed_at && ((tag & 1) != 0) == target_state)
            .with_context(|| format!("press {idx} ({target_state}) never observed"))?;
        if let Some(next) = next_press {
            ensure!(
                beat_at < next,
                "press {idx} response overlapped next press ({:?})",
                beat_at - pressed_at
            );
        }
        let seq = (tag >> 1) as usize;
        let r_ms = renders[seq].as_secs_f64() * 1e3;
        let total_ms = (beat_at - pressed_at).as_secs_f64() * 1e3;
        lags.push(total_ms - r_ms);
    }

    lags.sort_by(f64::total_cmp);
    let mean_ms = lags.iter().sum::<f64>() / lags.len() as f64;
    let p99_idx = ((lags.len() as f64 * 0.99).ceil() as usize)
        .saturating_sub(1)
        .min(lags.len() - 1);
    let p99_ms = lags[p99_idx];

    Ok(RunStats {
        mean_ms,
        p99_ms,
        missed_pct,
        presses: presses.len(),
        beats: presented.len(),
        missed_beats,
    })
}

/// Measure added lag from a random controller button press through `Player`,
/// a real vsynced Wayland game client, `App`, and `Presenter` at 90 Hz.
///
/// Run in release with `--nocapture`:
/// `cargo test --release measure_game_lag -- --ignored --nocapture`
#[test]
#[ignore = "measures game lag over 90 Hz stand-in"]
fn measure_game_lag() -> Result<()> {
    let runs: usize = std::env::var("VERON_LAG_RUNS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(3);
    let only = std::env::var("VERON_LAG_ONLY").ok();
    let workloads = [
        Workload::Fixed(2.0),
        Workload::Fixed(5.0),
        Workload::Fixed(8.0),
        Workload::Jitter,
    ];
    println!(
        "{:<8} {:>8} {:>8} {:>9}  (across {runs} runs)",
        "workload", "mean_ms", "p99_ms", "missed%"
    );
    for workload in workloads {
        if let Some(filter) = &only
            && workload.name() != filter
        {
            continue;
        }
        let mut means = vec![];
        let mut p99s = vec![];
        let mut misseds = vec![];
        for run in 0..runs {
            let stats = measure_run(workload, run)?;
            eprintln!(
                "  {:<8} run {}: mean={:.2}ms p99={:.2}ms missed={:.2}% ({}/{} beats, {} presses)",
                workload.name(),
                run + 1,
                stats.mean_ms,
                stats.p99_ms,
                stats.missed_pct,
                stats.missed_beats,
                stats.beats - 1,
                stats.presses,
            );
            means.push(stats.mean_ms);
            p99s.push(stats.p99_ms);
            misseds.push(stats.missed_pct);
        }
        let avg = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        println!(
            "{:<8} {:>8.2} {:>8.2} {:>8.2}%",
            workload.name(),
            avg(&means),
            avg(&p99s),
            avg(&misseds),
        );
    }
    Ok(())
}
