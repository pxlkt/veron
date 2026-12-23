//! Works out how light spreads through the rooms, and writes down what is
//! needed to draw them: rooms/<name> has the mesh, and pictures of the light
//! on it, of where that comes from and of the room all round, for each kind
//! of light by itself. room-*.comp add those up for a time of day, so nothing
//! of this is done while anyone watches.
//!
//! Light is gathered rather than followed: each spot on a surface looks at
//! the lamps and the screen straight, then a few times over at everything
//! else, which has by then the light of the time before.
use super::{
    finish::{FAR, Finish, Grain, Kind, Layer, Lie},
    light::{FILM, GROUPS, air, indoors, lamps_in, suns},
    *,
};
use crate::{
    geom::{cross, dot},
    vulkan::ROOM_UNITS,
};
use anyhow::Result;
use std::{collections::BTreeMap, f32::consts::PI, path::Path};

/// Records one `Builder::grid`, to be laid out flat.
pub(super) struct Patch {
    pub material: u16,
    pub cols: usize,
    pub rows: usize,
    pub base_vertex: u32,
    /// Of a box, which of its sides this is: an axis and a sign.
    pub side: Option<(usize, f32)>,
}

/// The light's picture, across. The browser has it at half that.
const ATLAS: u32 = 2048;
/// Pixels between two surfaces, and what a surface's place is a multiple of,
/// so that they stay apart and in place when halved.
const GUTTER: u32 = 4;
/// The room all round: twice as wide as high.
const AROUND: u32 = 256;
/// A light of this much is white in the pictures.
pub(super) const MOST: f32 = 6.;

type V3 = [f32; 3];
fn add(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] + b[i])
}
fn sub(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}
fn scaled(a: V3, k: f32) -> V3 {
    a.map(|x| x * k)
}
fn times(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] * b[i])
}
fn length(a: V3) -> f32 {
    dot(a, a).sqrt()
}
fn unit(a: V3) -> V3 {
    let long = length(a);
    if long > 1e-8 {
        scaled(a, 1. / long)
    } else {
        [0., 1., 0.]
    }
}
fn luma(c: V3) -> f32 {
    dot(c, [0.2126, 0.7152, 0.0722])
}
/// Two directions square to `n`.
fn beside(n: V3) -> [V3; 2] {
    let up = if n[1].abs() < 0.9 {
        [0., 1., 0.]
    } else {
        [1., 0., 0.]
    };
    let a = unit(cross(up, n));
    [a, cross(n, a)]
}

/// Numbers that look random, and are the same every time.
struct Dice(u64);
impl Dice {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5851_f42d_4c95_7f2d)
    }
    fn roll(&mut self) -> f32 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
}

// ---- What there is to draw ----

/// A patch as it is drawn, with a place in the light's picture.
struct Sheet {
    material: u16,
    finish: Finish,
    /// Whether it is only ever seen from far away, and has no light of its own.
    far: bool,
    both_sides: bool,
    cols: usize,
    rows: usize,
    grid: Vec<Vertex>,
    /// How far along each column and row is, from 0 to 1.
    across: Vec<f32>,
    down: Vec<f32>,
    /// Its size in meters.
    size: [f32; 2],
    /// The middle and radius of a drum's round end.
    disc: Option<[f32; 3]>,
    side: Option<(usize, f32)>,
    min: V3,
    max: V3,
    /// Pixels it would like, and its place.
    want: [f32; 2],
    rect: [u32; 4],
}
fn at(v: &Vertex) -> V3 {
    [v[0], v[1], v[2]]
}
fn normal(v: &Vertex) -> V3 {
    unit([v[3], v[4], v[5]])
}

/// Faces that no seat could ever show, since something stands against them.
fn hidden(world: World, m: u16, min: V3, max: V3, n: V3) -> bool {
    if m == SkyDome as u16 {
        return false;
    }
    if let Some(file) = world.file() {
        // What faces away from all of its parts.
        return file.light.walls.iter().all(|[a, b]| {
            (0..3).any(|i| {
                n[i] > 0.99 && min[i] >= b[i] - 1e-3 || n[i] < -0.99 && max[i] <= a[i] + 1e-3
            })
        });
    }
    if world == World::Lake {
        // What stands on the cabin's floor or against its walls.
        let inside = max[0].abs().max(min[0].abs()) < 3.22 && min[2] > 36.79 && max[2] < 43.02;
        return m != Teak as u16
            && m != Beam as u16
            && inside
            && (n[1] < -0.99 && max[1] < -0.46
                || n[0] > 0.99 && min[0] > 3.15
                || n[0] < -0.99 && max[0] < -3.15
                || n[2] > 0.99 && min[2] > 42.93);
    }
    if world == World::Cinema {
        let outer = min[0] >= 5.28 && n[0] > 0.99
            || max[0] <= -5.28 && n[0] < -0.99
            || max[2] <= -4.25 && n[2] < -0.99
            || min[2] >= 6.34 && n[2] > 0.99
            || max[1] <= -2.55 && n[1] < -0.99
            || min[1] >= 3.33 && n[1] > 0.99;
        // The back of a chair's quilt is in its shell.
        return outer
            || m == Quilt as u16 && n[2] > 0.9 && max[1] < 2. && min[2] > -2.5 && max[2] < 5.5;
    }
    if max[1] <= -104.5 && n[1] < -0.99 {
        return true;
    }
    let [x, z] = [(min[0] + max[0]) / 2., (min[2] + max[2]) / 2.];
    let r = x.hypot(z);
    if r >= 50. && (m == Tower as u16 || m == Beacon as u16 || m == Metal as u16) {
        // The city's far sides, and roofs above and below the eyes.
        return (n[0] * x + n[2] * z) / r > 0.28
            || n[1] < -0.95 && max[1] < 2.4
            || n[1] > 0.95 && min[1] > 2.6;
    }
    let ours = min[0] >= -7.6 && max[0] <= 7.6 && min[2] >= -5.2 && max[2] <= 11.6;
    ours && (max[1] <= -1.18 && n[1] < -0.99
        || min[1] >= 2.88 && n[1] > 0.99
        || max[1] <= -0.92 && n[1] < -0.95 && m != Teak as u16)
        || min[2] >= 11.08 && max[2] <= 11.2 && n[2] > 0.99
        || min[2] >= 3.9
            && max[2] <= 11.2
            && (min[0] >= 7.08 && max[0] <= 7.2 && n[0] > 0.99
                || max[0] <= -7.08 && min[0] >= -7.2 && n[0] < -0.99)
}

/// Where eyes are that see the room: in its seats, and here and there on the
/// way through it.
fn eyes(world: World) -> Vec<V3> {
    let plan = world.plan();
    if world == World::Lake {
        let walks = [
            [0., 32.],
            [-1.9, 35.3],
            [1.9, 35.3],
            [0., 37.6],
            [-0.6, 40.4],
            [1.2, 40.],
            [2., 41.4],
        ];
        return (walks.iter())
            .map(|&[x, z]| [x, plan.ground.floor([x, z]) + walk::STANDS, z])
            .collect();
    }
    // From a stool one sees what one does standing there.
    let seats = plan.seats.iter().filter(|s| s.rest.lean > 0.);
    let mut all: Vec<V3> = seats.map(|s| s.eye).collect();
    if let Some(file) = world.file() {
        all.extend(&file.light.hearts)
    }
    if world == World::Penthouse {
        let walks = [
            [0., 2.6],
            [-4.5, 2.4],
            [-2., 5.],
            [-2.3, 9.4],
            [1.5, 6.],
            [3.2, 6.],
            [5.6, 7.],
        ];
        all.extend(walks.map(|at| {
            let [x, z] = at;
            [x, plan.ground.floor(at) + walk::STANDS, z]
        }))
    }
    all
}
/// Pixels per meter that a surface's light is worth.
fn worth(eyes: &[V3], finish: &Finish, min: V3, max: V3) -> f32 {
    let near = |eye: &V3| {
        let p: V3 = std::array::from_fn(|a| eye[a].clamp(min[a], max[a]));
        length(sub(*eye, p))
    };
    let far = eyes.iter().map(near).fold(f32::MAX, f32::min).max(0.7);
    let base = match (finish.layer, finish.kind) {
        (Layer::Metal, _) => 26.,
        (_, Kind::Lamp | Kind::Guide | Kind::Lens) => 0.,
        (Layer::Leaf, _) => 26.,
        (Layer::Carpet | Layer::Deck | Layer::Parquet | Layer::Walnut, _) => 90.,
        _ => 66.,
    };
    base / far.powf(0.5)
}

/// Which columns or rows of a patch of `n` are worth drawing.
fn kept(n: usize, m: u16, along: bool, cols: usize, thin: bool) -> Vec<usize> {
    match n {
        _ if m >= file::OWN => (0..=n).collect(),
        // The bedroom's bedding, and the sofa.
        17 if thin => vec![0, 4, 8, 9, 13, 17],
        17 => vec![0, 2, 4, 6, 8, 9, 11, 13, 15, 17],
        13 => vec![0, 2, 4, 6, 7, 9, 11, 13],
        // A valance is straight from top to bottom.
        6 if !along && cols == 160 && m == Brass as u16 => vec![0, 6],
        6 if !along && cols == 160 => vec![0, 2, 4, 6],
        36 if along && m == Piping as u16 => (0..=36).step_by(2).collect(),
        144 if along && m != Curtain as u16 => (0..=144).step_by(2).collect(),
        _ => (0..=n).collect(),
    }
}

