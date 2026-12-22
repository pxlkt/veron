//! How a hand holds something: how near to the palm that is, and how far each
//! finger closes until it touches it. All of it is worked out once, as things
//! are at rest. web/src/avatar/hold.ts is the same in the browser.
use super::{
    model::{Bone, Model},
    rig::Arm,
    turn::{NONE, Point, Turn, about, add, back, length, nearest, sub, then, turn, unit},
};
use crate::geom::dot;
use std::{collections::HashMap, sync::LazyLock};

/// How far a finger curls at its root, its middle and its end.
pub const CURL: [f32; 3] = [1.25, 1.6, 1.1];
pub const THUMB: [f32; 3] = [0.35, 0.5, 0.8];
/// The middle of a controller's handle, out to its side, above and ahead of
/// where the laser starts.
const HANDLE: Point = [0.0255, -0.02, -0.07];
/// The laser goes where the fingers do, until they are closed round the
/// controller: then it goes this much further up.
const TILT: f32 = 0.45;
/// A handle lies this share of the way to where the fingers begin.
const ALONG: f32 = 0.95;
/// Surfaces are looked at this finely, and compared in squares this large.
const FINE: f32 = 0.003;
const SQUARE: f32 = 0.004;
/// Skin gives way this much, and a finger that much of how thick it is.
const SOFT: f32 = 0.006;
const GIVES: f32 = 0.8;
/// Nothing is put further from where its maker had it.
pub const MOVES: f32 = 0.05;
const STEPS: u32 = 40;

/// How much each bone of each finger has curled once it touches.
pub type Closed = [[f32; 3]; 5];
pub const SHUT: Closed = [[1.; 3]; 5];
pub fn most(finger: usize) -> [f32; 3] {
    if finger == 0 { THUMB } else { CURL }
}

/// What is in their hands while they use the taskbar.
pub static CONTROLLERS: LazyLock<std::sync::Arc<Model>> = LazyLock::new(|| {
    let file = include_bytes!("../../assets/controllers.glb");
    std::sync::Arc::new(super::model::read(file).expect("the controllers' model"))
});
/// How a hand that points like this is turned, closed this much, and where its
/// wrist is from where the laser starts, for someone this small.
pub fn wrist(arm: &Arm, hand: usize, holds: f32, small: f32) -> (Point, Turn) {
    let side = if hand == 0 { 1. } else { -1. };
    // The palms face each other.
    let palm = super::turn::frame([0., 0., 1.], [-side, 0., 0.]);
    let tilt = then(about([1., 0., 0.], TILT * holds), palm);
    let [along, deep] = arm.reach;
    let lies = turn(tilt, [deep / small, ALONG * along / small, 0.]);
    let handle = [side * HANDLE[0], HANDLE[1], HANDLE[2]];
    (add(handle, lies, -1.), then(tilt, back(arm.palm)))
}

