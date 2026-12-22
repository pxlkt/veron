//! The thread that draws the scene for the headset. It sleeps on the
//! headset's frame clock, takes the latest scene the compositor described
//! and draws it for both eyes from where the head and hands are by then.
use super::{
    Scene, View,
    cast::{Audience, Cast},
    draw,
    models::Models,
};
use crate::{
    capture::{self, Image, Shot},
    geom::Pose,
    pace::{self, Beat},
    vr::scene::SceneApp,
    vulkan::{Gpu, Raster, Viewport},
};
use anyhow::Result;
use std::{
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

/// Lag measurement hook: records `(taken_at, screen_tag)` on each beat.
#[cfg(test)]
pub static RECORDING: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
pub static PRESENTED: Mutex<Vec<(Instant, u64)>> = Mutex::new(Vec::new());

/// Textures per eye. SteamVR is still reading the one just submitted while
/// the next is drawn.
const RING: usize = 3;
/// Between looks while SteamVR has no frame for this application.
const IDLE: Duration = Duration::from_millis(20);

/// A screenshot to take: the scene it is of, and the corners of its frame
/// in the room.
type Order = (Arc<Scene>, [[f32; 3]; 4]);
pub enum Event {
    /// A screenshot, or why there is none.
    Shot(Result<Image>),
    /// Drawing stopped for good.
    Ended(anyhow::Error),
}
pub struct Presenter {
    latest: Arc<Mutex<Option<Arc<Scene>>>>,
    beat: Arc<Mutex<Option<Beat>>>,
    audience: Arc<Mutex<Audience>>,
    orders: mpsc::Sender<Order>,
    events: mpsc::Receiver<Event>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}
impl Drop for Presenter {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
impl Presenter {
    /// `aims` are the pose actions of the left and right hand.
    pub fn start(vr: SceneApp, gpu: Arc<Gpu>, aims: [u64; 2]) -> Result<Self> {
        let latest = Arc::new(Mutex::new(None));
        let beat = Arc::new(Mutex::new(None));
        let audience = Arc::new(Mutex::new(vec![]));
        let (orders, ordered) = mpsc::channel();
        let (tell, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let stage = Stage {
            vr,
            gpu,
            aims,
            latest: latest.clone(),
            beat: beat.clone(),
            audience: audience.clone(),
            ordered,
            tell: tell.clone(),
            stop: stop.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("scene".into())
            .spawn(move || {
                if let Err(e) = stage.run() {
                    let _ = tell.send(Event::Ended(e));
                }
            })?;
        Ok(Self {
            latest,
            beat,
            audience,
            orders,
            events,
            stop,
            thread: Some(thread),
        })
    }
    /// The scene to draw from now on.
    pub fn show(&self, scene: Arc<Scene>) {
        *self.latest.lock().unwrap_or_else(PoisonError::into_inner) = Some(scene)
    }
    /// The headset's clock, once it has asked for a picture.
    pub fn beat(&self) -> Option<Beat> {
        *self.beat.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Show the whole view to these from now on. Their streams end on this
    /// thread, not on the one that draws.
    pub fn cast(&self, to: &Audience) {
        let mut audience = self.audience.lock().unwrap_or_else(PoisonError::into_inner);
        let same =
            audience.len() == to.len() && audience.iter().zip(to).all(|(a, b)| Arc::ptr_eq(a, b));
        if !same {
            let gone = std::mem::replace(&mut *audience, to.clone());
            // A stream takes a moment to end, which must not hold up drawing.
            drop(audience);
            drop(gone)
        }
    }
    /// Photograph `scene` through the left eye, cropped to the frame with
    /// these corners. The picture comes back as an `Event`.
    pub fn shoot(&self, scene: Arc<Scene>, corners: [[f32; 3]; 4]) {
        // A thread that has ended has said so, and that is acted on.
        let _ = self.orders.send((scene, corners));
    }
    pub fn event(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
}
/// An eye's textures in turn, so one is free while SteamVR holds another.
struct Ring {
    views: Vec<Viewport>,
    next: usize,
}
impl Ring {
    fn new(raster: &Arc<Raster>) -> Result<Self> {
        Ok(Self {
            views: (0..RING)
                .map(|_| Viewport::new(raster))
                .collect::<Result<_>>()?,
            next: 0,
        })
    }
    fn next(&mut self) -> Result<&mut Viewport> {
        let count = self.views.len();
        let mut pick = None;
        for step in 0..count {
            let i = (self.next + step) % count;
            if self.views[i].texture.ready()? {
                pick = Some(i);
                break;
            }
        }
        // All busy: the oldest is the first to come free.
        let i = pick.unwrap_or(self.next);
        self.views[i].texture.wait()?;
        self.next = (i + 1) % count;
        Ok(&mut self.views[i])
    }
}
/// What the thread works with.
struct Stage {
    vr: SceneApp,
    gpu: Arc<Gpu>,
    aims: [u64; 2],
    latest: Arc<Mutex<Option<Arc<Scene>>>>,
    beat: Arc<Mutex<Option<Beat>>>,
    audience: Arc<Mutex<Audience>>,
    ordered: mpsc::Receiver<Order>,
    tell: mpsc::Sender<Event>,
    stop: Arc<AtomicBool>,
}
impl Stage {
    fn run(self) -> Result<()> {
        let Self { vr, gpu, .. } = &self;
        let size = vr.size()?;
        let raster = Raster::new(gpu, size)?;
        let mut rings = [Ring::new(&raster)?, Ring::new(&raster)?];
        let mut models = Models::default();
        let mut cast = Cast::default();
        let mut developing: Vec<Shot> = vec![];
        eprintln!("scene: drawing {}×{} per eye", size[0], size[1]);
        while !self.stop.load(Ordering::Relaxed) {
            let frame = vr.wait()?;
            if frame.is_some() {
                let beat = Beat {
                    at: Instant::now(),
                    period: vr.period().unwrap_or(pace::FRAME),
                };
                *self.beat.lock().unwrap_or_else(PoisonError::into_inner) = Some(beat)
            }
            // Taken only now: the compositor times it for this moment.
            let scene = (self.latest.lock())
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            let (Some(frame), Some(scene)) = (frame, scene) else {
                std::thread::sleep(IDLE);
                continue;
            };
            #[cfg(test)]
            if RECORDING.load(Ordering::Relaxed) {
                PRESENTED
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((Instant::now(), scene.screen_tag));
            }
            // Over the dashboard SteamVR draws its own controllers.
            let props = if scene.controllers && vr.draws_controllers() {
                models.props(vr, gpu, &frame.controllers)
            } else {
                vec![]
            };
            let beams = scene.beams(self.aims.map(|action| vr.aim(action)));
            let seconds = scene.seconds();
            let mut left = None;
            for (i, ring) in rings.iter_mut().enumerate() {
                let eye = vr.eye(i)?;
                let view = View {
                    pose: Pose(frame.head).then(eye.to_head),
                    fov: eye.fov,
                };
                left.get_or_insert(view);
                let viewport = ring.next()?;
                draw(viewport, &view, &scene, seconds, &props, &beams)?;
                vr.submit(i, &mut viewport.texture)?
            }
            // What others see is not worth the user's own view.
            let seen = (&*scene, &props[..], &beams[..]);
            if let Err(e) = cast.show(gpu, &self.audience, frame.head, seen) {
                eprintln!("sharing the view: {e:#}")
            }
            let left = left.expect("two eyes");
            // As sharp as the eye itself sees it.
            let density = size[0] as f32 / (left.fov[1] - left.fov[0]);
            for (scene, corners) in self.ordered.try_iter() {
                let shot = capture::crop(&left, density, &corners)
                    .ok_or_else(|| anyhow::anyhow!("the frame is out of view"))
                    .and_then(|crop| Shot::take(gpu, &scene, &left, &crop));
                match shot {
                    Ok(shot) => developing.push(shot),
                    Err(e) => drop(self.tell.send(Event::Shot(Err(e)))),
                }
            }
            developing.retain_mut(|shot| match shot.developed().transpose() {
                None => true,
                Some(image) => {
                    let _ = self.tell.send(Event::Shot(image));
                    false
                }
            });
        }
        Ok(())
    }
}