/// Everything in the room as it will be drawn, without its place yet.
fn sheets(world: World, mesh: &Builder) -> Vec<Sheet> {
    let mut out = vec![];
    let eyes = eyes(world);
    // Give or take how far a head moves where it is.
    let highest = eyes.iter().map(|e| e[1]).fold(f32::MIN, f32::max) + 0.4;
    let lowest = eyes.iter().map(|e| e[1]).fold(f32::MAX, f32::min) - 0.4;
    for p in &mesh.patches {
        let vertex =
            |i: usize, j: usize| mesh.vertices[p.base_vertex as usize + j * (p.cols + 1) + i];
        let push = |out: &mut Vec<Sheet>,
                    grid: Vec<Vertex>,
                    cols: usize,
                    rows: usize,
                    disc: Option<[f32; 3]>| {
            let mut min = [f32::INFINITY; 3];
            let mut max = [f32::NEG_INFINITY; 3];
            let mut n = [0.; 3];
            for v in &grid {
                for a in 0..3 {
                    min[a] = min[a].min(v[a]);
                    max[a] = max[a].max(v[a])
                }
                n = add(n, normal(v))
            }
            if hidden(world, p.material, min, max, unit(n)) {
                return;
            }
            let point = |i: usize, j: usize| at(&grid[j * (cols + 1) + i]);
            let run = |points: Vec<V3>| -> (f32, Vec<f32>) {
                let mut sum = 0.;
                let mut all = vec![0.];
                for pair in points.windows(2) {
                    sum += length(sub(pair[1], pair[0])).max(1e-5);
                    all.push(sum)
                }
                (sum, all.iter().map(|x| x / sum).collect())
            };
            let (wide, across) = run((0..=cols).map(|i| point(i, rows / 2)).collect());
            let (high, down) = run((0..=rows).map(|j| point(cols / 2, j)).collect());
            let size = disc.map_or([wide, high], |[_, _, r]| [2. * r; 2]);
            let lie = Lie {
                min,
                max,
                cols: p.cols,
                rows: p.rows,
            };
            let finish = Finish::of(world, p.material, &lie);
            let r = ((min[0] + max[0]) / 2.).hypot((min[2] + max[2]) / 2.);
            let far = r > FAR || matches!(finish.kind, Kind::Sky | Kind::Tower | Kind::Streets);
            let worth = worth(&eyes, &finish, min, max);
            let want = if far {
                [0.; 2]
            } else if p.cols >= 16 && p.rows >= 5 {
                // Something small and round turns through all the light there
                // is within a few pixels.
                [(size[0] * worth).max(28.), (size[1] * worth).max(12.)]
            } else if disc.is_some() && finish.layer == Layer::Metal {
                // What shines on it goes by where its light is from, which the
                // browser has a quarter as many pixels of.
                size.map(|s| (s * worth).max(48.))
            } else {
                size.map(|s| s * worth)
            };
            let drapes = p.material == Mist as u16 && p.cols == 48;
            out.push(Sheet {
                material: p.material,
                finish,
                far,
                both_sides: p.material == Leaf as u16 || p.material == Curtain as u16 || drapes,
                cols,
                rows,
                grid,
                across,
                down,
                size,
                disc,
                side: p.side,
                min,
                max,
                want,
                rect: [0; 4],
            })
        };
        // Whether a row of it is one point, as in the middle of something round.
        let point =
            |j: usize| p.cols > 2 && (1..=p.cols).all(|i| at(&vertex(i, j)) == at(&vertex(0, j)));
        let closed = point(p.rows);
        if p.rows == 1 && (closed || point(0)) && vertex(0, 0)[4].abs() == 1. {
            let (hub, rim) = (vertex(0, closed as usize), vertex(0, !closed as usize));
            let r = (rim[0] - hub[0]).hypot(rim[2] - hub[2]).max(0.001);
            let all = (0..=1).flat_map(|j| (0..=p.cols).map(move |i| (i, j)));
            let disc = Some([hub[0], hub[2], r]);
            push(
                &mut out,
                all.map(|(i, j)| vertex(i, j)).collect(),
                p.cols,
                1,
                disc,
            );
            continue;
        }
        if closed && p.rows == 3 {
            // A drum: its side, and those of its ends that any eye is over or
            // under, which lie flat in the pictures.
            let rows = |a: usize, b: usize| {
                (a..=b)
                    .flat_map(|j| (0..=p.cols).map(move |i| (i, j)))
                    .map(|(i, j)| vertex(i, j))
            };
            let (hub, rim) = (vertex(0, 3), vertex(0, 2));
            let r = (rim[0] - hub[0]).hypot(rim[2] - hub[2]).max(0.001);
            let disc = Some([hub[0], hub[2], r]);
            push(&mut out, rows(0, 1).collect(), p.cols, 1, None);
            let end: Vec<Vertex> = rows(2, 3).collect();
            if hub[1] < highest {
                push(&mut out, end.clone(), p.cols, 1, disc)
            }
            let base = vertex(0, 0)[1];
            if base > lowest {
                let mut end = end;
                for v in &mut end {
                    (v[1], v[4]) = (base, -1.)
                }
                push(&mut out, end, p.cols, 1, disc)
            }
            continue;
        }
        let (a, b) = (at(&vertex(0, 0)), at(&vertex(p.cols, p.rows)));
        let thin = p.material == Mist as u16 && (a[1] - b[1]).abs() < 0.03;
        let cols = kept(p.cols, p.material, true, p.cols, thin);
        let rows = kept(p.rows, p.material, false, p.cols, thin);
        let grid = (rows.iter())
            .flat_map(|&j| cols.iter().map(move |&i| (i, j)))
            .map(|(i, j)| vertex(i, j))
            .collect();
        push(&mut out, grid, cols.len() - 1, rows.len() - 1, None)
    }
    out
}

/// Give each its place, as low as there is one, `scale` as large as it would
/// like, unless they do not all fit.
fn pack(sheets: &mut [Sheet], scale: f32, atlas: u32) -> bool {
    let even = |x: f32| ((x * scale / 2.).round() as u32 * 2).clamp(4, atlas / 2);
    let mut order: Vec<_> = (sheets.iter().enumerate())
        .filter(|(_, s)| s.want[0] > 0.)
        // What is high is laid down.
        .map(|(i, s)| {
            (
                i,
                even(s.want[0].max(s.want[1])),
                even(s.want[0].min(s.want[1])),
            )
        })
        .collect();
    order.sort_by_key(|&(i, w, h)| (std::cmp::Reverse((h, w)), i));
    // How high it is filled, from each x to the next.
    let mut line = vec![(GUTTER, GUTTER)];
    let end = |line: &[(u32, u32)], k: usize| line.get(k + 1).map_or(atlas, |l| l.0);
    for (i, w, h) in order {
        let (w, h) = (w + GUTTER, h + GUTTER);
        let mut best: Option<(u32, usize)> = None;
        for k in 0..line.len() {
            let x = line[k].0;
            if x + w > atlas {
                break;
            }
            let over = (line[k..].iter())
                .take_while(|l| l.0 < x + w)
                .map(|l| l.1)
                .max();
            let y = over.unwrap();
            if best.is_none_or(|b| y < b.0) {
                best = Some((y, k))
            }
        }
        let Some((y, k)) = best.filter(|b| b.0 + h <= atlas) else {
            return false;
        };
        let x = line[k].0;
        // What is left of the last part that it covers.
        let last = (k..line.len()).rfind(|&j| line[j].0 < x + w).unwrap();
        let rest = (end(&line, last) > x + w).then_some((x + w, line[last].1));
        line.splice(k..=last, [Some((x, y + h)), rest].into_iter().flatten());
        sheets[i].rect = [x, y, w - GUTTER, h - GUTTER]
    }
    true
}
fn pack_all(sheets: &mut [Sheet], atlas: u32) -> f32 {
    let (mut low, mut high) = (0.02, 6.);
    for _ in 0..18 {
        let mid = (low + high) / 2.;
        if pack(sheets, mid, atlas) {
            low = mid
        } else {
            high = mid
        }
    }
    assert!(pack(sheets, low, atlas), "the light does not fit");
    low
}

