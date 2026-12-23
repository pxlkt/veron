//! A world stands in the layout's world frame, as the environment does:
//! snap turns and Face me carry it round and lean it. Its static geometry is
//! built once on the compositor, shared by both eyes and by screenshot
//! cameras.
use crate::avatar::figure::{Arms, Rest};
use crate::vulkan::{Geometry, Gpu, Vertex};
use anyhow::Result;
use std::{
    ops::Range,
    sync::{Arc, LazyLock},
};
#[cfg(test)]
mod bake;
mod cabin;
mod cinema;
#[cfg(test)]
mod export;
mod file;
#[cfg(test)]
mod finish;
mod lake;
#[cfg(test)]
mod lake_tests;
#[cfg(test)]
mod light;
mod penthouse;
#[cfg(test)]
mod penthouse_tests;
#[cfg(test)]
mod props;
pub mod splash;
pub mod walk;
pub mod waves;
use crate::geom::{Matrix, Pose};
pub use file::{Item, PRINTS};
use walk::{Area, Floor, Ground, Tread};
pub use waves::tide;

/// A flat picture in model coordinates. Radians, in the order used by
/// Pose::aimed, followed by a roll about the picture normal.
#[derive(Clone, Copy, PartialEq, Debug, serde::Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(deny_unknown_fields)]
pub struct Screen {
    pub center: Point,
    pub half: [f32; 2],
    pub angles: Point,
}
impl Screen {
    pub fn pose(self) -> Matrix {
        let [yaw, pitch, roll] = self.angles;
        let pose = Pose(Pose::aimed(self.center, yaw, pitch));
        let normal = pose.axis(2);
        pose.about(self.center, normal, roll)
    }
    /// Its two ends from above.
    fn across(self) -> [[f32; 2]; 2] {
        [-1., 1.].map(|side| {
            let [x, _, z] = Pose(self.pose()).apply([side * self.half[0], 0., 0.]);
            [x, z]
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum World {
    Cinema,
    Penthouse,
    Lake,
    /// From here on each is a file, see world/file.rs.
    WavePool,
}
impl World {
    pub const ALL: [Self; 4] = [Self::Cinema, Self::Penthouse, Self::Lake, Self::WavePool];
    pub fn name(self) -> &'static str {
        match self {
            Self::Cinema => "The Marquee",
            Self::Penthouse => "Penthouse",
            Self::Lake => "Stillwater",
            Self::WavePool => &self.own().name,
        }
    }
    pub fn plan(self) -> &'static Plan {
        static CINEMA: LazyLock<Plan> = LazyLock::new(cinema::plan);
        static PENTHOUSE: LazyLock<Plan> = LazyLock::new(penthouse::plan);
        static LAKE: LazyLock<Plan> = LazyLock::new(lake::plan);
        static WAVE_POOL: LazyLock<Plan> = LazyLock::new(|| World::WavePool.own().plan());
        match self {
            Self::Cinema => &CINEMA,
            Self::Penthouse => &PENTHOUSE,
            Self::Lake => &LAKE,
            Self::WavePool => &WAVE_POOL,
        }
    }
    /// Whether the time of day can be seen from it.
    pub fn has_daylight(self) -> bool {
        self != Self::Cinema && self.file().is_none_or(|f| f.sky)
    }
    /// The viewer in this seat, level and facing the way it does, in model
    /// coordinates.
    pub fn seat_frame(self, seat: usize) -> Matrix {
        let seat = &self.plan().seats[seat];
        Pose::aimed(seat.eye, seat.yaw, 0.)
    }
    pub fn thumbnail(self) -> &'static [u8] {
        match self {
            Self::Cinema => include_bytes!("../../thumbnails/Marquee.png"),
            Self::Penthouse => include_bytes!("../../thumbnails/Penthouse.png"),
            Self::Lake => include_bytes!("../../thumbnails/Stillwater.png"),
            Self::WavePool => include_bytes!("../../thumbnails/WavePool.png"),
        }
    }
    /// Everything that is built in it. Only Stillwater's own is as it is drawn:
    /// the rooms are read from the files that this was made into.
    #[cfg(test)]
    fn mesh(self) -> Builder {
        let mut mesh = Builder::default();
        match self {
            Self::Penthouse => penthouse::build(&mut mesh, self.plan()),
            Self::Cinema => cinema::build(&mut mesh, self.plan()),
            Self::Lake => lake::build(&mut mesh, self.plan()),
            Self::WavePool => self.own().build(&mut mesh, self.plan()),
        }
        mesh
    }
    /// All there is, the cabin after what is round it.
    #[cfg(test)]
    fn meshes(self) -> Vec<Builder> {
        let mut all = vec![self.mesh()];
        if self == Self::Lake {
            all.push(self.baked())
        }
        all
    }
    /// What of it is lit beforehand: all of a room, and the cabin at Stillwater.
    #[cfg(test)]
    fn baked(self) -> Builder {
        if self != Self::Lake {
            return self.mesh();
        }
        let mut mesh = Builder::default();
        cabin::build(&mut mesh);
        mesh
    }
}
impl World {
    fn own(self) -> &'static file::File {
        self.file().expect("a world that is a file")
    }
}
/// What is near the lake.
pub fn lakeside(gpu: &Arc<Gpu>) -> Result<Geometry> {
    let mut mesh = Builder::default();
    lake::build(&mut mesh, World::Lake.plan());
    // The flames come last: they are drawn over all else.
    let fire = |t: &[u32; 3]| mesh.vertices[t[0] as usize][6] == Fire as u8 as f32;
    let (clear, solid): (Vec<_>, Vec<_>) =
        (mesh.indices.as_chunks::<3>().0.iter().copied()).partition(fire);
    let indices = [solid.as_flattened(), clear.as_flattened()].concat();
    let geometry = Geometry::new(gpu, &mesh.vertices, &indices)?;
    Ok(geometry.clear(clear.as_flattened().len() as u32))
}
/// A world from above. Everything is in meters in the world's own frame.
#[cfg_attr(test, derive(serde::Serialize))]
pub struct Plan {
    /// The perimeter, as a closed line of x and z.
    pub outline: Vec<[f32; 2]>,
    /// The walls inside it, from one end to the other.
    pub inside: Vec<[[f32; 2]; 2]>,
    /// Each place in it that a film is watched from.
    pub parts: Vec<Part>,
    pub seats: Vec<Seat>,
    /// The seat the world is built round, which is taken at first.
    pub home: usize,
    pub ground: Ground,
}
impl Plan {
    /// The part someone at `at` is in, who was in `was`. That one goes a little
    /// farther than it is, so that nobody is in two by turns at the door.
    pub fn part(&self, at: Point, was: usize) -> usize {
        const PAST: f32 = 0.35;
        let within = |part: &Part, by: f32| {
            let [a, b] = part.area;
            (at[0] - a[0]).min(b[0] - at[0]) > -by && (at[2] - a[1]).min(b[1] - at[2]) > -by
        };
        if within(&self.parts[was], PAST) {
            return was;
        }
        (self.parts.iter())
            .position(|p| within(p, 0.))
            .unwrap_or(was)
    }
    /// Where a place is drawn.
    pub fn drawn(&self, at: [f32; 2]) -> [f32; 2] {
        for chart in self.parts.iter().filter_map(|p| p.chart.as_ref()) {
            let axis = |i: usize| chart.outline.iter().map(move |p| p[i]);
            let holds =
                |i: usize| axis(i).any(|v| v <= at[i] + 1e-3) && axis(i).any(|v| v >= at[i] - 1e-3);
            if holds(0) && holds(1) {
                let from = chart.outline[0];
                return [0, 1].map(|i| chart.at[i] + (at[i] - from[i]) * chart.times);
            }
        }
        at
    }
    /// Whether one of the walls inside stands between two places.
    pub fn between(&self, a: [f32; 2], b: [f32; 2]) -> bool {
        // Which side of the line from `p` to `q` a place is on.
        let side = |p: [f32; 2], q: [f32; 2], r: [f32; 2]| {
            (q[0] - p[0]) * (r[1] - p[1]) > (q[1] - p[1]) * (r[0] - p[0])
        };
        (self.inside.iter())
            .any(|&[c, d]| side(a, b, c) != side(a, b, d) && side(c, d, a) != side(c, d, b))
    }
}
/// A room, or a place in one, with a screen of its own.
#[cfg_attr(test, derive(serde::Serialize))]
pub struct Part {
    /// What it is called on the plan, and where that is written. A world that
    /// is all one part has no name for it.
    pub label: Option<(&'static str, [f32; 2])>,
    pub screen: Screen,
    /// Other screens that show the film as long as this one does.
    pub copies: Vec<Screen>,
    /// What stands under the screen.
    pub stage: Vec<[f32; 2]>,
    /// The ends of the screen. One that is far away is drawn nearer, so that
    /// the seats stay large enough to press.
    pub across: [[f32; 2]; 2],
    pub area: Area,
    /// How it is on the plan if it is far from the others.
    pub chart: Option<Chart>,
}
/// A place that is drawn beside the others and larger, rather than as it is.
#[cfg_attr(test, derive(serde::Serialize))]
pub struct Chart {
    /// Its walls, where they are, as a closed line.
    pub outline: Vec<[f32; 2]>,
    /// Where its first corner is drawn, and how many times as large it is.
    pub at: [f32; 2],
    pub times: f32,
}
#[cfg(test)]
impl Part {
    pub fn bed(&self) -> bool {
        self.label.is_some_and(|(name, _)| name == "Bed")
    }
}
/// All there is of a world that has one part.
const ALL: Area = [[-1e4; 2], [1e4; 2]];
#[cfg_attr(test, derive(serde::Serialize))]
pub struct Seat {
    /// Which of the plan's parts it is in.
    pub part: usize,
    /// Seats of a part with no name are told apart by their rows.
    pub row: char,
    /// What it is called along with its row, by tests and who writes them.
    #[cfg_attr(not(test), allow(dead_code))]
    pub number: u8,
    /// Where the eyes of someone in it are.
    pub eye: Point,
    /// Which way they face, as Pose::aimed turns: the screen, or nearly.
    pub yaw: f32,
    /// What holds the rest of them.
    pub rest: Rest,
    /// The chair from above, in x and z.
    pub shape: Vec<[f32; 2]>,
}
/// The corners of something round `[x, z]`, so far to either side and turned to
/// face as someone in it does.
fn turned([x, z]: [f32; 2], [w, d]: [f32; 2], yaw: f32) -> Vec<[f32; 2]> {
    let (s, c) = yaw.sin_cos();
    [[-w, -d], [w, -d], [w, d], [-w, d]]
        .map(|[a, b]| [x + a * c - b * s, z + a * s + b * c])
        .to_vec()
}
/// What is in the way where something of this shape stands, in strips.
fn strips(shape: &[[f32; 2]]) -> Vec<Area> {
    const MANY: usize = 6;
    let ends = |pick: fn(f32, f32) -> f32| shape.iter().map(|p| p[0]).reduce(pick);
    let (Some(low), Some(high)) = (ends(f32::min), ends(f32::max)) else {
        return vec![];
    };
    let at = |i: usize| low + (high - low) * i as f32 / MANY as f32;
    let strip = |i: usize| {
        let middle = (at(i) + at(i + 1)) / 2.;
        // Where its edges pass over the middle of this strip.
        let next = shape.iter().cycle().skip(1);
        let over = shape.iter().zip(next).filter_map(|(a, b)| {
            let t = (middle - a[0]) / (b[0] - a[0]);
            (0.0..1.).contains(&t).then(|| a[1] + (b[1] - a[1]) * t)
        });
        let (from, to) = over.fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), z| {
            (a.min(z), b.max(z))
        });
        [[at(i), from], [at(i + 1), to]]
    };
    (0..MANY).map(strip).collect()
}
/// A round seat from above.
fn round([x, z]: [f32; 2], r: f32) -> Vec<[f32; 2]> {
    let at = |i: usize| {
        let (s, c) = (i as f32 * std::f32::consts::FRAC_PI_4 / 2.).sin_cos();
        [x + r * s, z + r * c]
    };
    (0..16).map(at).collect()
}
/// Facing `to` from `from`, as Pose::aimed turns. Rounded to a millionth, as
/// the last digit is another one when the compiler has worked it out, and a
/// baked room is compared with what is built.
fn toward(from: [f32; 2], to: [f32; 2]) -> f32 {
    const FINE: f32 = (1 << 20) as f32;
    ((to[0] - from[0]).atan2(from[1] - to[1]) * FINE).round() / FINE
}
/// Someone upright on a stool, with nothing behind them. Their feet rest this
/// far below their eyes.
fn perched(feet: f32) -> Rest {
    Rest {
        cushion: PERCHED,
        back: 0.2,
        lean: 0.,
        front: 0.14,
        feet,
        lying: false,
        arms: None,
    }
}
/// How far above such a seat the eyes are.
const PERCHED: f32 = 0.76;
impl Seat {
    /// The middle of the chair and its size, in x and z.
    pub fn middle(&self) -> ([f32; 2], [f32; 2]) {
        let end = |i: usize, pick: fn(f32, f32) -> f32| {
            let all = self.shape.iter().map(|p| p[i]);
            all.reduce(pick).unwrap_or_default()
        };
        let (low, high) = (
            [0, 1].map(|i| end(i, f32::min)),
            [0, 1].map(|i| end(i, f32::max)),
        );
        (
            [0, 1].map(|i| (low[i] + high[i]) / 2.),
            [0, 1].map(|i| high[i] - low[i]),
        )
    }
    /// How far a place in x and z is from the chair's edges.
    pub fn away(&self, from: [f32; 2]) -> f32 {
        let (middle, size) = self.middle();
        let out = [0, 1].map(|i| ((from[i] - middle[i]).abs() - size[i] / 2.).max(0.));
        out[0].hypot(out[1])
    }
}
/// Surfaces, which lake.glsl and world/finish.rs know. The second attribute is
/// the light that reaches a vertex, for shadows at seams and under cushions,
/// or what a tower differs by.
#[derive(Clone, Copy)]
#[repr(u8)]
#[cfg_attr(not(test), expect(dead_code, reason = "only bake.rs builds the rooms"))]
enum Material {
    Velvet,
    Leather,
    Carpet,
    Panel,
    Brass,
    Lamp,
    Curtain,
    Plaster,
    Black,
    Cove,
    Piping,
    Quilt,
    Lens,
    Fluting,
    SkyDome,
    Tower,
    Beacon,
    Teak,
    Metal,
    Stone,
    Linen,
    Jade,
    Leaf,
    Led,
    Oak,
    Slats,
    Bezel,
    Streets,
    Chalk,
    Clay,
    Wool,
    Bronze,
    Print,
    Mist,
    Pad,
    Throw,
    Cuff,
    Pillow,
    Water,
    /// What burns, and glows.
    Flame,
    Soil,
    /// Wood along z, wood in boards laid across that, and wood bent round the
    /// deck of Stillwater.
    Beam,
    Plank,
    Bent,
    /// The air that flames are seen in: fire.frag.
    Fire,
}
use Material::*;
pub type Point = [f32; 3];
#[derive(Default)]
struct Builder {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    /// What all is of now, if a world has materials of its own: file.rs.
    own: Option<u16>,
    /// Where each seat's chair is among the indices.
    chairs: Vec<Range<u32>>,
    #[cfg(test)]
    patches: Vec<bake::Patch>,
    /// Which side of a box is next, by its axis and its sign there.
    #[cfg(test)]
    side: Option<(usize, f32)>,
}
impl Builder {
    fn grid(
        &mut self,
        material: Material,
        [cols, rows]: [usize; 2],
        point: impl Fn(usize, usize) -> (Point, Point, f32),
    ) {
        let base = self.vertices.len() as u32;
        let material = self.own.unwrap_or(material as u16);
        #[cfg(test)]
        self.patches.push(bake::Patch {
            material,
            cols,
            rows,
            base_vertex: base,
            side: self.side.take(),
        });
        let stride = cols as u32 + 1;
        for j in 0..=rows {
            for i in 0..=cols {
                let ([x, y, z], [a, b, c], ao) = point(i, j);
                self.vertices.push([x, y, z, a, b, c, material as f32, ao]);
                if i < cols && j < rows {
                    let k = base + j as u32 * stride + i as u32;
                    self.indices
                        .extend([k, k + 1, k + stride, k + stride, k + 1, k + stride + 1]);
                }
            }
        }
    }
    /// A curved surface through points and the light that reaches them. It
    /// faces the way its columns are from its rows, clockwise, and has an edge
    /// where two rows are the same. `closed` is for one whose last column is
    /// its first.
    fn surface(
        &mut self,
        m: Material,
        [cols, rows]: [usize; 2],
        closed: bool,
        point: impl Fn(usize, usize) -> (Point, f32),
    ) {
        let step = |[a, b]: [(usize, usize); 2]| -> Point {
            let [a, b] = [a, b].map(|(i, j)| point(i, j).0);
            std::array::from_fn(|k| b[k] - a[k])
        };
        self.grid(m, [cols, rows], |i, j| {
            let beside = if closed && i % cols == 0 {
                [(cols - 1, j), (1, j)]
            } else {
                [(i.saturating_sub(1), j), ((i + 1).min(cols), j)]
            };
            let along = [(i, j.saturating_sub(1)), (i, (j + 1).min(rows))];
            let n = crate::geom::cross(step(along), step(beside));
            let long = crate::geom::dot(n, n).sqrt();
            let n = if long > 1e-9 {
                n.map(|x| x / long)
            } else {
                [0., 1., 0.]
            };
            let (p, ao) = point(i, j);
            (p, n, ao)
        })
    }
    /// A round thing: the radius and height of each of its edges, up its
    /// outside and then in over its top. Its seam is away from -z.
    fn turned(&mut self, m: Material, [x, y, z]: Point, edges: &[[f32; 2]], cols: usize) {
        self.surface(m, [cols, edges.len() - 1], true, |i, j| {
            let (s, c) = ((i % cols) as f32 * std::f32::consts::TAU / cols as f32).sin_cos();
            let [r, h] = edges[j];
            ([x - r * s, y + h, z + r * c], 1.)
        })
    }
    /// A flat round top.
    fn disc(&mut self, m: Material, [x, y, z]: Point, r: f32, cols: usize) {
        self.grid(m, [cols, 1], |i, j| {
            let (s, c) = (i as f32 * std::f32::consts::TAU / cols as f32).sin_cos();
            let r = if j == 0 { r } else { 0. };
            ([x + r * s, y, z - r * c], [0., 1., 0.], 1.)
        })
    }
    /// A pipe through places that all lie square to `side`, and how thick it is
    /// at each.
    fn tube(&mut self, m: Material, side: Point, path: &[(Point, f32)], cols: usize) {
        self.surface(m, [cols, path.len() - 1], true, |i, j| {
            let (s, c) = ((i % cols) as f32 * std::f32::consts::TAU / cols as f32).sin_cos();
            let (from, to) = (
                path[j.saturating_sub(1)].0,
                path[(j + 1).min(path.len() - 1)].0,
            );
            let way: Point = std::array::from_fn(|k| to[k] - from[k]);
            let long = crate::geom::dot(way, way).sqrt().max(1e-9);
            let other = crate::geom::cross(way.map(|x| x / long), side);
            let (p, r) = path[j];
            let at = std::array::from_fn(|k| p[k] + r * (c * side[k] - s * other[k]));
            (at, 1.)
        })
    }
    /// A pipe through any places. It is turned as little as they ask for.
    fn pipe(&mut self, m: Material, path: &[Point], r: f32, cols: usize) {
        let unit = |a: Point| {
            let long = crate::geom::dot(a, a).sqrt().max(1e-9);
            a.map(|v| v / long)
        };
        let last = path.len() - 1;
        let mut side = [0.; 3];
        let rings: Vec<[Point; 2]> = (0..=last)
            .map(|j| {
                let (a, b) = (path[j.saturating_sub(1)], path[(j + 1).min(last)]);
                let way = unit(std::array::from_fn(|i| b[i] - a[i]));
                if j == 0 {
                    side = if way[1].abs() < 0.9 {
                        [0., 1., 0.]
                    } else {
                        [1., 0., 0.]
                    }
                }
                let along = crate::geom::dot(side, way);
                side = unit(std::array::from_fn(|i| side[i] - way[i] * along));
                [side, crate::geom::cross(way, side)]
            })
            .collect();
        self.grid(m, [cols, last], |i, j| {
            let (s, c) = ((i % cols) as f32 * std::f32::consts::TAU / cols as f32).sin_cos();
            let [a, b] = rings[j];
            let out: Point = std::array::from_fn(|k| c * a[k] + s * b[k]);
            (std::array::from_fn(|k| path[j][k] + r * out[k]), out, 1.)
        })
    }
    /// The flat end of a collar round a pipe, facing `way`.
    fn rim(&mut self, m: Material, at: Point, way: Point, [from, to]: [f32; 2], cols: usize) {
        let up = if way[1].abs() < 0.9 {
            [0., 1., 0.]
        } else {
            [1., 0., 0.]
        };
        let a = crate::geom::cross(up, way);
        let long = crate::geom::dot(a, a).sqrt();
        let a = a.map(|v| v / long);
        let b = crate::geom::cross(way, a);
        self.grid(m, [cols, 1], |i, j| {
            let (s, c) = ((i % cols) as f32 * std::f32::consts::TAU / cols as f32).sin_cos();
            let r = if j == 0 { from } else { to };
            (
                std::array::from_fn(|k| at[k] + r * (c * a[k] + s * b[k])),
                way,
                1.,
            )
        })
    }
    /// One pillow, its middle and its size, how far it swells to either side of
    /// its seam, and how far it is turned up from lying flat, then round.
    fn pillow(
        &mut self,
        m: Material,
        [x, y, z]: Point,
        [w, d]: [f32; 2],
        swell: [f32; 2],
        [up, round]: [f32; 2],
    ) {
        let (s, c) = up.sin_cos();
        let (sr, cr) = round.sin_cos();
        for (side, swell) in [1., -1.].into_iter().zip(swell) {
            self.surface(m, [16, 12], false, |i, j| {
                // Finer toward the seam, where it curves most.
                let near = |k: usize, n: f32| ((k as f32 / n - 0.5) * std::f32::consts::PI).sin();
                let (u, v) = (near(i, 16.), side * near(j, 12.));
                // Its corners stick out from sides that are drawn in.
                let a = w / 2. * u * (1. - 0.055 * (1. - v * v));
                let e = d / 2. * v * (1. - 0.075 * (1. - u * u));
                let full = ((1. - u.powi(4)) * (1. - v.powi(4))).max(0.).sqrt();
                let crease = 0.004 * (9. * u + 4. * v + 40. * x).sin() * (7. * v - 3. * u).cos();
                let h = side * full * (swell + crease);
                let back = e * c - h * s;
                let at = [
                    x + a * cr + back * sr,
                    y + h * c + e * s,
                    z + back * cr - a * sr,
                ];
                (at, 1.)
            })
        }
    }
    fn block(&mut self, m: Material, center: Point, size: Point) {
        self.rounded(m, center, size, 0., 0.);
    }
    /// A padded box, optionally raked back. Project a subdivided box onto
    /// the rounded edges of its core, keeping smooth normals at the seams.
    fn rounded(&mut self, m: Material, center: Point, size: Point, r: f32, rake: f32) {
        self.rounded_mesh::<1>(m, center, size, r, rake);
    }
    fn rounded_mesh<const ARC: usize>(
        &mut self,
        m: Material,
        center: Point,
        size: Point,
        r: f32,
        rake: f32,
    ) {
        let half = size.map(|v| v * 0.5);
        let core = half.map(|h| h - r);
        let steps = if r > 0. { 2 * ARC + 1 } else { 1 };
        for axis in 0..3 {
            for sign in [-1., 1.] {
                #[cfg(test)]
                {
                    self.side = Some((axis, sign))
                }
                self.grid(m, [steps; 2], |i, j| {
                    let mut p = [0.; 3];
                    p[axis] = sign * half[axis];
                    for (a, k) in [((axis + 1) % 3, i), ((axis + 2) % 3, j)] {
                        // Each face supplies half of the quarter-circle.
                        // Mirror the samples so adjoining faces share endpoints.
                        let edge = k.min(steps - k);
                        let offset = if edge == 0 {
                            half[a]
                        } else {
                            core[a]
                                + r * ((ARC - edge) as f32 / ARC as f32
                                    * std::f32::consts::FRAC_PI_4)
                                    .tan()
                        };
                        p[a] = if k <= steps / 2 { -offset } else { offset };
                    }
                    let mut n = [0.; 3];
                    n[axis] = sign;
                    if r > 0. {
                        n = std::array::from_fn(|a| p[a] - p[a].clamp(-core[a], core[a]));
                        let len = crate::geom::dot(n, n).sqrt();
                        n = n.map(|v| v / len);
                        p = std::array::from_fn(|a| p[a].clamp(-core[a], core[a]) + r * n[a]);
                    }
                    let ao = if r > 0. {
                        0.77 + 0.23 * p[1] / half[1]
                    } else {
                        1.
                    };
                    p[2] += p[1] * rake;
                    n[1] -= n[2] * rake;
                    (std::array::from_fn(|a| p[a] + center[a]), n, ao)
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        environment::{Clock, Film, Hall, Room},
        geom::{CENTER, Placement, Pose, ZOrder},
        scene::{
            Quad, View, draw,
            tests::{eye, png, world},
        },
        ui::{Desktop, shell::theater::Glow},
        vulkan::{Raster, Texture, Viewport},
    };
    /// The least and the most of `points` along x and z.
    fn bounds(points: impl Iterator<Item = [f32; 2]>) -> [[f32; 2]; 2] {
        points.fold([[f32::INFINITY; 2], [f32::NEG_INFINITY; 2]], |[a, b], p| {
            [
                [a[0].min(p[0]), a[1].min(p[1])],
                [b[0].max(p[0]), b[1].max(p[1])],
            ]
        })
    }
    #[test]
    fn a_plan_is_the_room_it_shows() {
        for world in World::ALL {
            let plan = world.plan();
            let mut chairs: Vec<Vec<Point>> = vec![];
            for mesh in world.meshes() {
                chairs.extend(mesh.chairs.iter().map(|chair| {
                    let chair = &mesh.indices[chair.start as usize..chair.end as usize];
                    let corner = |i: &u32| {
                        let v = mesh.vertices[*i as usize];
                        [v[0], v[1], v[2]]
                    };
                    chair.iter().map(corner).collect()
                }))
            }
            assert_eq!(chairs.len(), plan.seats.len());
            assert!(plan.home < plan.seats.len());
            let mut taken = std::collections::BTreeSet::new();
            for (seat, points) in plan.seats.iter().zip(&chairs) {
                let part = &plan.parts[seat.part];
                let walls = part.chart.as_ref().map(|c| &c.outline);
                let [low, high] = bounds(walls.unwrap_or(&plan.outline).iter().copied());
                // The chair stands where its seat is drawn, as large. Pillows
                // lie as they fell, a little over the edges of a place in bed.
                // The corners of a chair that stands askew are round.
                let slack = match seat.yaw % std::f32::consts::FRAC_PI_2 {
                    _ if part.bed() => 0.1,
                    askew if askew.abs() > 0.01 && seat.shape.len() == 4 => 0.08,
                    _ => 0.02,
                };
                let built = bounds(points.iter().map(|p| [p[0], p[2]]));
                // A sofa is one for all who sit on it.
                let shared = chairs.iter().zip(&plan.seats).filter(|(c, _)| *c == points);
                let all = bounds(shared.flat_map(|(_, s)| s.shape.iter().copied()));
                let drawn = bounds(seat.shape.iter().copied());
                for (a, b) in built.iter().flatten().zip(all.iter().flatten()) {
                    assert!((a - b).abs() < slack, "{built:?} {drawn:?}")
                }
                // Whoever sits in it has their eyes over it, in the room.
                let top = points.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
                let [x, y, z] = seat.eye;
                let top = if seat.rest.lean == 0. {
                    top + PERCHED
                } else {
                    top
                };
                assert!((y - top).abs() < 0.36, "{y} {top}");
                assert!(drawn[0][0] < x && x < drawn[1][0]);
                assert!(drawn[0][1] < z && z < drawn[1][1]);
                // The bench is on the porch, outside of the cabin's walls.
                for i in 0..if seat.row == 'C' && world == World::Lake {
                    0
                } else {
                    2
                } {
                    assert!(low[i] < drawn[0][i] && drawn[1][i] < high[i])
                }
                // They see all of the screen from the front of it.
                let screen = plan.parts[seat.part].screen;
                assert!(Pose(Pose(screen.pose()).inverse()).apply(seat.eye)[2] > 0.);
                // They are where it is watched from.
                for was in 0..plan.parts.len() {
                    assert_eq!(plan.part(seat.eye, was), seat.part)
                }
                assert!(taken.insert((seat.row, seat.number)))
            }
        }
    }
    // Optional local film still for exporting shots. The default is a
    // warm/cool split to exercise both sides of the light field.
    pub(super) fn frame() -> Result<Vec<u8>> {
        if let Some(path) = std::env::var_os("VERON_FILM") {
            let image = gdk_pixbuf::Pixbuf::from_file_at_scale(path, 1600, 900, false)?
                .add_alpha(false, 0, 0, 0)?;
            return Ok(image.read_pixel_bytes().as_ref().to_vec());
        }
        Ok((0..1600 * 900)
            .flat_map(|i| {
                if i % 1600 < 800 {
                    [255, 120, 20, 255]
                } else {
                    [25, 160, 255, 255]
                }
            })
            .collect())
    }
    #[test]
    #[ignore = "requires Vulkan"]
    fn theater_light_and_parallax() -> Result<()> {
        let gpu = Gpu::new()?;
        let original = frame()?;
        let mut deck_light = vec![];
        for (room, time, label) in [
            (World::Cinema, 0., "bright"),
            (World::Penthouse, 0., "day"),
            (World::Penthouse, 1., "sunset"),
            (World::Penthouse, 2., "night"),
        ] {
            let mut hall = Hall::new(&gpu, room)?;
            let size = [1600, 1000];
            let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
            let mut sky = Clock::default().sky(&Desktop::default(), false);
            sky.shade = 0.36;
            sky.room = Some(Room {
                world: room,
                part: 0,
                time,
                amount: 1.,
                frame: sky.frame,
                blink: 0.,
                drained: 0.,
                tide: 0.,
            });
            sky.glow = Some(Glow {
                amount: 0.55,
                ..Default::default()
            });

            let mut levels = vec![];
            for (name, divisor) in [
                (label, 1),
                (
                    if room == World::Cinema {
                        "dark"
                    } else if time == 0. {
                        "day-dark"
                    } else {
                        "night-dark"
                    },
                    18,
                ),
            ] {
                if divisor > 1 && room == World::Penthouse && time == 1. {
                    continue;
                }
                let mut screen = Texture::new(&gpu, [1600, 900])?;
                let mut pixels = original.clone();
                for p in pixels.as_chunks_mut::<4>().0 {
                    for c in &mut p[..3] {
                        *c /= divisor;
                    }
                }
                screen.upload(&pixels)?;
                let mut film = Film::new(&gpu)?;
                film.texture.wait()?;
                film.update(&screen)?;
                if std::env::var_os("VERON_FILM").is_none() {
                    let swatch = film.texture.pixels()?;
                    let row = &swatch[9 * 32 * 4..];
                    assert!(
                        row[0] > row[2] && row[31 * 4 + 2] > row[31 * 4],
                        "light keeps the film's left and right colours"
                    );
                }
                let picture = sky.room.unwrap().screen();
                let mut scene = world(
                    sky,
                    &film.image(),
                    vec![Quad {
                        image: screen.image().unwrap(),
                        place: Placement::flat(
                            Pose(sky.frame).then(picture.pose()),
                            picture.half.map(|v| 2. * v),
                        ),
                        alpha: 1.,
                        order: ZOrder::Room,
                    }],
                );
                scene.room = Some(hall.whole(&sky, &film, None, false)?);
                let mut left = None;
                for (angle, yaw, pitch, offset) in [
                    ("seat", 0., -0.045, -0.032),
                    ("reclined", 0., 0.32, -0.032),
                    ("right", 0., -0.045, 0.032),
                    ("aisle", 1.02, -0.28, -0.032),
                    ("back", std::f32::consts::PI, -0.045, -0.032),
                    ("side", 1.92, 0.06, -0.032),
                    ("ceiling", 0., 1.37, -0.032),
                    ("balcony", -0.26, -0.16, -0.032),
                    ("lounge", 1.18, -0.15, -0.032),
                    ("preview", 0.78, -0.17, -0.032),
                ] {
                    let mut at = CENTER;
                    let preview = angle == "preview";
                    if preview
                        && (name != "sunset" || std::env::var_os("VERON_SCENE_DIR").is_none())
                    {
                        continue;
                    }
                    if preview {
                        at[0] = -3.65;
                        at[1] += 0.39;
                        at[2] = 2.6;

                        scene.sky.glow = None;
                    }
                    if angle == "lounge" {
                        if room == World::Cinema {
                            continue;
                        }
                        at[0] = -4.85;
                        at[1] += 0.54;
                        at[2] = 1.85;
                    }
                    if angle == "balcony" {
                        at[0] = 2.02;
                        at[1] += 0.91;
                        at[2] = 3.45;
                    }
                    let view = View {
                        pose: Pose(eye(at, yaw, pitch)).translate_local(offset, 0., 0.),
                        fov: [-1.36, 1.36, 0.85, -0.85],
                    };
                    let picture = if preview { scene.quads.pop() } else { None };
                    draw(&mut viewport, &view, &scene, 0., &[], &[])?;
                    if let Some(quad) = picture {
                        scene.quads.push(quad);
                    }
                    scene.sky = sky;
                    let rgba = viewport.texture.pixels()?;
                    png(&format!("{name}-{angle}"), size, &rgba)?;
                    // Measure reflected light only. The bottom third of the
                    // seated deck view contains the chaise and floor.
                    if (room == World::Cinema && angle == "back")
                        || (room == World::Penthouse && angle == "seat")
                    {
                        let start = if room == World::Penthouse {
                            size[0] as usize * 4 * (size[1] * 2 / 3) as usize
                        } else {
                            0
                        };
                        levels.push(
                            rgba[start..]
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .map(|p| p[0] as u64 + p[1] as u64 + p[2] as u64)
                                .sum::<u64>(),
                        );
                    }
                    if angle == "seat" {
                        left = Some(rgba);
                    } else if angle == "right" {
                        assert!(left.as_ref() != Some(&rgba));
                    }
                }
                if divisor == 1 && std::env::var_os("VERON_SCENE_DIR").is_some() {
                    film.texture.wait()?;
                    let start = std::time::Instant::now();
                    for _ in 0..30 {
                        film.at = None;
                        film.update(&screen)?;
                        film.texture.wait()?;
                    }
                    eprintln!(
                        "Swatch including submit and fence: {:.3} ms",
                        start.elapsed().as_secs_f64() * 1000. / 30.
                    );
                    let mut big = Viewport::new(&Raster::new(&gpu, [2900, 3104])?)?;
                    for glow in [None, sky.glow] {
                        scene.sky.glow = glow;
                        let view = crate::scene::tests::view(eye(CENTER, 0., 0.));
                        for frame in 0..2 {
                            let start = std::time::Instant::now();
                            for _ in 0..20 {
                                draw(&mut big, &view, &scene, 0., &[], &[])?;
                                big.texture.wait()?;
                            }
                            if frame == 1 {
                                eprintln!(
                                    "{label} 2900x3104 eye, glow {}: {:.3} ms",
                                    glow.is_some(),
                                    start.elapsed().as_secs_f64() * 50.
                                );
                            }
                        }
                    }
                }
            }
            if room == World::Penthouse && time != 1. {
                deck_light.push(levels[0].saturating_sub(levels[1]));
            }
            if room == World::Cinema || time == 2. {
                assert!(
                    levels[0] > levels[1] + levels[1] / 20,
                    "seats pick up the screen in {room:?} at {time}: {levels:?}"
                );
            }
        }
        assert!(
            deck_light[1] > 5 * deck_light[0],
            "daylight washes out the glow: {deck_light:?}"
        );
        Ok(())
    }
}