/// Points all over a model, where these bones have the most of it, each with
/// its bone.
pub fn surface(model: &Model, has: impl Fn(usize) -> bool) -> Vec<(usize, Point)> {
    let mut all = vec![];
    for part in &model.parts {
        let bone = |i: u32| {
            let rest = &part.rest[i as usize];
            let most = (0..4).max_by_key(|&k| rest.weights[k]).unwrap_or(0);
            rest.bones[most] as usize
        };
        let at = |i: u32| {
            let [x, y, z, ..] = part.corners[i as usize];
            [x, y, z]
        };
        for &[a, b, c] in part.indices.as_chunks::<3>().0 {
            let own = bone(a);
            if !has(own) || [b, c].iter().any(|&i| bone(i) != own) {
                continue;
            }
            let [a, b, c] = [a, b, c].map(at);
            let (ab, ac) = (sub(b, a), sub(c, a));
            let wide = length(ab).max(length(ac)).max(length(sub(c, b)));
            let n = ((wide / FINE).ceil() as i32).clamp(1, 24);
            for i in 0..=n {
                for j in 0..=n - i {
                    let [u, v] = [i, j].map(|k| k as f32 / n as f32);
                    all.push((own, add(add(a, ab, u), ac, v)))
                }
            }
        }
    }
    all
}
/// How far out of the palm something has to go to lie on it, or none if it is
/// nowhere over it.
pub fn lift(arm: &Arm, bones: &[Bone], palm: &[Point], thing: &[Point]) -> Option<f32> {
    let hand = bones[arm.hand].at;
    let within = |p: &Point| turn(back(arm.palm), sub(*p, hand));
    let square = |[_, y, z]: Point| [y, z].map(|v| (v / SQUARE).floor() as i32);
    let mut skin: HashMap<[i32; 2], f32> = HashMap::new();
    for p in palm.iter().map(within) {
        // What is nearer to the wrist lies on nothing.
        if p[1] > arm.reach[0] * 0.25 {
            let top = skin.entry(square(p)).or_insert(f32::NEG_INFINITY);
            *top = top.max(p[0])
        }
    }
    let over = thing.iter().map(within);
    let by = over.filter_map(|p| Some(skin.get(&square(p))? - p[0]));
    by.reduce(f32::max).map(|by| by - SOFT)
}
/// Part of a finger: where it begins and what it turns round, how far it goes
/// on and how thick it is.
pub struct Joint {
    at: Point,
    axis: Point,
    way: Point,
    thick: f32,
}
/// `skin` is the hand's, by bone.
pub fn joints(finger: &[(usize, Point)], bones: &[Bone], skin: &[(usize, Point)]) -> Vec<Joint> {
    let at = |k: usize| bones[finger[k].0].at;
    let mut out: Vec<Joint> = vec![];
    for (k, &(bone, axis)) in finger.iter().enumerate() {
        let skin: Vec<_> = skin.iter().filter(|p| p.0 == bone).map(|p| p.1).collect();
        let last = k + 1 == finger.len();
        let way = match last {
            false => sub(at(k + 1), at(k)),
            true if k > 0 => unit(sub(at(k), at(k - 1))),
            true => unit(sub(at(k), bones[bones[bone].above.unwrap_or(bone)].at)),
        };
        let along = unit(way);
        let far = |p: &Point| {
            length(sub(
                sub(*p, at(k)),
                along.map(|v| v * dot(sub(*p, at(k)), along)),
            ))
        };
        let thick = match skin.len() {
            0 => out.last().map_or(0.007, |j| j.thick),
            n => skin.iter().map(far).sum::<f32>() / n as f32,
        };
        let way = if last {
            // Its tip is round.
            let end = skin.iter().map(|p| dot(sub(*p, at(k)), along));
            let long = (end.fold(0., f32::max) - thick).max(0.001);
            along.map(|v| v * long)
        } else {
            way
        };
        out.push(Joint {
            at: at(k),
            axis,
            way,
            thick: thick * GIVES,
        })
    }
    out
}
/// How far the fingers of a hand close round this. Each bone stops as it
/// touches, and those after it go on.
pub fn closed(fingers: &[Vec<Joint>; 5], thing: &[Point]) -> Closed {
    let mut i = 0..;
    fingers.each_ref().map(|joints| {
        let most = most(i.next().unwrap());
        let Some(root) = joints.first() else {
            return [1.; 3];
        };
        let reach: f32 = joints.iter().map(|j| length(j.way) + j.thick).sum();
        let near: Vec<_> = (thing.iter().copied())
            .filter(|p| length(sub(*p, root.at)) < reach + 0.01)
            .collect();
        // How far each of those is from the middle of a part, curled like this.
        let far = |curls: &[f32; 3], part: usize| -> Vec<f32> {
            let (mut at, mut by) = (root.at, NONE);
            for (k, j) in joints.iter().enumerate().take(part + 1) {
                if k > 0 {
                    at = add(at, turn(by, joints[k - 1].way), 1.)
                }
                by = then(by, about(j.axis, most[k.min(2)] * curls[k.min(2)]))
            }
            let end = add(at, turn(by, joints[part].way), 1.);
            (near.iter())
                .map(|p| length(sub(*p, nearest(*p, at, end))))
                .collect()
        };
        let parts = joints.len().min(3);
        let open: Vec<_> = (0..parts).map(|k| far(&[0.; 3], k)).collect();
        let (mut curls, mut free) = ([0.; 3], 0);
        for step in 1..=STEPS {
            let mut next = curls;
            next[free..].fill(step as f32 / STEPS as f32);
            // What was in a finger to begin with it need not get out of.
            let meets = (free..parts).rfind(|&k| {
                let mut at = far(&next, k).into_iter().zip(&open[k]);
                at.any(|(d, open)| d < joints[k].thick.min(open - 0.001))
            });
            match meets {
                Some(k) => free = k + 1,
                None => curls = next,
            }
            if free >= parts {
                break;
            }
        }
        curls
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Points of a round thing that lies across the fingers.
    fn round([x, y]: [f32; 2], radius: f32) -> Vec<Point> {
        let all = (0..64).flat_map(|i| (-10..=10).map(move |z| (i, z)));
        all.map(|(i, z)| {
            let (s, c) = (i as f32 / 64. * std::f32::consts::TAU).sin_cos();
            [x + c * radius, y + s * radius, z as f32 * 0.003]
        })
        .collect()
    }
    /// A finger up along y that curls toward x.
    fn finger() -> Vec<Joint> {
        let mut at = [0.; 3];
        [0.03, 0.022, 0.016]
            .map(|long| {
                let way = [0., long, 0.];
                let from = at;
                at = add(at, way, 1.);
                let (axis, thick) = ([0., 0., -1.], 0.007);
                Joint {
                    at: from,
                    axis,
                    way,
                    thick,
                }
            })
            .into()
    }
    #[test]
    fn fingers_close_until_they_touch() {
        let fingers = [(); 5].map(|_| finger());
        assert_eq!(closed(&fingers, &[]), SHUT);
        let (middle, radius) = ([0.022, 0.018], 0.013);
        let curls = closed(&fingers, &round(middle, radius))[2];
        assert!(curls[0] < 0.9 && curls[2] > 0.3, "{curls:?}");
        // Round it, and nowhere in it.
        let (mut at, mut by, mut near) = ([0.; 3], NONE, f32::INFINITY);
        for (k, j) in finger().iter().enumerate() {
            by = then(by, about(j.axis, CURL[k] * curls[k]));
            let end = add(at, turn(by, j.way), 1.);
            let middle = [middle[0], middle[1], 0.];
            near = near.min(length(sub(middle, nearest(middle, at, end))) - radius);
            at = end
        }
        assert!((0.0065..0.0085).contains(&near), "{near}");
        assert!(at[0] > middle[0], "its tip goes round it");
    }
}