impl Sheet {
    /// Where on the grid a share of its width and height is, and how far into
    /// that cell.
    fn cell(shares: &[f32], x: f32) -> (usize, f32) {
        let i = shares
            .partition_point(|&s| s <= x)
            .clamp(1, shares.len() - 1)
            - 1;
        let k = (x - shares[i]) / (shares[i + 1] - shares[i]);
        (i, k.clamp(0., 1.))
    }
    fn spot(&self, u: f32, v: f32) -> (V3, V3) {
        if let Some([x, z, r]) = self.disc {
            let end = &self.grid[0];
            return (
                [x + (2. * u - 1.) * r, end[1], z + (2. * v - 1.) * r],
                normal(end),
            );
        }
        let ((i, a), (j, b)) = (Self::cell(&self.across, u), Self::cell(&self.down, v));
        let row = self.cols + 1;
        let corner = |di, dj| &self.grid[(j + dj) * row + i + di];
        let mix = |f: fn(&Vertex) -> V3| {
            let [top, low] = [0, 1].map(|dj| {
                add(
                    scaled(f(corner(0, dj)), 1. - a),
                    scaled(f(corner(1, dj)), a),
                )
            });
            add(scaled(top, 1. - b), scaled(low, b))
        };
        (mix(at), unit(mix(normal)))
    }
    /// Which of these its front is in, by two corners of each. What is in none of
    /// them is with the first.
    fn part(&self, walls: &[[V3; 2]]) -> usize {
        let mid = self.grid.len() / 2;
        let n = self.grid.iter().fold([0.; 3], |n, v| add(n, normal(v)));
        let middle = scaled(add(self.min, self.max), 0.5);
        let p = add(
            middle,
            scaled(
                if length(n) > 0.1 {
                    unit(n)
                } else {
                    normal(&self.grid[mid])
                },
                0.1,
            ),
        );
        (walls.iter())
            .position(|[a, b]| (0..3).all(|k| a[k] < p[k] && p[k] < b[k]))
            .unwrap_or(0)
    }
    /// Shares of its width and height at a corner of the grid.
    fn share(&self, i: usize, j: usize) -> [f32; 2] {
        match self.disc {
            Some([x, z, r]) => {
                let p = at(&self.grid[j * (self.cols + 1) + i]);
                [(p[0] - x) / r, (p[2] - z) / r].map(|k| 0.5 + 0.5 * k)
            }
            None => [self.across[i], self.down[j]],
        }
    }
    /// Whether its height goes across the light's picture.
    fn laid(&self) -> bool {
        self.want[1] > self.want[0]
    }
    /// Its place in the light's picture there. The outermost pixels have
    /// their middles on its edges.
    fn lit_at(&self, [u, v]: [f32; 2], atlas: u32) -> [f32; 2] {
        let [x, y, w, h] = self.rect.map(|k| k as f32);
        if w == 0. {
            return [0.; 2];
        }
        let [u, v] = if self.laid() { [v, u] } else { [u, v] };
        [x + 0.5 + u * (w - 1.), y + 0.5 + v * (h - 1.)].map(|k| k / atlas as f32)
    }
    /// The way u grows along the surface.
    fn along(&self, i: usize, j: usize) -> [V3; 2] {
        if self.disc.is_some() {
            return [[1., 0., 0.], [0., 0., 1.]];
        }
        let row = self.cols + 1;
        let point = |i: usize, j: usize| at(&self.grid[j * row + i]);
        let u = sub(
            point((i + 1).min(self.cols), j),
            point(i.saturating_sub(1), j),
        );
        let v = sub(
            point(i, (j + 1).min(self.rows)),
            point(i, j.saturating_sub(1)),
        );
        [u, v]
    }
    /// The same for a print. A box has it on its front and its back, and its
    /// other sides go on from the edges of that. On something round it goes round,
    /// and a sheet has it from its first corner.
    fn printed(
        &self,
        [u, v]: [f32; 2],
        [along, down]: [V3; 2],
        [x0, y0, x1, y1]: [f32; 4],
    ) -> ([f32; 2], [V3; 2]) {
        const EDGE: f32 = 0.012;
        let back = |v: V3| scaled(v, -1.);
        let round = self.disc.is_none()
            && self.cols > 2
            && length(sub(at(&self.grid[0]), at(&self.grid[self.cols]))) < 1e-4;
        let edge = |sign: f32| if sign > 0. { 1. - EDGE } else { EDGE };
        let ([a, b], ways) = match self.side {
            Some((2, sign)) if sign > 0. => ([u, 1. - v], [along, back(down)]),
            Some((2, _)) => ([1. - u, 1. - v], [back(along), back(down)]),
            Some((0, sign)) => ([edge(sign), 1. - u], [down, back(along)]),
            Some((_, sign)) => ([v, edge(-sign)], [down, along]),
            None if round => ([1. - u, 1. - v], [back(along), back(down)]),
            None => ([u, v], [along, down]),
        };
        ([x0 + (x1 - x0) * a, y0 + (y1 - y0) * b], ways)
    }
    /// Where in the material's picture a corner of the grid is, and which way
    /// that runs there.
    fn dressed(&self, i: usize, j: usize, dice: [f32; 2]) -> ([f32; 2], [V3; 2]) {
        let [u, v] = self.share(i, j);
        let [w, h] = self.size;
        let [along, down] = self.along(i, j);
        let tile = self.finish.tile;
        let p = at(&self.grid[j * (self.cols + 1) + i]);
        if let Some(cut) = self.finish.cut {
            return self.printed([u, v], [along, down], cut);
        }
        match self.finish.grain {
            // Hung the right way up, as whoever stands before it sees it.
            Grain::Whole if self.finish.kind == Kind::Print => {
                let n = normal(&self.grid[0]);
                let right = unit(cross([0., 1., 0.], n));
                let wide = dot(sub(self.max, self.min), right.map(f32::abs));
                let mid = scaled(add(self.min, self.max), 0.5);
                let u = 0.5 + dot(sub(p, mid), right) / wide.max(1e-3);
                let v = (self.max[1] - p[1]) / (self.max[1] - self.min[1]).max(1e-3);
                ([u, v], [right, [0., -1., 0.]])
            }
            Grain::Whole => ([u, v], [along, down]),
            Grain::Wall => {
                let [x, y, z] = p;
                let n = normal(&self.grid[0]);
                let (place, ways) = if n[1].abs() > 0.4 {
                    // Up the slope of a roof.
                    let up = n[1].abs();
                    ([z, x.abs() / up], [[0., 0., 1.], [x.signum(), 0., 0.]])
                } else if n[0].abs() > n[2].abs() {
                    ([z, y], [[0., 0., 1.], [0., 1., 0.]])
                } else {
                    ([x, y], [[1., 0., 0.], [0., 1., 0.]])
                };
                (place.map(|k| k / tile), ways)
            }
            Grain::Floor => ([p[0] / tile, p[2] / tile], [[1., 0., 0.], [0., 0., 1.]]),
            Grain::Middle => ([(u - 0.5) * w / tile, (v - 0.5) * h / tile], [along, down]),
            Grain::Long if h > w => (
                [v * h / tile + dice[0], u * w / tile + dice[1]],
                [down, along],
            ),
            Grain::Long => (
                [u * w / tile + dice[0], v * h / tile + dice[1]],
                [along, down],
            ),
        }
    }
}

// ---- The mesh as it is kept ----

