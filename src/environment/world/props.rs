//! Things that stand about in more than one of the rooms.
use super::*;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

pub(super) fn drum(b: &mut Builder, m: Material, [x, y, z]: Point, r: f32, h: f32) {
    let cols = match r {
        ..0.25 => 32,
        ..0.6 => 64,
        _ => 96,
    };
    b.grid(m, [cols, 3], |i, j| {
        let (s, c) = (i as f32 * TAU / cols as f32).sin_cos();
        let d = if j == 3 { 0. } else { r };
        (
            [x + c * d, y + h * j.min(1) as f32, z + s * d],
            if j >= 2 { [0., 1., 0.] } else { [c, 0., s] },
            0.66 + 0.34 * j.min(1) as f32,
        )
    });
}
pub(super) fn books(b: &mut Builder, x: f32, y: f32, z: f32) {
    for (i, m) in [Clay, Linen, Jade].into_iter().enumerate() {
        let left = x + i as f32 * 0.012;
        b.block(
            Linen,
            [left + 0.004, y + 0.024 + i as f32 * 0.047, z],
            [0.242, 0.031, 0.31 - i as f32 * 0.012],
        );
        b.block(
            m,
            [x + i as f32 * 0.012, y + 0.024 + i as f32 * 0.047, z],
            [0.245, 0.046, 0.304 - i as f32 * 0.012],
        );
    }
}
pub(super) fn vase(b: &mut Builder, x: f32, y: f32, z: f32) {
    let edges = [
        [0.068, 0.],
        [0.076, 0.004],
        [0.099, 0.05],
        [0.114, 0.105],
        [0.112, 0.155],
        [0.088, 0.205],
        [0.057, 0.243],
        [0.047, 0.275],
        [0.051, 0.305],
        [0.063, 0.322],
        [0.059, 0.326],
        [0.046, 0.310],
        [0.041, 0.26],
    ];
    b.turned(Clay, [x, y, z], &edges, 28);
    b.disc(Metal, [x, y + 0.262, z], 0.042, 16);
}
/// Lower and rounder than a vase.
pub(super) fn jar(b: &mut Builder, x: f32, y: f32, z: f32) {
    let edges = [
        [0.055, 0.],
        [0.064, 0.003],
        [0.104, 0.035],
        [0.122, 0.082],
        [0.109, 0.128],
        [0.072, 0.158],
        [0.064, 0.170],
        [0.071, 0.180],
        [0.064, 0.182],
        [0.054, 0.165],
        [0.052, 0.14],
    ];
    b.turned(Stone, [x, y, z], &edges, 28);
    b.disc(Metal, [x, y + 0.142, z], 0.053, 16);
}
/// A bar along x or, on a door, along y, on two short posts, `at` its middle
/// and `out` how far the bar stands from what it is on, which is toward -z.
pub(super) fn pull(b: &mut Builder, [x, y, z]: Point, long: f32, out: f32, upright: bool) {
    let thick = if upright { 0.024 } else { 0.014 };
    let turned = |a: f32, b: f32, c: f32| if upright { [b, a, c] } else { [a, b, c] };
    b.rounded(
        Bronze,
        [x, y, z - out],
        turned(long, thick, thick),
        thick * 0.42,
        0.,
    );
    for side in [-1., 1.] {
        let [dx, dy, _] = turned(side * long * 0.38, 0., 0.);
        b.block(
            Bronze,
            [x + dx, y + dy, z - out / 2.],
            [thick * 0.7, thick * 0.7, out],
        );
    }
}
pub(super) fn art(b: &mut Builder, x: f32, y: f32, z: f32, w: f32, h: f32) {
    b.block(Bronze, [x, y, z], [0.073, h, w]);
    b.block(Linen, [x, y, z], [0.081, h - 0.06, w - 0.06]);
    b.block(Print, [x, y, z], [0.09, h - 0.21, w - 0.21]);
}
/// A sink let into a hole that is so far from its middle to each side: a rim on
/// the counter, walls that round into the floor, and the drain in that.
pub(super) fn basin(b: &mut Builder, [x, y, z]: Point, [w, d]: [f32; 2]) {
    // The corners are round about these, wide enough that the rim covers those
    // of the hole.
    let (w, d) = (w - 0.067, d - 0.067);
    let floor = -0.19;
    let edges = [
        [0.099, 0.],
        [0.098, 0.004],
        [0.094, 0.005],
        [0.071, 0.005],
        [0.067, 0.002],
        [0.065, -0.006],
        [0.060, floor + 0.055],
        [0.055, floor + 0.030],
        [0.042, floor + 0.011],
        [0.022, floor + 0.002],
        [0.004, floor],
    ];
    const CORNER: usize = 9;
    b.surface(Metal, [4 * CORNER, edges.len() - 1], true, |i, j| {
        let i = i % (4 * CORNER);
        let (corner, step) = (i / CORNER, i % CORNER);
        let turn = (corner as f32 + step as f32 / (CORNER - 1) as f32) * FRAC_PI_2;
        let (s, c) = turn.sin_cos();
        let a = [w, w, -w, -w][corner];
        let e = [-d, d, d, -d][corner];
        let [out, h] = edges[j];
        ([x + a + out * s, y + h, z + e - out * c], 1.)
    });
    b.surface(Metal, [2, 2], false, |i, j| {
        let (u, v) = (i as f32 - 1., j as f32 - 1.);
        ([x + (w + 0.004) * u, y + floor, z + (d + 0.004) * v], 1.)
    });
    let drain = [x, y + floor, z + 0.05];
    b.turned(
        Bronze,
        drain,
        &[[0.042, 0.], [0.040, 0.004], [0.031, 0.004], [0.028, 0.001]],
        28,
    );
    b.disc(Bezel, [x, y + floor + 0.001, z + 0.05], 0.03, 28);
}
/// A tall spout, bent over toward -z, with its lever on the right.
pub(super) fn tap(b: &mut Builder, [x, y, z]: Point) {
    b.turned(
        Bronze,
        [x, y, z],
        &[
            [0.03, 0.],
            [0.03, 0.006],
            [0.022, 0.01],
            [0.021, 0.07],
            [0.018, 0.076],
            [0.012, 0.078],
        ],
        24,
    );
    let (high, reach, r) = (0.27, 0.085, 0.0125);
    let mut path = vec![([x, y + 0.07, z], r)];
    path.extend((0..=12).map(|k| {
        let (s, c) = (k as f32 / 12. * PI).sin_cos();
        ([x, y + high + reach * s, z - reach * (1. - c)], r)
    }));
    let end = [x, y + high - 0.075, z - 2. * reach];
    path.extend([
        (end, r),
        (end, 0.015),
        ([end[0], end[1] - 0.022, end[2]], 0.015),
    ]);
    path.push((path[path.len() - 1].0, 0.008));
    b.tube(Bronze, [1., 0., 0.], &path, 16);
    let lever = [
        ([x + 0.012, y + 0.045, z], 0.009),
        ([x + 0.045, y + 0.045, z], 0.009),
        ([x + 0.055, y + 0.05, z], 0.007),
        ([x + 0.075, y + 0.105, z], 0.005),
        ([x + 0.0755, y + 0.107, z], 0.001),
    ];
    b.tube(Bronze, [0., 0., 1.], &lever, 12);
}
pub(super) fn display(b: &mut Builder, s: Screen) {
    let first = b.vertices.len();
    let [w, h] = s.half;
    b.rounded(
        Metal,
        [0., 0., -0.061],
        [2. * w + 0.082, 2. * h + 0.082, 0.096],
        0.024,
        0.,
    );
    b.block(
        Bezel,
        [0., 0., -0.011],
        [2. * w + 0.049, 2. * h + 0.049, 0.012],
    );
    if s.angles[1] != 0. {
        for x in [-0.72, 0.72] {
            b.rounded(Metal, [x, 0., -0.118], [0.084, 0.74, 0.042], 0.012, 0.);
        }
    }
    let pose = Pose(s.pose());
    for v in &mut b.vertices[first..] {
        let [x, y, z, nx, ny, nz, _, _] = *v;
        v[..3].copy_from_slice(&pose.apply([x, y, z]));
        for (i, row) in pose.0.iter().enumerate() {
            v[i + 3] = row[0] * nx + row[1] * ny + row[2] * nz;
        }
    }
}
