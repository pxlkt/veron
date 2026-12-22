//! Moving shell surfaces by hand. A grip on any bare part of the taskbar,
//! on a pill below it or on a panel open above it, holds the taskbar, and what is attached to
//! it comes along. The separate keyboard, the window into the real world and the
//! camera are held the same way, each by itself. None moves anything else.
//! The camera alone does not turn to the user: it turns and tilts with the
//! controller, as if it were in the hand, and stays how it is left.
use super::*;
use crate::hold::{Hold, Trail, middle};

/// Face me brings a surface home that is this far from there, as an angle
/// from the eyes.
pub const ASTRAY: f32 = 0.8;
/// And one that is this far out, or that shows the user its edge.
const FAR: f32 = 2.;
const EDGE_ON: f32 = 0.2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    /// The taskbar and everything attached to it.
    Taskbar,
    /// The keyboard that stands on its own.
    Keyboard,
    /// The window into the real world.
    Porthole,
    Camera,
}
impl Handle {
    /// What a grip on the surface with this key holds.
    pub fn of(key: &str) -> Option<Self> {
        if key == keyboard::APART {
            return Some(Self::Keyboard);
        }
        if key == porthole::KEY || key == porthole::PILL {
            return Some(Self::Porthole);
        }
        if key == camera::KEY || key == camera::PILL {
            return Some(Self::Camera);
        }
        let attached = key == taskbar::KEY
            || key.starts_with(now::KEY)
            || Panel::ALL.iter().any(|p| p.key() == key);
        attached.then_some(Self::Taskbar)
    }
}
/// A surface in the hand.
#[derive(Clone, Copy)]
pub struct Grab {
    hand: usize,
    pub handle: Handle,
    way: Way,
    trail: Trail,
    /// The last frame's time.
    time: f32,
}
/// How it goes along with the hand.
#[derive(Clone, Copy)]
enum Way {
    /// Its laser carries it round the user, whom it faces.
    Faces(Hold),
    /// It stands here, as the laser has its axes.
    Fixed(Matrix),
}
/// How near to the hand and how far from it what is fixed to it goes.
const REACH: [f32; 2] = [0.15, 9.];
impl Handle {
    /// Where the middle of what it holds stands in the room, facing the way
    /// it is seen to.
    fn stood(self, d: &Desktop) -> Matrix {
        let s = &d.shell;
        match self {
            Self::Taskbar => d.layout.room(Pose(s.dock.at(d.now)).then(taskbar::home())),
            Self::Keyboard => {
                let at = Pose(s.keyboard.apart.at.at(d.now)).then(keyboard::docked());
                d.layout.room(at)
            }
            Self::Porthole => s.porthole.stood(d.now),
            Self::Camera => camera::stood(d),
        }
    }
    /// Stand it there, or have it go there in `time`. The desktop's own
    /// surfaces go with the desktop from then on.
    fn stand(self, d: &mut Desktop, at: Matrix, time: f32) {
        let now = d.now;
        let within = Pose(at).within(d.layout.frame());
        let s = &mut d.shell;
        match self {
            Self::Taskbar => {
                let home = Pose(taskbar::home()).inverse();
                s.dock.set(now, Pose(within).then(home), time, Ease::Out)
            }
            Self::Keyboard => {
                let docked = Pose(keyboard::docked()).inverse();
                let at = Pose(within).then(docked);
                s.keyboard.apart.at.set(now, at, time, Ease::Out)
            }
            Self::Porthole => s.porthole.stand(now, at, time),
            Self::Camera => camera::stand(d, at, time),
        }
    }
}
/// Take hold of `handle` where `ray` meets it, `length` along.
pub fn take(d: &mut Desktop, handle: Handle, hand: usize, ray: Matrix, length: f32) {
    let at = handle.stood(d);
    let way = match handle {
        Handle::Camera => Way::Fixed(Pose(at).within(ray)),
        _ => Way::Faces(Hold::take(at, ray, length, d.layout.user(), middle)),
    };
    d.shell.grab = Some(Grab {
        hand,
        handle,
        way,
        trail: Trail::from(at),
        time: d.now,
    });
    d.cues.push((Cue::Pickup, hand, ray))
}
/// A held surface follows its laser until the grip lets go, and then comes to
/// face the user from where it is, unless it is fixed to the hand. Returns
/// whether one is held, which takes the pointer from everything else.
pub fn hold(d: &mut Desktop, sample: &Sample) -> bool {
    let Some(mut grab) = d.shell.grab else {
        return false;
    };
    let ray = sample.poses[grab.hand];
    if !sample.grips[grab.hand] {
        d.shell.grab = None;
        let at = match &mut grab.way {
            Way::Faces(hold) => {
                let held = Pose(grab.trail.at).apply(hold.arm());
                hold.squared(held, d.layout.user(), middle)
            }
            Way::Fixed(_) => grab.trail.at,
        };
        grab.handle.stand(d, at, QUICK);
        let at = ray.unwrap_or(grab.trail.at);
        d.cues.push((Cue::Place, grab.hand, at));
        return true;
    }
    if let Some(ray) = ray {
        let dt = (d.now - grab.time).clamp(0., 0.05);
        let user = d.layout.user();
        let push = crate::hold::push(sample.scroll[1], dt);
        let to = match &mut grab.way {
            Way::Faces(hold) => hold.follow(ray, push, user, middle),
            Way::Fixed(at) => {
                at[2][3] = (at[2][3] - push).clamp(-REACH[1], -REACH[0]);
                Pose(ray).then(*at)
            }
        };
        let at = grab.trail.step(to, dt);
        grab.handle.stand(d, at, 0.)
    }
    grab.time = d.now;
    d.shell.grab = Some(grab);
    true
}
/// Whether a surface that opens at `home` in the world's frame has been
/// left at `at`, somewhere the user facing them now would not find it.
fn astray(at: Matrix, home: Matrix) -> bool {
    let (p, q) = (Pose(at).origin(), Pose(home).origin());
    let (out, near) = (dot(p, p).sqrt(), dot(q, q).sqrt());
    let off = (dot(p, q) / (out * near).max(1e-6)).clamp(-1., 1.).acos();
    let facing = -dot(p, Pose(at).axis(2)) / out.max(1e-6);
    off > ASTRAY || out > FAR || facing < EDGE_ON
}
/// The user has just been faced: what they would not find comes home.
/// Everything else stays where they put it.
pub fn gather(s: &mut Shell, now: f32) {
    let bar = taskbar::home();
    if astray(Pose(s.dock.target()).then(bar), bar) {
        s.dock.set(now, Pose::IDENTITY, PANEL, Ease::InOut)
    }
    keys(s, now, Pose::IDENTITY)
}
/// The taskbar opens before someone the world would face if it stood at `at`
/// in its own frame, with the keyboard if they would not find it.
pub fn bring(s: &mut Shell, now: f32, at: Matrix) {
    if s.bar.show.value(now) == 0. {
        s.dock.snap(at)
    } else {
        s.dock.set(now, at, PANEL, Ease::InOut)
    }
    keys(s, now, at)
}
fn keys(s: &mut Shell, now: f32, at: Matrix) {
    let keys = keyboard::home();
    let apart = &mut s.keyboard.apart.at;
    if astray(Pose(apart.target()).within(at), keys) {
        apart.set(now, Pose(at).then(keys), PANEL, Ease::InOut)
    }
}