/// Pictures a room is made of at most.
const SLOTS: usize = 24;
/// On top of a surface's kind, where all of it is one spot of its picture: room.vert
/// looks that up, and no pixel has to.
const PLAIN: u8 = 128;
#[derive(Default)]
struct Streams {
    /// In shares of a meter and of a picture: ROOM_UNITS.
    place: Vec<[i32; 3]>,
    normal: Vec<[i16; 4]>,
    along: Vec<[i8; 4]>,
    picture: Vec<[i32; 2]>,
    light: Vec<[u16; 2]>,
    tint: Vec<[u8; 4]>,
    make: Vec<[u8; 4]>,
}
/// Triangles that are near each other, to be drawn together.
struct Cluster {
    first: u32,
    count: u32,
    min: V3,
    max: V3,
}
fn encode(world: World, sheets: &[Sheet], atlas: u32) -> Vec<u8> {
    let mut slots: Vec<Layer> = vec![];
    // What is near goes first and hides what is behind it: large surfaces
    // after small ones, then the city, then the sky.
    let mut groups: BTreeMap<(u8, i32, i32, i32), Vec<usize>> = BTreeMap::new();
    for (i, s) in sheets.iter().enumerate() {
        let mid: V3 = std::array::from_fn(|a| (s.min[a] + s.max[a]) / 2.);
        let large = (0..3).any(|a| s.max[a] - s.min[a] > 3.6);
        let cell = |k: f32, size: f32| (k / size).floor() as i32;
        let key = match s.finish.kind {
            Kind::Sky => (3, 0, 0, 0),
            Kind::Streets => (2, 99, 0, 0),
            _ if s.far => {
                let turn = (mid[0].atan2(-mid[2]) / PI * 6.).floor() as i32;
                (2, cell(mid[0].hypot(mid[2]), 140.), turn, 0)
            }
            _ if large => (1, i as i32, 0, 0),
            _ => (0, cell(mid[2], 2.4), cell(mid[0], 2.4), cell(mid[1], 1.7)),
        };
        groups.entry(key).or_default().push(i)
    }
    let eye = match world {
        World::Lake => [0., 1.1, 38.5],
        _ => world.plan().seats[world.plan().home].eye,
    };
    let mut groups: Vec<_> = groups.into_iter().collect();
    let distance = |all: &[usize]| {
        let sum = (all.iter())
            .map(|&i| length(sub(scaled(add(sheets[i].min, sheets[i].max), 0.5), eye)))
            .sum::<f32>();
        sum / all.len() as f32
    };
    groups.sort_by(|a, b| (a.0.0.cmp(&b.0.0)).then(distance(&a.1).total_cmp(&distance(&b.1))));
    let mut out = Streams::default();
    let mut indices: Vec<u32> = vec![];
    let mut clusters = vec![];
    for (_, all) in groups {
        let first = indices.len() as u32;
        let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for i in all {
            let s = &sheets[i];
            // What it differs by, of a file's which of its parts it is in.
            let part = world.file().map(|f| s.part(&f.light.walls) as f32 / 2.);
            for a in 0..3 {
                min[a] = min[a].min(s.min[a]);
                max[a] = max[a].max(s.max[a])
            }
            let slot = slots
                .iter()
                .position(|&l| l == s.finish.layer)
                .unwrap_or_else(|| {
                    slots.push(s.finish.layer);
                    slots.len() - 1
                });
            let mut dice = Dice::new(i as u64);
            let dice = [dice.roll(), dice.roll()];
            let base = out.place.len() as u32;
            for j in 0..=s.rows {
                for i in 0..=s.cols {
                    let v = &s.grid[j * (s.cols + 1) + i];
                    let n = normal(v);
                    let (picture, [u, down]) = s.dressed(i, j, dice);
                    // Square to the normal, with the side v goes to beside it.
                    let u = unit(sub(u, scaled(n, dot(u, n))));
                    let side = if dot(cross(n, u), down) < 0. { -1. } else { 1. };
                    let light = s.lit_at(s.share(i, j), atlas);
                    let short = |x: f32| (x.clamp(-1., 1.) * 32767.).round() as i16;
                    let byte = |x: f32| (x.clamp(0., 1.) * 255.).round() as u8;
                    let [place, along] = ROOM_UNITS;
                    out.place.push(at(v).map(|x| (x * place).round() as i32));
                    out.normal
                        .push([n[0], n[1], n[2], part.unwrap_or(v[7])].map(short));
                    out.along
                        .push([u[0], u[1], u[2], side].map(|x| (x * 127.).round() as i8));
                    out.picture
                        .push(picture.map(|x| (x * along).round() as i32));
                    out.light.push(light.map(|x| (x * 65535.).round() as u16));
                    let [r, g, b] = s.finish.tint.map(|c| byte(c.sqrt()));
                    out.tint.push([r, g, b, byte(s.finish.metal)]);
                    out.make.push([
                        slot as u8,
                        s.finish.kind as u8 | if s.finish.plain() { PLAIN } else { 0 },
                        byte(s.finish.rough / 2.),
                        byte(s.finish.sheen),
                    ])
                }
            }
            for [a, b, c] in triangles(s) {
                indices.extend([a, b, c].map(|k| base + k));
                if s.both_sides {
                    indices.extend([a, c, b].map(|k| base + k))
                }
            }
        }
        clusters.push(Cluster {
            first,
            count: indices.len() as u32 - first,
            min,
            max,
        })
    }
    assert!(slots.len() <= SLOTS);
    let mut file = b"VRR2".to_vec();
    for n in [out.place.len(), indices.len(), clusters.len()] {
        file.extend((n as u32).to_le_bytes())
    }
    file.extend((0..SLOTS).map(|i| slots.get(i).map_or(255, |&l| l as u8)));
    for c in &clusters {
        file.extend([c.first, c.count].map(u32::to_le_bytes).as_flattened());
        for p in [c.min, c.max] {
            file.extend(p.map(f32::to_le_bytes).as_flattened())
        }
    }
    each(&mut file, &out.place, 4);
    each(&mut file, &out.picture, 4);
    each(&mut file, &out.normal, 2);
    each(&mut file, &out.light, 2);
    each(&mut file, &out.along, 1);
    each(&mut file, &out.tint, 1);
    each(&mut file, &out.make, 1);
    each(
        &mut file,
        &indices.iter().map(|&i| [i]).collect::<Vec<_>>(),
        4,
    );
    file
}
/// Writes the first number of every one of `all`, then every second one, each
/// of so many `bytes`. What is written is how far it is from the one before,
/// with the sign in the lowest bit, and of all of them the lowest bytes first.
/// Gzip makes a third of that of what it makes of whole vertices.
pub(super) fn each<T: Copy + TryInto<i64, Error: std::fmt::Debug>, const N: usize>(
    file: &mut Vec<u8>,
    all: &[[T; N]],
    bytes: u32,
) {
    let spare = 64 - 8 * bytes;
    for a in 0..N {
        let mut last = 0i64;
        let steps: Vec<u64> = (all.iter())
            .map(|t| {
                let now = t[a].try_into().unwrap();
                // Round the ends of what so many bytes can hold.
                let step = ((now - last) << spare) >> spare;
                last = now;
                ((step << 1) ^ (step >> 63)) as u64
            })
            .collect();
        for b in 0..bytes {
            file.extend(steps.iter().map(|s| (s >> (8 * b)) as u8))
        }
    }
}
/// Triangles over a sheet's own corners, turned to face the way it does.
fn triangles(s: &Sheet) -> Vec<[u32; 3]> {
    let mut out = vec![];
    let row = s.cols as u32 + 1;
    for j in 0..s.rows as u32 {
        for i in 0..s.cols as u32 {
            let k = j * row + i;
            for [a, b, c] in [[k, k + 1, k + row], [k + row, k + 1, k + row + 1]] {
                let v = [a, b, c].map(|i| &s.grid[i as usize]);
                let face = cross(sub(at(v[1]), at(v[0])), sub(at(v[2]), at(v[0])));
                if length(face) < 1e-9 {
                    continue;
                }
                let mean = v.iter().fold([0.; 3], |sum, v| add(sum, normal(v)));
                let mean = match s.finish.kind {
                    Kind::Sky => scaled(at(v[0]), -1.),
                    _ => mean,
                };
                out.push(if dot(face, mean) < 0. {
                    [a, c, b]
                } else {
                    [a, b, c]
                })
            }
        }
    }
    out
}

// ---- Rays ----

struct Triangle {
    a: V3,
    ab: V3,
    ac: V3,
    sheet: u32,
    /// Places in the light's picture, in pixels.
    lit: [[f32; 2]; 3],
}
#[derive(Clone, Copy)]
struct Node {
    min: V3,
    /// The first child, or the first triangle of a leaf.
    first: u32,
    max: V3,
    /// Triangles, or none for what has children.
    count: u32,
}
struct Hit {
    distance: f32,
    triangle: u32,
    u: f32,
    v: f32,
}
struct Tree {
    nodes: Vec<Node>,
    triangles: Vec<Triangle>,
}
impl Tree {
    fn new(triangles: Vec<Triangle>) -> Self {
        let bounds: Vec<[V3; 2]> = (triangles.iter())
            .map(|t| {
                let p = [t.a, add(t.a, t.ab), add(t.a, t.ac)];
                [
                    std::array::from_fn(|a| p[0][a].min(p[1][a]).min(p[2][a])),
                    std::array::from_fn(|a| p[0][a].max(p[1][a]).max(p[2][a])),
                ]
            })
            .collect();
        let mut order: Vec<usize> = (0..triangles.len()).collect();
        let mut nodes = vec![];
        Self::split(&bounds, &mut order, 0, &mut nodes, 0);
        let mut taken: Vec<_> = triangles.into_iter().map(Some).collect();
        Self {
            nodes,
            triangles: order.iter().map(|&i| taken[i].take().unwrap()).collect(),
        }
    }
    /// Fill in node `at` with `order`, whose first is triangle `first`.
    fn split(
        bounds: &[[V3; 2]],
        order: &mut [usize],
        first: usize,
        nodes: &mut Vec<Node>,
        at: usize,
    ) {
        let around = |all: &[usize]| {
            all.iter().fold(
                [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]],
                |[a, b], &i| {
                    let [c, d] = bounds[i];
                    [
                        std::array::from_fn(|k| a[k].min(c[k])),
                        std::array::from_fn(|k| b[k].max(d[k])),
                    ]
                },
            )
        };
        let area = |[a, b]: [V3; 2]| {
            let d = sub(b, a);
            d[0] * d[1] + d[1] * d[2] + d[2] * d[0]
        };
        let [min, max] = around(order);
        if nodes.len() <= at {
            nodes.resize(
                at + 1,
                Node {
                    min,
                    max,
                    first: 0,
                    count: 0,
                },
            )
        }
        nodes[at] = Node {
            min,
            max,
            first: first as u32,
            count: order.len() as u32,
        };
        if order.len() <= 4 {
            return;
        }
        // The best of a few places to cut along each axis.
        let middle = |i: usize, axis: usize| bounds[i][0][axis] + bounds[i][1][axis];
        let mut best = (f32::INFINITY, 0, 0.);
        for axis in 0..3 {
            let low = order
                .iter()
                .map(|&i| middle(i, axis))
                .fold(f32::INFINITY, f32::min);
            let high = order
                .iter()
                .map(|&i| middle(i, axis))
                .fold(f32::NEG_INFINITY, f32::max);
            if high - low < 1e-6 {
                continue;
            }
            const BINS: usize = 12;
            let mut bins = [([[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]], 0usize); BINS];
            let bin =
                |i| (((middle(i, axis) - low) / (high - low) * BINS as f32) as usize).min(BINS - 1);
            for &i in order.iter() {
                let (around, count) = &mut bins[bin(i)];
                for k in 0..3 {
                    around[0][k] = around[0][k].min(bounds[i][0][k]);
                    around[1][k] = around[1][k].max(bounds[i][1][k])
                }
                *count += 1
            }
            let join = |[a, b]: [V3; 2], [c, d]: [V3; 2]| -> [V3; 2] {
                [
                    std::array::from_fn(|k| a[k].min(c[k])),
                    std::array::from_fn(|k| b[k].max(d[k])),
                ]
            };
            for cut in 1..BINS {
                let side = |all: &[([V3; 2], usize)]| {
                    all.iter().fold(
                        ([[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]], 0),
                        |(a, n), (b, m)| (join(a, *b), n + m),
                    )
                };
                let ((a, n), (b, m)) = (side(&bins[..cut]), side(&bins[cut..]));
                if n == 0 || m == 0 {
                    continue;
                }
                let cost = area(a) * n as f32 + area(b) * m as f32;
                if cost < best.0 {
                    best = (cost, axis, low + (high - low) * cut as f32 / BINS as f32)
                }
            }
        }
        let (cost, axis, cut) = best;
        if cost == f32::INFINITY {
            return;
        }
        order.sort_by_key(|&a| middle(a, axis) >= cut);
        let left = order.partition_point(|&i| middle(i, axis) < cut);
        if left == 0 || left == order.len() {
            return;
        }
        let child = nodes.len();
        nodes.resize(
            child + 2,
            Node {
                min,
                max,
                first: 0,
                count: 0,
            },
        );
        nodes[at].first = child as u32;
        nodes[at].count = 0;
        let (a, b) = order.split_at_mut(left);
        Self::split(bounds, a, first, nodes, child);
        Self::split(bounds, b, first + left, nodes, child + 1);
    }
    /// The nearest thing along a ray, or with `any` whichever comes first.
    fn cast(&self, from: V3, way: V3, reach: f32, any: bool) -> Option<Hit> {
        let over = way.map(|x| {
            if x.abs() < 1e-9 {
                1e9f32.copysign(x)
            } else {
                1. / x
            }
        });
        let enter = |n: &Node, reach: f32| {
            let (mut near, mut far) = (0f32, reach);
            for a in 0..3 {
                let (t, s) = (
                    (n.min[a] - from[a]) * over[a],
                    (n.max[a] - from[a]) * over[a],
                );
                near = near.max(t.min(s));
                far = far.min(t.max(s))
            }
            if near <= far { near } else { f32::INFINITY }
        };
        let mut found: Option<Hit> = None;
        let mut reach = reach;
        let mut stack = [0u32; 64];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let node = &self.nodes[stack[top] as usize];
            if enter(node, reach) == f32::INFINITY {
                continue;
            }
            if node.count == 0 {
                let (a, b) = (node.first, node.first + 1);
                let near = [a, b].map(|i| enter(&self.nodes[i as usize], reach));
                let order = if near[0] < near[1] { [b, a] } else { [a, b] };
                for i in order {
                    if near[(i - a) as usize] < f32::INFINITY {
                        stack[top] = i;
                        top += 1
                    }
                }
                continue;
            }
            for i in node.first..node.first + node.count {
                let t = &self.triangles[i as usize];
                let p = cross(way, t.ac);
                let det = dot(t.ab, p);
                if det.abs() < 1e-12 {
                    continue;
                }
                let s = sub(from, t.a);
                let u = dot(s, p) / det;
                if !(0. ..=1.).contains(&u) {
                    continue;
                }
                let q = cross(s, t.ab);
                let v = dot(way, q) / det;
                let distance = dot(t.ac, q) / det;
                if v < 0. || u + v > 1. || distance < 1e-4 || distance >= reach {
                    continue;
                }
                let hit = Hit {
                    distance,
                    triangle: i,
                    u,
                    v,
                };
                if any {
                    return Some(hit);
                }
                reach = distance;
                found = Some(hit)
            }
        }
        found
    }
    fn clear(&self, from: V3, way: V3, reach: f32) -> bool {
        self.cast(from, way, reach, true).is_none()
    }
}

