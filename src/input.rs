use crate::{
    compositor::Server,
    gamepad::{Controls, Kind, Quest, player},
    registry::{Action, Event, Id, Matrix},
};
use anyhow::{Context, Result, ensure};
use openvr_sys::*;
use smithay::{
    backend::input::{Axis, AxisSource, ButtonState},
    desktop::WindowSurfaceType,
    input::pointer::{AxisFrame, ButtonEvent, MotionEvent},
    reexports::wayland_server::Resource,
    utils::SERIAL_COUNTER,
};
use std::{
    ffi::CString,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

#[derive(Default, Clone, Copy)]
pub struct Sample {
    /// Where each hand's laser points, steadied by `Steady`.
    pub poses: [Option<Matrix>; 2],
    /// Where each hand really is this frame, which the drawn laser starts
    /// from.
    pub hands: [Option<Matrix>; 2],
    /// Each hand's stick, right and down.
    pub sticks: [[f32; 2]; 2],
    /// The one pushed farther, and the hand it is in.
    pub scroll: [f32; 2],
    pub stick: Option<usize>,
    /// How far each hand's fingers are curled, from the thumb on, where the
    /// controller can tell.
    pub curls: [Option<[f32; 5]>; 2],
    /// Whether it feels each of them, rather than guess from what is held.
    pub feels: [bool; 2],
    pub grips: [bool; 2],
    /// Each hand's trigger.
    pub clicks: [bool; 2],
    /// The radial menu's button, per hand.
    pub radial: [bool; 2],
    /// By `Action`. Click is either trigger, Grab either grip, Radial either
    /// hand's button.
    pub buttons: [bool; Action::ALL.len()],
}
impl Sample {
    /// Scroll with whichever of the sticks is pushed farther.
    pub fn scrolls(&mut self) {
        (self.scroll, self.stick) = ([0.; 2], None);
        for (hand, [x, y]) in self.sticks.into_iter().enumerate() {
            let [a, b] = self.scroll;
            if x.hypot(y) > a.hypot(b) {
                (self.scroll, self.stick) = ([x, y], Some(hand))
            }
        }
    }
}
/// The desktop's inputs, in `/actions/desktop/in/`: two poses and the stick
/// come first, then one boolean action per `Action`.
const DESKTOP: [&str; BUTTONS + Action::ALL.len()] = [
    "left",
    "right",
    "turn_scroll",
    "click",
    "voice",
    "radial",
    "taskbar",
    "grab",
    "face",
    "run",
];
const BUTTONS: usize = 3;
/// The way to the controllers while veron is in the headset. The desktop
/// reads them each frame and game mode's pad far more often, each with an
/// update of its own, so only one at a time is let in.
#[derive(Clone, Default)]
pub struct Controllers(Arc<Mutex<Option<Actions>>>);
impl Controllers {
    /// What reads them, or nothing before SteamVR's function tables go.
    pub fn set(&self, actions: Option<Actions>) {
        *self.lock() = actions
    }
    fn lock(&self) -> MutexGuard<'_, Option<Actions>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// This frame's input, and whether the game gets the controllers from
    /// here on. `None` out of the headset.
    pub fn poll(&self, game: bool) -> Option<Result<Sample>> {
        self.lock().as_mut().map(|a| a.poll(game))
    }
    pub fn pulse(&self, hand: usize, pulse: [f32; 4]) -> Result<()> {
        self.lock()
            .as_ref()
            .map_or(Ok(()), |a| a.pulse(hand, pulse))
    }
    /// For game mode's pad. A read that fails is a pad at rest: `poll` finds
    /// the same trouble, and leaves the headset over it.
    pub fn pad(&self) -> player::Controllers {
        let controllers = self.clone();
        Arc::new(move || controllers.lock().as_ref()?.controls().ok()?)
    }
}
pub struct Actions {
    api: &'static VR_IVRInput_FnTable,
    set: u64,
    handles: [u64; DESKTOP.len()],
    /// Game mode's set, and its inputs in `Quest::ALL` order.
    game: u64,
    pad: [u64; Quest::ALL.len()],
    /// Whether game mode's set is active too.
    playing: bool,
    hands: [u64; 2],
    haptic: u64,
    /// What tells of each hand's fingers.
    fingers: [u64; 2],
}
fn check(code: EVRInputError, op: &str) -> Result<()> {
    ensure!(code == 0, "SteamVR Input {op} failed ({code})");
    Ok(())
}
fn sample_status(code: EVRInputError, op: &str) -> Result<()> {
    // Optional actions can have no data while a controller is disconnected.
    if code == EVRInputError_VRInputError_NoData {
        return Ok(());
    }
    check(code, op)
}
impl Actions {
    pub fn new(api: &'static VR_IVRInput_FnTable) -> Result<Self> {
        let path = CString::new(
            crate::files::at("actions/actions.json")
                .into_os_string()
                .into_encoded_bytes(),
        )?;
        let set_handle = |name: &str| -> Result<u64> {
            let path = CString::new(name)?;
            let mut h = 0;
            check(
                unsafe {
                    api.GetActionSetHandle
                        .context("missing GetActionSetHandle")?(
                        path.as_ptr().cast_mut(), &mut h
                    )
                },
                name,
            )?;
            Ok(h)
        };
        let action = |name: &str| -> Result<u64> {
            let path = CString::new(name)?;
            let mut h = 0;
            check(
                unsafe {
                    api.GetActionHandle.context("missing GetActionHandle")?(
                        path.as_ptr().cast_mut(),
                        &mut h,
                    )
                },
                name,
            )?;
            Ok(h)
        };
        let mut hands = [0; 2];
        unsafe {
            check(
                api.SetActionManifestPath
                    .context("missing SetActionManifestPath")?(
                    path.as_ptr().cast_mut()
                ),
                "manifest",
            )?;
            for (hand, path) in hands
                .iter_mut()
                .zip([c"/user/hand/left", c"/user/hand/right"])
            {
                check(
                    api.GetInputSourceHandle
                        .context("missing GetInputSourceHandle")?(
                        path.as_ptr().cast_mut(), hand
                    ),
                    "hand source",
                )?;
            }
        }
        let mut handles = [0; DESKTOP.len()];
        for (h, name) in handles.iter_mut().zip(DESKTOP) {
            *h = action(&format!("/actions/desktop/in/{name}"))?
        }
        let mut pad = [0; Quest::ALL.len()];
        for (h, q) in pad.iter_mut().zip(Quest::ALL) {
            *h = action(&format!("/actions/game/in/{}", q.action()))?
        }
        Ok(Self {
            api,
            set: set_handle("/actions/desktop")?,
            handles,
            game: set_handle("/actions/game")?,
            pad,
            playing: false,
            hands,
            haptic: action("/actions/desktop/out/haptic")?,
            fingers: [
                action("/actions/desktop/in/left_fingers")?,
                action("/actions/desktop/in/right_fingers")?,
            ],
        })
    }
    fn pulse(&self, hand: usize, [delay, duration, hz, amp]: [f32; 4]) -> Result<()> {
        unsafe {
            check(
                self.api.TriggerHapticVibrationAction.context("haptics")?(
                    self.haptic,
                    delay,
                    duration,
                    hz,
                    amp,
                    self.hands[hand],
                ),
                "haptic",
            )
        }
    }
    /// A boolean action, from either hand or only from `hand`.
    fn digital(&self, handle: u64, hand: Option<usize>) -> Result<bool> {
        let mut b: InputDigitalActionData_t = unsafe { std::mem::zeroed() };
        sample_status(
            unsafe {
                self.api
                    .GetDigitalActionData
                    .context("missing GetDigitalActionData")?(
                    handle,
                    &mut b,
                    size_of_val(&b) as _,
                    hand.map_or(0, |i| self.hands[i]),
                )
            },
            "button",
        )?;
        Ok(b.bActive && b.bState)
    }
    /// A vector or single-axis action, from either hand or only from `hand`;
    /// inactive reads as zero.
    fn analog(&self, handle: u64, hand: Option<usize>) -> Result<[f32; 2]> {
        let mut a: InputAnalogActionData_t = unsafe { std::mem::zeroed() };
        sample_status(
            unsafe {
                self.api
                    .GetAnalogActionData
                    .context("missing GetAnalogActionData")?(
                    handle,
                    &mut a,
                    size_of_val(&a) as _,
                    hand.map_or(0, |i| self.hands[i]),
                )
            },
            "analog",
        )?;
        Ok(if a.bActive { [a.x, a.y] } else { [0.; 2] })
    }
    /// How far a hand's fingers are curled, from what its controller feels.
    fn curls(&self, hand: usize) -> Result<Option<[f32; 5]>> {
        let api = self.api;
        let mut on: InputSkeletalActionData_t = unsafe { std::mem::zeroed() };
        let mut bones: VRSkeletalSummaryData_t = unsafe { std::mem::zeroed() };
        unsafe {
            sample_status(
                api.GetSkeletalActionData
                    .context("missing GetSkeletalActionData")?(
                    self.fingers[hand],
                    &mut on,
                    size_of_val(&on) as _,
                ),
                "fingers",
            )?;
            if !on.bActive {
                return Ok(None);
            }
            sample_status(
                api.GetSkeletalSummaryData
                    .context("missing GetSkeletalSummaryData")?(
                    self.fingers[hand],
                    EVRSummaryType_VRSummaryType_FromDevice,
                    &mut bones,
                ),
                "fingers",
            )?
        }
        Ok(Some(bones.flFingerCurl.map(|v| v.clamp(0., 1.))))
    }
    fn feels(&self, hand: usize) -> bool {
        let mut level = EVRSkeletalTrackingLevel_VRSkeletalTracking_Estimated;
        let get = self.api.GetSkeletalTrackingLevel;
        get.is_some_and(|get| unsafe { get(self.fingers[hand], &mut level) } == 0)
            && level != EVRSkeletalTrackingLevel_VRSkeletalTracking_Estimated
    }
    /// The pose actions of the left and right hand.
    pub fn aims(&self) -> [u64; 2] {
        [self.handles[0], self.handles[1]]
    }
    /// Take in what the controllers do now. The desktop's set stays active
    /// in game mode, for the poses.
    fn update(&self) -> Result<()> {
        unsafe {
            let mut sets: [VRActiveActionSet_t; 2] = std::mem::zeroed();
            sets[0].ulActionSet = self.set;
            sets[1].ulActionSet = self.game;
            sample_status(
                self.api
                    .UpdateActionState
                    .context("missing UpdateActionState")?(
                    sets.as_mut_ptr(),
                    size_of::<VRActiveActionSet_t>() as _,
                    1 + self.playing as u32,
                ),
                "update",
            )
        }
    }
    /// The game's controls now, while it has them.
    fn controls(&self) -> Result<Option<Controls>> {
        if !self.playing {
            return Ok(None);
        }
        self.update()?;
        let mut controls = Controls::default();
        for (q, &h) in Quest::ALL.into_iter().zip(&self.pad) {
            let value = match q.kind() {
                Kind::Button => [f32::from(u8::from(self.digital(h, None)?)), 0.],
                Kind::Trigger => [self.analog(h, None)?[0], 0.],
                Kind::Stick => self.analog(h, None)?,
            };
            controls.set(q, value)
        }
        Ok(Some(controls))
    }
    /// Read this frame's input, with the game's set active too if `game`.
    fn poll(&mut self, game: bool) -> Result<Sample> {
        self.playing = game;
        self.update()?;
        let mut sample = Sample::default();
        unsafe {
            for (i, pose) in sample.poses.iter_mut().enumerate() {
                let mut p: InputPoseActionData_t = std::mem::zeroed();
                sample_status(
                    self.api
                        .GetPoseActionDataRelativeToNow
                        .context("missing GetPoseActionDataRelativeToNow")?(
                        self.handles[i],
                        ETrackingUniverseOrigin_TrackingUniverseStanding,
                        0.,
                        &mut p,
                        size_of_val(&p) as _,
                        0,
                    ),
                    "pose",
                )?;
                if p.bActive && p.pose.bPoseIsValid {
                    *pose = Some(p.pose.mDeviceToAbsoluteTracking.m)
                }
            }
        }
        for hand in 0..2 {
            let [x, y] = self.analog(self.handles[2], Some(hand))?;
            sample.sticks[hand] = [x, -y];
            // Hands work without them, whatever SteamVR has against it.
            sample.feels[hand] = self.feels(hand);
            sample.curls[hand] = self.curls(hand).unwrap_or_default()
        }
        sample.scrolls();
        let (click, grab, radial) = (
            Action::Click as usize,
            Action::Grab as usize,
            Action::Radial as usize,
        );
        for (i, pressed) in sample.buttons.iter_mut().enumerate() {
            // Read per hand below.
            if i != grab && i != click && i != radial {
                *pressed = self.digital(self.handles[BUTTONS + i], None)?
            }
        }
        for hand in 0..2 {
            sample.clicks[hand] = self.digital(self.handles[BUTTONS + click], Some(hand))?;
            sample.grips[hand] = self.digital(self.handles[BUTTONS + grab], Some(hand))?;
            sample.radial[hand] = self.digital(self.handles[BUTTONS + radial], Some(hand))?
        }
        sample.buttons[click] = sample.clicks.contains(&true);
        sample.buttons[grab] = sample.grips.contains(&true);
        sample.buttons[radial] = sample.radial.contains(&true);
        Ok(sample)
    }
}
use crate::geom::logical;
/// Stick scrolling in apps: nothing below `SCROLL_REST`; past it the speed
/// rises with the square of the deflection up to `SCROLL_TOP` pixels a
/// second, so a light push reads slowly.
pub const SCROLL_REST: f32 = 0.15;
const SCROLL_TOP: f32 = 600.;
/// How fast the stick at `v` scrolls, in pixels a second.
fn scroll_speed(v: f32) -> f32 {
    let push = ((v.abs() - SCROLL_REST) / (1. - SCROLL_REST)).clamp(0., 1.);
    v.signum() * SCROLL_TOP * push * push
}
/// Scrolling has weight: its speed follows the stick's within about this
/// many seconds, and glides out as long when the stick is let go.
const SCROLL_EASE: f32 = 0.12;
/// Slower than this many pixels a second, a glide is over.
const SCROLL_STOP: f32 = 8.;
#[derive(Default)]
pub struct Glide {
    speed: f32,
    /// The window it scrolls. It does not go over to another.
    over: Option<Id>,
}
impl Glide {
    /// How far to scroll `over` in the next `dt` seconds with the stick at
    /// `v`, or `None` where nothing moves. The same way at any frame rate.
    pub fn step(&mut self, over: Option<Id>, v: f32, dt: f32) -> Option<f32> {
        if over != self.over {
            (self.over, self.speed) = (over, 0.)
        }
        over?;
        let to = scroll_speed(v);
        let left = (-dt / SCROLL_EASE).exp();
        let by = to * dt + (self.speed - to) * SCROLL_EASE * (1. - left);
        self.speed = to + (self.speed - to) * left;
        if to == 0. && self.speed.abs() < SCROLL_STOP {
            self.speed = 0.;
            return None;
        }
        Some(by)
    }
}
/// A One Euro filter on a hand's pose. Held still, the laser is smoothed
/// hard so the tremor of a hand does not shake it; moving, the smoothing
/// eases off with speed so it keeps up without lag.
#[derive(Default, Clone, Copy)]
pub struct Steady {
    last: Option<(Matrix, u32)>,
    /// How fast the hand turns, in radians a second, and moves, in meters
    /// a second, each smoothed in turn.
    speed: [f32; 2],
}
/// The smoothing's cutoff in hertz at rest, and how much it rises for each
/// radian a second the hand turns and each meter a second it moves.
const STILL: f32 = 1.;
const TURNING: f32 = 2.5;
const MOVING: f32 = 4.;
/// The cutoff for the speeds themselves.
const SPEED: f32 = 1.;
/// After a gap this long the filter starts over where the hand is.
const GAP: f32 = 0.2;
/// A pose that leaps faster than any hand turns, in radians a second, or
/// moves, in meters a second, is tracking catching up: start over there.
const LEAP: [f32; 2] = [30., 10.];
/// The share of the way to go each step, for a cutoff and a step in
/// seconds.
fn share(cutoff: f32, dt: f32) -> f32 {
    1. / (1. + 1. / (std::f32::consts::TAU * cutoff * dt))
}
impl Steady {
    pub fn update(&mut self, pose: Option<Matrix>, time: u32) -> Option<Matrix> {
        let Some(pose) = pose else {
            self.last = None;
            return None;
        };
        let steady = match self.last {
            Some((last, then)) => match time.wrapping_sub(then) as f32 / 1000. {
                0. => last,
                dt if dt < GAP => {
                    let from = crate::geom::Pose(last);
                    let (o, p) = (from.origin(), crate::geom::Pose(pose).origin());
                    let d: [f32; 3] = std::array::from_fn(|i| p[i] - o[i]);
                    let now = [
                        from.turn_to(pose).1 / dt,
                        crate::geom::dot(d, d).sqrt() / dt,
                    ];
                    if now[0] > LEAP[0] || now[1] > LEAP[1] {
                        return self.restart(pose, time);
                    }
                    let k = share(SPEED, dt);
                    for (s, v) in self.speed.iter_mut().zip(now) {
                        *s += k * (v - *s)
                    }
                    let cutoff = STILL + TURNING * self.speed[0] + MOVING * self.speed[1];
                    from.blend(pose, share(cutoff, dt))
                }
                _ => return self.restart(pose, time),
            },
            None => return self.restart(pose, time),
        };
        self.last = Some((steady, time));
        Some(steady)
    }
    fn restart(&mut self, pose: Matrix, time: u32) -> Option<Matrix> {
        (self.speed, self.last) = ([0.; 2], Some((pose, time)));
        Some(pose)
    }
}
/// What a laser meets on a client window: how far along it, the window,
/// the point in its coordinates, and the surface there with its origin.
type ClientHit = (
    f32,
    crate::registry::Id,
    [f64; 2],
    (
        smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
        smithay::utils::Point<f64, smithay::utils::Logical>,
    ),
);
/// A press on a client window: the hand, its laser then, and what it met.
/// The pointer stays there until the laser has turned away: `ui::DRAG` while
/// the finger still squeezes, `HELD` once it holds.
struct Press {
    hand: usize,
    ray: Matrix,
    hit: ClientHit,
    time: u32,
}
/// How far a laser turns, in radians, before a trigger held down longer than
/// a click takes drags what it pressed.
const HELD: f32 = 0.012;
/// A window's own point where a laser meets it `x` and `y` meters from the
/// middle of its picture.
fn point(w: &crate::registry::Window, at: [f32; 2]) -> [f64; 2] {
    let [x, y] = at.map(|v| logical(v as f64) / w.scale as f64);
    let b = w.bounds;
    [
        x + b.loc.x as f64 + b.size.w as f64 * 0.5,
        y + b.loc.y as f64 + b.size.h as f64 * 0.5,
    ]
}
#[derive(Default)]
pub struct Pointer {
    steady: [Steady; 2],
    buttons: [bool; Action::ALL.len()],
    grips: [bool; 2],
    scroll: Glide,
    /// Whether the app has yet to be told that scrolling stopped.
    scrolling: bool,
    /// The last frame's time.
    last: u32,
    router: crate::ui::Router,
    /// Whether the left button went to the client.
    sent: bool,
    press: Option<Press>,
    /// What the left button is held on, and by which hand: until it lets go
    /// the pointer is this window's alone, also past its edges.
    drag: Option<(usize, ClientHit)>,
    /// The laser as that press began, and how far along it the window was.
    from: Option<(Matrix, f32)>,
    /// Where each grip went down on a client, for a tap's right click.
    grip_hits: [Option<ClientHit>; 2],
}
impl Pointer {
    pub fn deliver(&mut self, s: &mut Server, mut sample: Sample, time: u32) {
        sample.hands = sample.poses;
        for (hand, steady) in self.steady.iter_mut().enumerate() {
            sample.poses[hand] = steady.update(sample.poses[hand], time)
        }
        // In game mode the controllers are the game's pad, and the desktop
        // sees them at rest.
        let sample = crate::ui::shell::game::input(&mut s.registry, sample);
        let sample = crate::ui::shell::camera::fly(&mut s.registry.desktop, sample);
        let pointer = s.seat.get_pointer().unwrap();
        let mut hits: [Option<ClientHit>; 2] = [None, None];
        for (hand, pose) in sample.poses.into_iter().enumerate() {
            let hit = pose.and_then(|ray| {
                s.registry
                    .windows
                    .iter()
                    .filter_map(|(&id, w)| {
                        if !s.registry.reachable(id) {
                            return None;
                        }
                        // Where the laser meets the window's picture, in
                        // the client's own coordinates.
                        let (t, [x, y]) = w.placement().hit(ray)?;
                        let p = point(w, [x, y]);
                        let (surface, origin) =
                            w.surface_under((p[0], p[1]), WindowSurfaceType::ALL)?;
                        Some((t, id, p, (surface, origin.to_f64())))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            });
            s.registry
                .emit(Event::Hit(hand, hit.as_ref().map(|h| (h.1, h.2))));
            hits[hand] = hit;
        }
        // An app that asks to have its window moved by the press on it: the
        // hand has the window from here on, and the app no pointer.
        if let Some(surface) = s.moving.take()
            && let Some((hand, hit)) = &self.drag
            && s.registry.id(&surface) == Some(hit.1)
            && sample.poses[*hand].is_some()
            && let Some(from) = self.from
            && self.router.carry(&mut s.registry, hit.1, from)
        {
            (self.drag, self.press) = (None, None);
            pointer.unset_grab(s, SERIAL_COUNTER.next_serial(), time)
        }
        // What an app has let be dragged can be dropped on any window. Any
        // other drag goes on where it began.
        if s.dragged.is_none()
            && let Some((hand, at)) = &mut self.drag
        {
            if let Some(w) = s.registry.windows.get(&at.1)
                && s.registry.reachable(at.1)
                && let Some((t, xy)) = sample.poses[*hand].and_then(|ray| w.placement().reach(ray))
            {
                (at.0, at.2) = (t, point(w, xy))
            }
            hits[*hand] = Some(at.clone());
            hits[1 - *hand] = None
        }
        let over = hits[0].as_ref().map(|h| h.1);
        let sample = crate::ui::shell::theater::stride(&mut s.registry, sample, over);
        for hand in 0..2 {
            if sample.grips[hand] && !self.grips[hand] {
                self.grip_hits[hand] = hits[hand].clone()
            }
        }
        let routed = self.router.deliver(
            &mut s.registry,
            &sample,
            time,
            hits.each_ref().map(|hit| {
                hit.as_ref().map(|h| crate::ui::Client {
                    distance: h.0,
                    id: h.1,
                })
            }),
        );
        // An open panel keeps the pointer, its scrolling and its clicks from
        // the apps behind, also where a laser misses it.
        let held = s.registry.desktop.shell.holds();
        let consumed = routed || held;
        let tapped = self.router.tapped.take().filter(|_| !held);
        // Something of ours in front takes nothing from a drag under way.
        if consumed && (held || self.drag.is_none() || s.dragged.is_some()) {
            hits = [None, None]
        }
        if held {
            self.press = None
        }
        let click = Action::Click as usize;
        let hand = self.router.hand();
        let down = sample.buttons[click] && !self.buttons[click];
        if down && !consumed {
            self.press = sample.poses[hand]
                .zip(hits[hand].clone())
                .map(|(ray, hit)| Press {
                    hand,
                    ray,
                    hit,
                    time,
                })
        }
        // A press holds the pointer where it began until the laser has
        // clearly moved, so a shaking hand clicks what it pressed; then it
        // drags.
        let moved = self.press.as_ref().is_some_and(|p| {
            let squeezing = time.wrapping_sub(p.time) as f32 <= crate::ui::TAP * 1000.;
            let slack = if squeezing { crate::ui::DRAG } else { HELD };
            !p.hit.3.0.is_alive()
                || sample.poses[p.hand]
                    .is_none_or(|ray| crate::ui::moved(p.ray, ray, p.hit.0) >= slack)
        });
        if moved {
            self.press = None
        }
        let held = self.press.as_ref().map(|p| p.hit.clone());
        let hand = self.drag.as_ref().map_or(hand, |d| d.0);
        if self.drag.is_some() {
            hits[1 - hand] = None
        }
        let hit = held
            .or_else(|| hits[hand].clone())
            .or_else(|| hits[1 - hand].clone());
        s.hit = hit.as_ref().map(|h| (h.1, h.2));
        if let Some((id, _)) = s.hit
            && let Some(x) = s
                .registry
                .windows
                .get(&id)
                .and_then(|w| w.shell.x11_surface())
        {
            s.last_x11_toplevel = Some(x.window_id());
        }
        if !consumed
            && down
            && let Some((id, _)) = s.hit
        {
            s.registry
                .command(crate::registry::Command::Focus(Some(id)))
        }
        let move_to = |s: &mut Server, hit: &Option<ClientHit>| {
            let location = hit
                .as_ref()
                .map_or(pointer.current_location(), |h| (h.2[0], h.2[1]).into());
            pointer.motion(
                s,
                hit.as_ref().map(|h| h.3.clone()),
                &MotionEvent {
                    location,
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                },
            );
        };
        move_to(s, &hit);
        let button = |s: &mut Server, button: u32, pressed: bool| {
            pointer.button(
                s,
                &ButtonEvent {
                    serial: SERIAL_COUNTER.next_serial(),
                    time,
                    button,
                    state: if pressed {
                        ButtonState::Pressed
                    } else {
                        ButtonState::Released
                    },
                },
            );
        };
        const LEFT: u32 = 0x110;
        const RIGHT: u32 = 0x111;
        for (i, action) in Action::ALL.into_iter().enumerate() {
            let down = sample.buttons[i];
            if self.buttons[i] != down {
                s.registry.emit(Event::Button(action, down))
            }
        }
        let pressed = sample.buttons[click];
        if pressed != self.buttons[click] && (if pressed { !consumed } else { self.sent }) {
            self.sent = pressed;
            self.drag = hit.clone().filter(|_| pressed).map(|h| (hand, h));
            self.from = self.press.as_ref().map(|p| (p.ray, p.hit.0));
            button(s, LEFT, pressed)
        }
        if !pressed {
            self.press = None
        }
        // A grip tap on a window right-clicks where the grip went down.
        if let Some(hand) = tapped
            && let Some(at) = self.grip_hits[hand].take()
            && at.3.0.is_alive()
        {
            let id = at.1;
            s.hit = Some((id, at.2));
            move_to(s, &Some(at));
            s.registry
                .command(crate::registry::Command::Focus(Some(id)));
            button(s, RIGHT, true);
            button(s, RIGHT, false);
        }
        self.buttons = sample.buttons;
        self.grips = sample.grips;
        let mut frame = AxisFrame::new(time).source(AxisSource::Continuous);
        let dt = (time.wrapping_sub(self.last) as f32 / 1000.).min(0.1);
        self.last = time;
        let over = hit.as_ref().filter(|_| !consumed).map(|h| h.1);
        let by = self.scroll.step(over, sample.scroll[1], dt);
        if let Some(by) = by {
            frame = frame.value(Axis::Vertical, by as f64)
        } else if self.scrolling {
            frame = frame.stop(Axis::Vertical)
        }
        if by.is_some() || self.scrolling {
            pointer.axis(s, frame)
        }
        self.scrolling = by.is_some();
        pointer.frame(s);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Pose;
    const LEVEL: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 1.2], [0., 0., 1., 0.]];
    /// The pose turned up by `pitch` radians.
    fn pitched(pitch: f32) -> Matrix {
        Pose(LEVEL).about(Pose(LEVEL).origin(), [1., 0., 0.], pitch)
    }
    fn pitch(m: Matrix) -> f32 {
        (-Pose(m).axis(2)[1]).asin()
    }
    #[test]
    fn a_still_hand_holds_the_laser_steady_and_a_moving_one_keeps_up() {
        let mut steady = Steady::default();
        // A hand held still trembles by half a degree each way at 90 Hz.
        let tremor = 0.5f32.to_radians();
        let mut worst = 0f32;
        for frame in 0..180u32 {
            let shake = if frame % 2 == 0 { tremor } else { -tremor };
            let out = steady.update(Some(pitched(shake)), frame * 11).unwrap();
            if frame > 90 {
                worst = worst.max(pitch(out).abs())
            }
        }
        assert!(worst < tremor / 4., "{worst}");
        // A hand sweeping up at two radians a second is followed closely.
        let mut lag = 0f32;
        for frame in 0..45u32 {
            let aim = 2. * frame as f32 * 0.011;
            let out = steady
                .update(Some(pitched(aim)), (180 + frame) * 11)
                .unwrap();
            lag = aim - pitch(out);
        }
        assert!(lag < 0.03, "{lag}");
        // Tracking that leaps is followed at once, and so is a hand that
        // comes back after it was lost.
        let leap = pitched(-0.8);
        assert_eq!(steady.update(Some(leap), 225 * 11), Some(leap));
        assert_eq!(steady.update(None, 226 * 11), None);
        assert_eq!(steady.update(Some(LEVEL), 227 * 11), Some(LEVEL));
    }
    #[test]
    fn the_stick_scrolls_gently_and_never_too_fast() {
        assert_eq!(scroll_speed(0.1), 0.);
        assert!(scroll_speed(0.4) < 60.);
        assert_eq!(scroll_speed(1.), SCROLL_TOP);
        assert_eq!(scroll_speed(-1.), -SCROLL_TOP);
        // Harder pushes scroll faster.
        let speeds: Vec<f32> = (2..=10).map(|i| scroll_speed(i as f32 / 10.)).collect();
        assert!(speeds.windows(2).all(|w| w[0] < w[1]));
    }
    #[test]
    fn scrolling_starts_and_stops_softly_at_any_frame_rate() {
        // Half a second of the stick held down, then let go.
        let scrolled = |rate: usize| {
            let (mut glide, dt) = (Glide::default(), 1. / rate as f32);
            let steps: Vec<f32> = (0..2 * rate)
                .map_while(|i| glide.step(Some(1), if i < rate / 2 { 1. } else { 0. }, dt))
                .collect();
            assert!(steps.len() < rate * 3 / 2, "it comes to rest");
            // No frame moves much more or less than the one before it.
            let most = SCROLL_TOP * dt * 1.01;
            let jerk = most * dt / SCROLL_EASE;
            assert!(steps[0] < jerk && steps[steps.len() - 1] < 0.05 * most);
            for w in steps.windows(2) {
                assert!((w[1] - w[0]).abs() < jerk && w[1] <= most)
            }
            steps.iter().sum::<f32>()
        };
        assert!((scrolled(72) - scrolled(120)).abs() < 3.);
        // Off the window, or onto another, it ends there.
        let mut glide = Glide::default();
        assert!(glide.step(Some(1), 1., 0.1).is_some());
        assert_eq!(glide.step(Some(2), 0., 0.1), None);
        assert!(glide.step(Some(2), 1., 0.1).is_some());
        assert_eq!(glide.step(None, 1., 0.1), None);
        assert_eq!(glide.step(Some(2), 0., 0.1), None);
    }
}
