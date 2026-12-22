//! Everyone in a lobby is a grey Tworpian for now: a head that goes where
//! theirs goes, a body that hangs below it, and arms that reach for their
//! hands as far as they can. The parts are made by web/scripts/tworpian.ts,
//! and web/src/app/avatar.ts poses them in the browser.
use super::wire::Body;
use crate::{
    geom::{Matrix, Pose, cross, dot},
    vulkan::{Gpu, Mesh},
};
use anyhow::Result;
use serde::Deserialize;
use std::sync::{Arc, LazyLock};

type Point = [f32; 3];
#[derive(Deserialize)]
struct Part {
    vertices: Vec<f32>,
    indices: Vec<u16>,
}
#[derive(Deserialize)]
struct Parts {
    head: Part,
    body: Part,
    upper: [Part; 2],
    fore: [Part; 2],
}
#[derive(Deserialize)]
struct Shape {
    palette: Vec<u8>,
    head_up: f32,
    shoulder: [f32; 2],
    splay: f32,
    half_arm: f32,
    parts: Parts,
}
static SHAPE: LazyLock<Shape> = LazyLock::new(|| {
    let shape = include_bytes!("../../assets/tworpian.json");
    serde_json::from_slice(shape).expect("the Tworpian's shape")
});
/// The middle of the head is this far below and behind the eyes.
pub const EYES: [f32; 2] = [0.02, 0.09];
/// Where elbows point, for the right arm: out, down and back.
const ELBOW: Point = [0.5, -0.6, 0.6];
/// An arm never quite straightens.
const BENT: f32 = 0.99;

/// How many meshes they are.
pub const PARTS: usize = 6;
/// Head, body, then each side's upper arm and forearm.
pub struct Meshes(pub [Arc<Mesh>; PARTS]);
impl Meshes {
    pub fn new(gpu: &Arc<Gpu>) -> Result<Self> {
        let shape = &*SHAPE;
        let skin: Vec<u8> = (shape.palette.iter())
            .flat_map(|v| [*v, *v, *v, 255])
            .collect();
        let mesh = |part: &Part| {
            let vertices = part.vertices.as_chunks::<8>().0;
            Mesh::new(
                gpu,
                vertices,
                &part.indices,
                &skin,
                [shape.palette.len() as u32, 1],
            )
        };
        let Parts {
            head,
            body,
            upper: [left, right],
            fore: [left_fore, right_fore],
        } = &shape.parts;
        let [a, b, c, d, e, f] = [head, body, left, left_fore, right, right_fore].map(mesh);
        Ok(Self([a?, b?, c?, d?, e?, f?]))
    }
}
fn unit(v: Point) -> Point {
    let length = dot(v, v).sqrt().max(1e-6);
    v.map(|v| v / length)
}
fn add(a: Point, b: Point, by: f32) -> Point {
    std::array::from_fn(|i| a[i] + b[i] * by)
}
/// A bone from `from` that hangs along -y toward `to`, its x toward `out`.
fn bone(from: Point, to: Point, out: Point) -> Matrix {
    let y = unit(add(from, to, -1.));
    let z = unit(cross(out, y));
    let x = cross(y, z);
    std::array::from_fn(|i| [x[i], y[i], z[i], from[i]])
}
/// Where each part stands, for someone whose head and hands are here. Without
/// a head there is nobody.
pub fn pose(body: &Body) -> Option<[Matrix; PARTS]> {
    let shape = &*SHAPE;
    let eyes = Pose(body.head?);
    let head = eyes.translate_local(0., -EYES[0], EYES[1]);
    // They face where the head does, seen from above. Of one that looks
    // straight up or down, its top says where.
    let (back, up) = (eyes.axis(2), eyes.axis(1));
    let facing = add(back.map(|v| -v), up, back[1]);
    let yaw = facing[0].atan2(-facing[2]);
    let [x, y, z] = Pose(head).origin();
    let trunk = Pose(Pose::aimed([x, y - shape.head_up, z], yaw, 0.));
    let across = trunk.axis(0);
    let mut out = [head, trunk.0, head, head, head, head];
    for (i, side) in [-1., 1.].into_iter().enumerate() {
        let [wide, high] = shape.shoulder;
        let shoulder = trunk.apply([side * wide, high, 0.]);
        let half = shape.half_arm;
        let (sin, cos) = shape.splay.sin_cos();
        let to = match body.hands[i] {
            Some(hand) => Pose(hand).origin(),
            None => {
                let down = [side * sin, -cos, 0.].map(|v| v * 2. * half);
                trunk.apply(add([side * wide, high, 0.], down, 1.))
            }
        };
        let reach = add(to, shoulder, -1.);
        let along = unit(reach);
        let far = dot(reach, reach).sqrt().clamp(0.02, 2. * half * BENT);
        let [ex, ey, ez] = ELBOW;
        let pole = add(trunk.apply([side * ex, ey, ez]), trunk.origin(), -1.);
        let bend = unit(add(pole, along, -dot(pole, along)));
        let height = (half * half - far * far / 4.).max(0.).sqrt();
        let elbow = add(add(shoulder, along, far / 2.), bend, height);
        let hand = add(shoulder, along, far);
        out[2 + i * 2] = bone(shoulder, elbow, across);
        out[3 + i * 2] = bone(elbow, hand, across)
    }
    Some(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn apart(a: Point, b: Point) -> f32 {
        let d = add(a, b, -1.);
        dot(d, d).sqrt()
    }
    #[test]
    fn arms_reach_for_the_hands_and_hold_together() {
        let half = SHAPE.half_arm;
        let hands = [
            [-0.2, -0.45, -0.15],
            [0.1, -0.3, -0.1],
            [0.9, 0.2, -0.8],
            [0.055, -0.31, 0.09],
        ];
        for pitch in [0., 0.7, 1.4, -1.4] {
            let head = Pose::aimed([0.; 3], 0.8, pitch);
            for at in hands {
                let hand = Pose::aimed(at, 0., 0.);
                let body = Body {
                    head: Some(head),
                    hands: [Some(hand), None],
                };
                let parts = pose(&body).unwrap();
                for m in &parts {
                    for i in 0..3 {
                        assert!((dot(Pose(*m).axis(i), Pose(*m).axis(i)) - 1.).abs() < 1e-3)
                    }
                }
                let [_, trunk, upper, fore, ..] = parts.map(Pose);
                // Facing the same way whether they look up, ahead or down.
                assert!(apart(trunk.axis(2), Pose(Pose::aimed([0.; 3], 0.8, 0.)).axis(2)) < 1e-3);
                let elbow = upper.apply([0., -half, 0.]);
                assert!(apart(elbow, fore.origin()) < 1e-3);
                let tip = fore.apply([0., -half, 0.]);
                let far = apart(at, upper.origin());
                if (0.03..half * 1.9).contains(&far) {
                    assert!(apart(tip, at) < 1e-3, "{at:?}")
                }
            }
        }
        assert!(pose(&Body::default()).is_none())
    }
}