// ---- Light ----

/// Light of each kind, with where it mostly comes from.
#[derive(Clone, Copy, Default)]
struct Gathered {
    light: [V3; GROUPS],
    way: [V3; GROUPS],
}
impl Gathered {
    fn add(&mut self, group: usize, light: V3, way: V3) {
        self.light[group] = add(self.light[group], light);
        self.way[group] = add(self.way[group], scaled(way, luma(light)))
    }
    fn join(&mut self, other: &Self, k: f32) {
        for g in 0..GROUPS {
            self.light[g] = add(self.light[g], scaled(other.light[g], k));
            self.way[g] = add(self.way[g], scaled(other.way[g], k))
        }
    }
}
/// What came by each ray, summed up, with how much that differed from one to
/// the next.
#[derive(Clone, Copy, Default)]
struct Tally {
    sum: Gathered,
    squares: [f32; GROUPS],
}
impl Tally {
    fn add(&mut self, group: usize, light: V3, way: V3) {
        self.sum.add(group, light, way);
        self.squares[group] += luma(light).powi(2)
    }
    /// How far off the brightness could be, squared, after `rays` of them.
    fn doubt(&self, rays: usize) -> [f32; GROUPS] {
        std::array::from_fn(|g| {
            (self.squares[g] - luma(self.sum.light[g]).powi(2) / rays as f32).max(0.)
        })
    }
}
struct Lamp {
    corners: [V3; 3],
    normal: V3,
    group: usize,
    shed: V3,
}
/// A part of a lamp.
struct Piece {
    corners: [V3; 3],
    area: f32,
    lamp: u32,
    /// How likely this and all before it are to be looked at from round one
    /// place.
    odds: f32,
}
/// A triangle's halves, and how long the side is that was cut.
fn halves([a, b, c]: [V3; 3]) -> (f32, [[V3; 3]; 2]) {
    let long = |a, b| length(sub(a, b));
    let (ab, bc, ca) = (long(a, b), long(b, c), long(c, a));
    let (long, [a, b, c]) = if ab >= bc.max(ca) {
        (ab, [a, b, c])
    } else if bc >= ca {
        (bc, [b, c, a])
    } else {
        (ca, [c, a, b])
    };
    let mid = scaled(add(a, b), 0.5);
    (long, [[a, mid, c], [mid, b, c]])
}
struct Stage {
    world: World,
    sheets: Vec<Sheet>,
    tree: Tree,
    lamps: Vec<Lamp>,
    /// Each with which kind of the film's light it is.
    screens: Vec<(usize, Screen)>,
    atlas: u32,
}
/// A pixel of the light's picture that shows a surface.
struct Spot {
    pixel: u32,
    sheet: u32,
    /// Shares of the surface, and how much of them the pixel takes.
    at: [f32; 2],
    wide: [f32; 2],
    /// Which square of the surface it is in.
    square: u32,
}
/// Pixels across a square, in all of which the same lamps matter.
const SQUARE: u32 = 4;
/// The upper left corners of all squares.
fn squares(w: u32, h: u32) -> impl Iterator<Item = (u32, u32)> {
    let steps = |n: u32| (0..n).step_by(SQUARE as usize);
    steps(h).flat_map(move |j| steps(w).map(move |i| (j, i)))
}
/// Light from another surface counts as this much at most.
const BLOT: f32 = 4.;
impl Stage {
    fn new(world: World, atlas: u32) -> Self {
        let mut sheets = sheets(world, &world.baked());
        let scale = pack_all(&mut sheets, atlas);
        let mut all = vec![];
        let mut lamps = vec![];
        for (k, s) in sheets.iter().enumerate().filter(|(_, s)| !s.far) {
            let shed = s.finish.shed(world);
            for tri in triangles(s) {
                let p = tri.map(|i| at(&s.grid[i as usize]));
                let row = s.cols + 1;
                let lit = tri.map(|i| {
                    let i = i as usize;
                    s.lit_at(s.share(i % row, i / row), atlas)
                        .map(|x| x * atlas as f32)
                });
                let (ab, ac) = (sub(p[1], p[0]), sub(p[2], p[0]));
                let face = cross(ab, ac);
                if luma(shed) > 0. {
                    lamps.push(Lamp {
                        corners: p,
                        normal: unit(face),
                        group: lamps_in(world, s.finish.kind == Kind::Guide),
                        shed,
                    })
                }
                all.push(Triangle {
                    a: p[0],
                    ab,
                    ac,
                    sheet: k as u32,
                    lit,
                })
            }
        }
        eprintln!(
            "{world:?}: {} surfaces, {} triangles, {} of lamps, {:.0} pixels a meter at best",
            sheets.len(),
            all.len(),
            lamps.len(),
            scale * 90.
        );
        let parts = &world.plan().parts;
        let screens = match world.file() {
            // The film is on all of them at once, whatever part one is in.
            Some(_) => std::iter::once(&parts[0].screen)
                .chain(&parts[0].copies)
                .map(|s| (0, *s))
                .collect(),
            None => parts.iter().map(|p| p.screen).enumerate().collect(),
        };
        Self {
            world,
            sheets,
            screens,
            tree: Tree::new(all),
            lamps,
            atlas,
        }
    }
    /// All of them, those of a small square of a surface after each other.
    fn spots(&self) -> Vec<Spot> {
        let mut out = vec![];
        for (k, s) in self.sheets.iter().enumerate() {
            let [x, y, w, h] = s.rect;
            let wide = [w, h].map(|n| 1. / (n.max(2) - 1) as f32);
            let turned = |[a, b]: [f32; 2]| if s.laid() { [b, a] } else { [a, b] };
            for (top, left) in squares(w, h) {
                for j in top..(top + SQUARE).min(h) {
                    for i in left..(left + SQUARE).min(w) {
                        out.push(Spot {
                            pixel: (y + j) * self.atlas + x + i,
                            sheet: k as u32,
                            at: turned([i as f32 * wide[0], j as f32 * wide[1]]),
                            wide: turned(wide),
                            square: (top << 16) | left,
                        })
                    }
                }
            }
        }
        out
    }
    /// What each lamp could give round `spots`, which lie next to each other.
    /// Next to a long one almost all of it comes from what is nearest, so
    /// lamps are in pieces that are small for how far off they are.
    fn odds(&self, spots: &[Spot]) -> Vec<Piece> {
        let here = [0, spots.len() - 1]
            .map(|i| self.sheets[spots[i].sheet as usize].spot(spots[i].at[0], spots[i].at[1]));
        let mut out: Vec<Piece> = vec![];
        let mut sum = 0.;
        let mut left = vec![];
        for (k, lamp) in self.lamps.iter().enumerate() {
            left.push(lamp.corners);
            while let Some(corners) = left.pop() {
                let [a, b, c] = corners;
                let mid = scaled(add(a, add(b, c)), 1. / 3.);
                let (long, halves) = halves(corners);
                let far = here.map(|(p, _)| length(sub(mid, p)));
                if long > (0.5 * far[0].min(far[1])).max(0.015) {
                    left.extend(halves);
                    continue;
                }
                let area = length(cross(sub(b, a), sub(c, a))) / 2.;
                let mut much = 0.;
                for ((p, n), far) in here.iter().zip(far) {
                    let to = sub(mid, *p);
                    // Give or take how large the piece and the square are.
                    let off = (0.6 * long + 0.02) / (far + 0.02);
                    let faces = (dot(to, *n) / far.max(1e-6) + off).clamp(0., 1.);
                    let shines = (-dot(to, lamp.normal) / far.max(1e-6) + off).clamp(0., 1.);
                    much += area * luma(lamp.shed) * faces * shines / (far * far + 1e-3)
                }
                if much > 0. {
                    sum += much;
                    out.push(Piece {
                        corners,
                        area,
                        lamp: k as u32,
                        odds: sum,
                    })
                }
            }
        }
        out
    }
    /// Somewhere in a pixel, just off the surface.
    fn stand(&self, spot: &Spot, dice: &mut Dice) -> (V3, V3) {
        let s = &self.sheets[spot.sheet as usize];
        let edge = spot.wide.map(|w| w * 0.12);
        let near = |i: usize, dice: &mut Dice| {
            (spot.at[i] + (dice.roll() - 0.5) * spot.wide[i]).clamp(edge[i], 1. - edge[i])
        };
        let (u, v) = (near(0, dice), near(1, dice));
        let (p, mut n) = s.spot(u, v);
        if s.material == Leaf as u16 && n[1] < 0. {
            n = scaled(n, -1.)
        }
        (add(p, scaled(n, 8e-4)), n)
    }
    /// What comes straight from lamps, the screen and the sun, as the share
    /// of a white surface's light.
    fn straight(&self, spot: &Spot, pieces: &[Piece], rays: usize, dice: &mut Dice) -> Tally {
        let mut out = Tally::default();
        // The film: evenly over each screen it may be on.
        for &(part, screen) in &self.screens {
            let pose = Pose(screen.pose());
            let facing = pose.axis(2);
            let area = 4. * screen.half[0] * screen.half[1];
            let side = (rays as f32).sqrt().ceil() as usize;
            for k in 0..side * side {
                let (p, n) = self.stand(spot, dice);
                let share =
                    |i: usize, dice: &mut Dice| (i as f32 + dice.roll()) / side as f32 * 2. - 1.;
                let (x, y) = (share(k % side, dice), share(k / side, dice));
                let to = pose.apply([x * screen.half[0], y * screen.half[1], 0.012]);
                let way = sub(to, p);
                let far = length(way).max(0.02);
                let way = scaled(way, 1. / far);
                let much = dot(way, n).max(0.) * (-dot(way, facing)).max(0.) * area
                    / (PI * far * far * (side * side) as f32);
                if much > 1e-7 && self.tree.clear(p, way, far - 0.004) {
                    out.add(FILM + part, [much; 3], way)
                }
            }
        }
        // Lamps: those that could give more are looked at more often.
        let all = pieces.last().map_or(0., |p| p.odds);
        for k in 0..if all > 0. { rays } else { 0 } {
            let (p, n) = self.stand(spot, dice);
            let pick = (k as f32 + dice.roll()) / rays as f32 * all;
            let i = pieces
                .partition_point(|p| p.odds <= pick)
                .min(pieces.len() - 1);
            let piece = &pieces[i];
            let lamp = &self.lamps[piece.lamp as usize];
            let odds = (piece.odds - if i > 0 { pieces[i - 1].odds } else { 0. }) / all;
            let (mut x, mut y) = (dice.roll(), dice.roll());
            if x + y > 1. {
                (x, y) = (1. - x, 1. - y)
            }
            let [a, b, c] = piece.corners;
            let to = add(a, add(scaled(sub(b, a), x), scaled(sub(c, a), y)));
            let way = sub(to, p);
            let far = length(way).max(0.015);
            let way = scaled(way, 1. / far);
            let much = dot(way, n).max(0.) * (-dot(way, lamp.normal)).max(0.) * piece.area
                / (PI * far * far * odds * rays as f32);
            if much > 0. && self.tree.clear(p, way, far - 0.004) {
                out.add(lamp.group, scaled(lamp.shed, much), way)
            }
        }
        // The sun, or the moon, which are not points.
        let through = self.world.file().map_or(1., |f| f.light.sun);
        for (group, sun) in suns(self.world).iter().enumerate() {
            let toward = unit(sun.toward);
            let [a, b] = beside(toward);
            for k in 0..rays {
                let (p, n) = self.stand(spot, dice);
                let share = (k as f32 + dice.roll()) / rays as f32;
                let (r, t) = (share.sqrt() * sun.wide, dice.roll() * 2. * PI);
                let way = unit(add(
                    toward,
                    add(scaled(a, r * t.cos()), scaled(b, r * t.sin())),
                ));
                let much = dot(way, n);
                if much > 0. && self.tree.clear(p, way, 1e4) {
                    out.add(group, scaled(sun.light, through * much / rays as f32), way)
                }
            }
        }
        out
    }
    /// What `p` sees along `way`: light of each kind, given what is on every
    /// surface. None from behind a surface, where nothing is.
    fn seen(&self, p: V3, way: V3, lit: &[Gathered], lamps: bool) -> Option<([V3; GROUPS], f32)> {
        let mut out = [[0.; 3]; GROUPS];
        let Some(hit) = self.tree.cast(p, way, 1e4, false) else {
            let skies = suns(self.world).len();
            for (g, light) in out.iter_mut().take(skies).enumerate() {
                *light = air(self.world, g, way)
            }
            return Some((out, 1e4));
        };
        let t = &self.tree.triangles[hit.triangle as usize];
        let s = &self.sheets[t.sheet as usize];
        if dot(cross(t.ab, t.ac), way) > 0. && !s.both_sides {
            return None;
        }
        if luma(s.finish.shed(self.world)) > 0. {
            if lamps {
                let g = lamps_in(self.world, s.finish.kind == Kind::Guide);
                out[g] = s.finish.shed(self.world)
            }
            return Some((out, hit.distance));
        }
        if s.rect[2] == 0 {
            return Some((out, hit.distance));
        }
        let w = 1. - hit.u - hit.v;
        let [x, y] = [0, 1].map(|a| t.lit[0][a] * w + t.lit[1][a] * hit.u + t.lit[2][a] * hit.v);
        let on = &lit[y as usize * self.atlas as usize + x as usize];
        // Metal shows what is around it, which is about as bright.
        let gives = scaled(s.finish.tint, 1. - 0.45 * s.finish.metal);
        for (out, on) in out.iter_mut().zip(&on.light) {
            // A few rays that end next to a lamp would each leave a blot.
            *out = times(*on, scaled(gives, BLOT / luma(*on).max(BLOT)))
        }
        Some((out, hit.distance))
    }
    /// What comes from everything else. The share of rays that end behind
    /// something is how much the pixel is inside it.
    fn around(&self, spot: &Spot, rays: usize, lit: &[Gathered], dice: &mut Dice) -> (Tally, f32) {
        let mut out = Tally::default();
        let mut lost = 0;
        let side = (rays as f32).sqrt().ceil() as usize;
        for k in 0..side * side {
            let (p, n) = self.stand(spot, dice);
            let [a, b] = beside(n);
            let x = ((k % side) as f32 + dice.roll()) / side as f32;
            let y = ((k / side) as f32 + dice.roll()) / side as f32;
            let (r, t) = (x.sqrt(), y * 2. * PI);
            let up = (1. - x).max(0.).sqrt();
            let way = unit(add(
                scaled(n, up),
                add(scaled(a, r * t.cos()), scaled(b, r * t.sin())),
            ));
            match self.seen(p, way, lit, false) {
                Some((light, _)) => {
                    for (g, light) in light.into_iter().enumerate() {
                        out.add(g, scaled(light, 1. / (side * side) as f32), way)
                    }
                }
                None => lost += 1,
            }
        }
        (out, lost as f32 / (side * side) as f32)
    }
}

/// Run `f` for every one of `all` on every core, in order.
fn spread<T: Sync, R: Send>(all: &[T], f: impl Fn(usize, &T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    const PART: usize = 512;
    let mut parts: Vec<(usize, Vec<R>)> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..std::thread::available_parallelism().map_or(4, |n| n.get()))
            .map(|_| {
                scope.spawn(|| {
                    let mut done = vec![];
                    loop {
                        let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(part) = all.chunks(PART).nth(k) else {
                            return done;
                        };
                        let out = (part.iter().enumerate()).map(|(i, t)| f(k * PART + i, t));
                        done.push((k, out.collect()))
                    }
                })
            })
            .collect();
        threads
            .into_iter()
            .flat_map(|t| t.join().unwrap())
            .collect()
    });
    parts.sort_by_key(|p| p.0);
    parts.into_iter().flat_map(|p| p.1).collect()
}

/// Evens out what few rays left uneven within each surface, but no more than
/// that can explain: the edge of a shadow stays. `doubt` is how far off each
/// may be, and `buried` how much of each is inside something.
fn smooth(
    stage: &Stage,
    spots: &[Spot],
    rough: &[(Tally, f32)],
    rays: usize,
    reach: i32,
) -> Vec<Gathered> {
    let size = (stage.atlas * stage.atlas) as usize;
    let mut place = vec![u32::MAX; size];
    for (i, s) in spots.iter().enumerate() {
        place[s.pixel as usize] = i as u32
    }
    let doubts: Vec<_> = rough.iter().map(|(t, _)| t.doubt(rays)).collect();
    // One's own doubt is itself in doubt: that of those round it helps.
    let near = |s: &Spot, reach: i32, f: &mut dyn FnMut(usize, i32)| {
        let [x, y, w, h] = stage.sheets[s.sheet as usize].rect.map(|k| k as i32);
        let (i, j) = (
            (s.pixel % stage.atlas) as i32,
            (s.pixel / stage.atlas) as i32,
        );
        for b in (j - reach).max(y)..=(j + reach).min(y + h - 1) {
            for a in (i - reach).max(x)..=(i + reach).min(x + w - 1) {
                let far = (a - i).pow(2) + (b - j).pow(2);
                f(
                    place[b as usize * stage.atlas as usize + a as usize] as usize,
                    far,
                )
            }
        }
    };
    let doubts: Vec<[f32; GROUPS]> = spread(spots, |_, s| {
        let (mut sum, mut all) = ([0.; GROUPS], 0.);
        near(s, 2, &mut |k, _| {
            for g in 0..GROUPS {
                sum[g] += doubts[k][g]
            }
            all += 1.
        });
        sum.map(|d| d / all)
    });
    spread(spots, |i, s| {
        let mut out = Gathered::default();
        let mut all = [0.; GROUPS];
        let mine = rough[i].0.sum.light.map(luma);
        near(s, reach, &mut |k, far| {
            let (tally, buried) = &rough[k];
            let base = (-far as f32 / (0.5 * (reach * reach) as f32)).exp()
                * (1.02 - buried).max(0.02).powi(2);
            for g in 0..GROUPS {
                let apart = (luma(tally.sum.light[g]) - mine[g]).powi(2);
                let could = doubts[i][g] + doubts[k][g] + 1e-9;
                let weight = base * (-(apart / could - 1.).max(0.) / 4.).exp();
                out.light[g] = add(out.light[g], scaled(tally.sum.light[g], weight));
                out.way[g] = add(out.way[g], scaled(tally.sum.way[g], weight));
                all[g] += weight
            }
        });
        for g in 0..GROUPS {
            let k = 1. / all[g].max(1e-20);
            out.light[g] = scaled(out.light[g], k);
            out.way[g] = scaled(out.way[g], k)
        }
        out
    })
}

/// The light on everything.
fn light(stage: &Stage, detail: f32) -> Vec<Gathered> {
    let spots = stage.spots();
    let many = |n: f32| ((n * detail) as usize).max(4);
    let begun = std::time::Instant::now();
    let squares: Vec<&[Spot]> =
        (spots.chunk_by(|a, b| (a.sheet, a.square) == (b.sheet, b.square))).collect();
    let rays = many(64.);
    let straight: Vec<(Tally, f32)> = spread(&squares, |i, square| {
        let pieces = stage.odds(square);
        let mut dice = Dice::new(i as u64);
        (square.iter())
            .map(|s| (stage.straight(s, &pieces, rays, &mut dice), 0.))
            .collect::<Vec<_>>()
    })
    .into_iter()
    .flatten()
    .collect();
    eprintln!("straight: {:.1} s", begun.elapsed().as_secs_f32());
    let straight = smooth(stage, &spots, &straight, rays, 2);
    let mut lit = vec![Gathered::default(); (stage.atlas * stage.atlas) as usize];
    for (s, g) in spots.iter().zip(&straight) {
        lit[s.pixel as usize] = *g
    }
    for (turn, rays) in [36., 36., 49., 256.].into_iter().enumerate() {
        // As many as make a square: see `around`.
        let rays = ((many(rays) as f32).sqrt().ceil() as usize).pow(2);
        let around = spread(&spots, |i, s| {
            let mut dice = Dice::new((turn as u64 + 1) << 32 | i as u64);
            stage.around(s, rays, &lit, &mut dice)
        });
        // It changes slowly from one place to the next.
        let even = smooth(stage, &spots, &around, rays, 4);
        for ((s, a), b) in spots.iter().zip(&straight).zip(&even) {
            let on = &mut lit[s.pixel as usize];
            *on = *a;
            on.join(b, 1.)
        }
        if turn == 3 {
            let mut buried = vec![1f32; lit.len()];
            for (s, (_, lost)) in spots.iter().zip(&around) {
                buried[s.pixel as usize] = *lost
            }
            bleed(stage, &mut lit, &buried)
        }
        eprintln!("turn {turn}: {:.1} s", begun.elapsed().as_secs_f32())
    }
    lit
}
/// Pixels that are inside something else take the light of those beside them
/// that are not, and so do the ones round a surface.
fn bleed(stage: &Stage, lit: &mut [Gathered], buried: &[f32]) {
    let n = stage.atlas as i32;
    for s in stage.sheets.iter().filter(|s| s.rect[2] > 0) {
        let [x, y, w, h] = s.rect.map(|k| k as i32);
        let (x0, y0) = ((x - 2).max(0), (y - 2).max(0));
        let (x1, y1) = ((x + w + 2).min(n), (y + h + 2).min(n));
        let wide = (x1 - x0) as usize;
        let index = |i: i32, j: i32| (j * n + i) as usize;
        let mut good: Vec<bool> = (y0..y1)
            .flat_map(|j| (x0..x1).map(move |i| (i, j)))
            .map(|(i, j)| i >= x && j >= y && i < x + w && j < y + h && buried[index(i, j)] < 0.25)
            .collect();
        if !good.contains(&true) {
            for (k, g) in good.iter_mut().enumerate() {
                let (i, j) = (x0 + (k % wide) as i32, y0 + (k / wide) as i32);
                *g = i >= x && j >= y && i < x + w && j < y + h
            }
        }
        while good.contains(&false) {
            let was = good.clone();
            for j in y0..y1 {
                for i in x0..x1 {
                    let k = (j - y0) as usize * wide + (i - x0) as usize;
                    if was[k] {
                        continue;
                    }
                    let mut sum = Gathered::default();
                    let mut count = 0.;
                    for (di, dj) in [
                        (-1, 0),
                        (1, 0),
                        (0, -1),
                        (0, 1),
                        (-1, -1),
                        (1, 1),
                        (-1, 1),
                        (1, -1),
                    ] {
                        let (a, b) = (i + di, j + dj);
                        if a < x0 || b < y0 || a >= x1 || b >= y1 {
                            continue;
                        }
                        if was[(b - y0) as usize * wide + (a - x0) as usize] {
                            sum.join(&lit[index(a, b)], 1.);
                            count += 1.
                        }
                    }
                    if count > 0. {
                        let mut mean = Gathered::default();
                        mean.join(&sum, 1. / count);
                        lit[index(i, j)] = mean;
                        good[k] = true
                    }
                }
            }
        }
    }
}

// ---- Pictures ----

fn ppm(path: &Path, size: [u32; 2], pixels: &[[u8; 3]]) -> Result<()> {
    let mut out = format!("P6\n{} {}\n255\n", size[0], size[1]).into_bytes();
    out.extend(pixels.as_flattened());
    Ok(std::fs::write(path, out)?)
}
/// How much brighter each kind is kept than it is: as eyes see it that are
/// used to the light at `p`, and of what is faint in all, enough that the
/// pictures' few steps do not show. `amounts` in room.glsl goes with it.
fn raised(world: World, p: V3) -> [f32; GROUPS] {
    let (out, inside) = match world {
        World::Cinema => return [1.; GROUPS],
        World::Penthouse => ([0.95, 1.33, 3.2, 0.65], [13., 5., 4.7, 1.8]),
        World::Lake => ([1.3, 3.5, 25., 1.5], [19., 17., 60., 2.7]),
        _ => [world.file().expect("it is a file").light.kept; 2].into(),
    };
    let within = indoors(world, p);
    std::array::from_fn(|g| match g {
        FILM.. => 1.,
        _ => out[g] + (inside[g] - out[g]) * within,
    })
}
/// Noise from 0 to 1, with blots about a meter wide.
fn noise(p: V3) -> f32 {
    let low = p.map(f32::floor);
    let k: V3 = std::array::from_fn(|i| {
        let t = p[i] - low[i];
        t * t * (3. - 2. * t)
    });
    (0..8)
        .map(|corner| {
            let bit = |i: usize| (corner >> i & 1) as f32;
            let [x, y, z] = std::array::from_fn(|i| (low[i] + bit(i)) as i64 as u64);
            let seed = (x.wrapping_mul(73_856_093))
                ^ (y.wrapping_mul(19_349_663))
                ^ (z.wrapping_mul(83_492_791));
            let much: f32 = (0..3).map(|i| 1. - (k[i] - bit(i)).abs()).product();
            much * Dice::new(seed).roll()
        })
        .sum()
}
/// What years of water leave of the light at a place: dirt where one walks, runs
/// down the walls, and rings on the ceiling. It is part of the light's picture, so
/// it costs nothing to draw, and never comes twice as a tile does.
fn worn(p: V3, n: V3, much: f32) -> V3 {
    if much == 0. {
        return [1.; 3];
    }
    let blots = |p: V3, k: f32| {
        let at = |k: f32| noise(scaled(p, k));
        0.5 * at(k) + 0.3 * at(2.1 * k) + 0.2 * at(4.3 * k)
    };
    let over = |x: f32, from: f32, to: f32| {
        let t = ((x - from) / (to - from)).clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let (dirt, rust) = if n[1] > 0.6 {
        // Trodden in, and dried up round what was a puddle.
        let puddle = blots(add(p, [40., 0., 7.]), 0.55);
        let rim = (-((puddle - 0.60) / 0.018).powi(2)).exp();
        let dirt = 0.42 * over(blots(p, 0.8), 0.35, 0.8) + 0.16 * over(puddle, 0.58, 0.64);
        (dirt + 0.10 * rim, 0.10 * over(blots(p, 0.31), 0.62, 0.8))
    } else if n[1] < -0.6 {
        let damp = blots(add(p, [3., 0., 90.]), 0.42);
        let rim = (-((damp - 0.66) / 0.014).powi(2)).exp();
        (
            0.12 * over(blots(p, 0.5), 0.4, 0.8),
            0.22 * rim + 0.10 * over(damp, 0.66, 0.70),
        )
    } else {
        // Along the wall it changes fast, and slowly down it.
        let runs = noise([p[0] * 5.5, p[1] * 0.35, p[2] * 5.5])
            * noise([p[0] * 1.3, p[1] * 0.6 + 9., p[2] * 1.3]);
        let low = (-(p[1] - 0.375).max(0.) / 0.22).exp();
        let dirt =
            0.30 * over(blots(p, 0.6), 0.45, 0.85) + 0.42 * over(runs, 0.36, 0.72) + 0.34 * low;
        (dirt, 0.22 * over(runs, 0.52, 0.80))
    };
    let (dirt, rust) = (dirt * much, rust * much);
    [1., 0.985, 0.95]
        .map(|c| 1. - dirt * (2. - c) * 0.9)
        .into_iter()
        .zip([0.35, 0.75, 1.3])
        .map(|(c, r)| (c * (1. - rust * r)).max(0.1))
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}
/// How light is kept: finer where it is dark.
fn kept_light(c: V3) -> [u8; 3] {
    c.map(|c| ((c / MOST).clamp(0., 1.).sqrt() * 255.).round() as u8)
}
/// Where light mostly comes from. In the dark that is noise, which nobody sees
/// but which takes up much of a compressed picture, so it fades out.
fn kept_way(light: V3, way: V3) -> [u8; 3] {
    let way = scaled(way, 1. / (luma(light) + 1e-3));
    way.map(|x| ((x.clamp(-1., 1.) * 0.5 + 0.5) * 255.).round() as u8)
}
/// Half the size of a picture of light.
fn halved(lit: &[Gathered], n: u32) -> Vec<Gathered> {
    let n = n as usize;
    (0..n * n / 4)
        .map(|k| {
            let (i, j) = (k % (n / 2) * 2, k / (n / 2) * 2);
            let mut mean = Gathered::default();
            for (a, b) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                mean.join(&lit[(j + b) * n + i + a], 0.25)
            }
            mean
        })
        .collect()
}
/// Where each part of a room is seen from in its picture all round.
fn hearts(world: World) -> Vec<V3> {
    if world == World::Cinema {
        return vec![[0., 0.7, 0.8]];
    }
    if let Some(file) = world.file() {
        return file.light.hearts.clone();
    }
    let mut all: Vec<V3> = (light::walls(world).iter())
        .map(|&[a, b]| [(a[0] + b[0]) / 2., 0.6, (a[2] + b[2]) / 2.])
        .collect();
    match world {
        World::Lake => all = vec![[0., 0.9, 35.4], [0., 0.8, 39.6]],
        _ => all[0] = [0., 0.5, -0.4],
    }
    all
}

/// In rooms/. A world that is a file has that file's name there.
pub(super) fn folder(world: World) -> &'static str {
    match world {
        World::Cinema => "cinema",
        World::Penthouse => "penthouse",
        // The rest of the lake is lit as it is drawn.
        World::Lake => "cabin",
        World::WavePool => "wave-pool",
    }
}

/// Draws what `scripts/rooms.sh` packs into rooms/. VERON_BAKE_ROOM is a
/// folder's name, or nothing for all of them, and VERON_BAKE_DETAIL how much
/// of the full number of rays to cast, for a quick look.
#[test]
#[ignore = "lights the rooms, which takes minutes"]
fn bake() -> Result<()> {
    let Some(out) = std::env::var_os("VERON_BAKE_OUT") else {
        return Ok(());
    };
    let only = std::env::var("VERON_BAKE_ROOM").unwrap_or_default();
    let detail: f32 = std::env::var("VERON_BAKE_DETAIL").map_or(Ok(1.), |d| d.parse())?;
    for world in World::ALL {
        if !only.is_empty() && only != folder(world) {
            continue;
        }
        let out = Path::new(&out).join(folder(world));
        std::fs::create_dir_all(&out)?;
        let stage = Stage::new(world, ATLAS);
        std::fs::write(out.join("mesh.bin"), encode(world, &stage.sheets, ATLAS))?;
        if detail == 0. {
            continue;
        }
        let mut lit = light(&stage, detail);
        // The room all round, as its shiny things show it: one part of it above
        // the other.
        let hearts = hearts(world);
        let spots: Vec<u32> = (0..AROUND * AROUND / 2 * hearts.len() as u32).collect();
        let round = spread(&spots, |k, _| {
            let mut dice = Dice::new(k as u64);
            let mut sum = [[0.; 3]; GROUPS];
            const LOOKS: usize = 32;
            let row = k as u32 / AROUND;
            let from = hearts[(row / (AROUND / 2)) as usize];
            for _ in 0..LOOKS {
                let x = ((k as u32 % AROUND) as f32 + dice.roll()) / AROUND as f32;
                let y = ((row % (AROUND / 2)) as f32 + dice.roll()) / (AROUND / 2) as f32;
                let (turn, down) = ((x - 0.5) * 2. * PI, y * PI);
                let way = [
                    turn.sin() * down.sin(),
                    down.cos(),
                    -turn.cos() * down.sin(),
                ];
                if let Some((light, _)) = stage.seen(from, way, &lit, true) {
                    for (sum, light) in sum.iter_mut().zip(light) {
                        *sum = add(*sum, scaled(light, 1. / LOOKS as f32))
                    }
                }
            }
            let raised = raised(world, from);
            std::array::from_fn::<_, GROUPS, _>(|g| scaled(sum[g], raised[g]))
        });
        for g in 0..FILM {
            if round.iter().all(|r| luma(r[g]) == 0.) {
                continue;
            }
            let pixels: Vec<_> = round.iter().map(|r| kept_light(r[g])).collect();
            let size = [AROUND, AROUND / 2 * hearts.len() as u32];
            ppm(&out.join(format!("around-{g}.ppm")), size, &pixels)?
        }
        for spot in stage.spots() {
            let sheet = &stage.sheets[spot.sheet as usize];
            let (p, n) = sheet.spot(spot.at[0], spot.at[1]);
            let stained = worn(p, n, sheet.finish.wear);
            let raised = raised(world, p).map(|k| scaled(stained, k));
            let on = &mut lit[spot.pixel as usize];
            for g in 0..GROUPS {
                on.light[g] = times(on.light[g], raised[g]);
                on.way[g] = scaled(on.way[g], luma(raised[g]))
            }
        }
        // What is round each surface was kept from it before that.
        bleed(&stage, &mut lit, &vec![0.; (ATLAS * ATLAS) as usize]);
        let small = halved(&lit, ATLAS);
        for g in 0..GROUPS {
            if lit.iter().all(|l| luma(l.light[g]) == 0.) {
                continue;
            }
            let pixels: Vec<_> = lit.iter().map(|l| kept_light(l.light[g])).collect();
            ppm(&out.join(format!("light-{g}.ppm")), [ATLAS; 2], &pixels)?;
            if g >= FILM {
                // The screen is where it is: room.frag can tell.
                continue;
            }
            let pixels: Vec<_> = small
                .iter()
                .map(|l| kept_way(l.light[g], l.way[g]))
                .collect();
            ppm(&out.join(format!("way-{g}.ppm")), [ATLAS / 2; 2], &pixels)?
        }
    }
    Ok(())
}

/// Moving a chair or dyeing it otherwise asks for `scripts/rooms.sh`: the
/// pictures in rooms/ are of the rooms as they were built then.
#[test]
fn the_rooms_are_lit_as_they_are_built() {
    for world in World::ALL {
        let path = format!(
            "{}/rooms/{}/mesh.gz",
            env!("CARGO_MANIFEST_DIR"),
            folder(world)
        );
        let kept = zune_inflate::DeflateDecoder::new(&std::fs::read(path).unwrap())
            .decode_gzip()
            .unwrap();
        let mut now = sheets(world, &world.baked());
        pack_all(&mut now, ATLAS);
        assert!(
            encode(world, &now, ATLAS) == kept,
            "{world:?} has changed since scripts/rooms.sh lit it"
        );
    }
}
