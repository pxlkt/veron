pub type Matrix = [[f32; 4]; 3];
pub const PIXELS_PER_METER: f32 = 1200.;
pub const SCALE: f64 = 1.;

pub const M: f32 = SCALE as f32 / PIXELS_PER_METER;
pub const CENTER: [f32; 3] = [0., 1.45, 0.];
pub const OUTPUT: [i32; 2] = [1920, 1080];
/// The taskbar's distance from the center point, until it is moved.
pub const TASKBAR_DEPTH: f32 = 1.;
/// Which of two surfaces is in front where they share a plane. Apart from
/// that, depth decides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(test, derive(serde::Serialize))]
pub enum ZOrder {
    /// The theater screen where a room has it: a thing of that room, which
    /// the room's own things may stand in front of. Everything else of the
    /// desktop is drawn over the room, wherever it is.
    Room,
    Zone,
    Window,
    Chrome,
    Held,
    /// Windows that stand in front of the theater screen.
    Raised,
    Shell,
    /// What is read over everything, and keeps its color where all else has lost
    /// it.
    Word,
}
pub fn pixels(size: [f32; 2]) -> [u32; 2] {
    #[cfg(test)]
    let size = size.map(|n| n * FINER.get());
    size.map(|n| (n * PIXELS_PER_METER).round().max(1.) as u32)
}
#[cfg(test)]
thread_local! {
    /// How much finer than in the headset a picture for the website is.
    pub static FINER: std::cell::Cell<f32> = const { std::cell::Cell::new(1.) };
}
pub fn logical(m: f64) -> f64 {
    m / M as f64
}
#[derive(Clone, Copy)]
pub struct Pose(pub Matrix);
impl Pose {
    pub const IDENTITY: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
    pub fn translate_local(self, x: f32, y: f32, z: f32) -> Matrix {
        self.0.map(|mut r| {
            r[3] += r[0] * x + r[1] * y + r[2] * z;
            r
        })
    }
    pub fn axis(&self, i: usize) -> [f32; 3] {
        self.0.map(|r| r[i])
    }
    pub fn origin(&self) -> [f32; 3] {
        self.axis(3)
    }
    /// A point in this frame, in the outer one.
    pub fn apply(&self, p: [f32; 3]) -> [f32; 3] {
        self.0
            .map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
    }
    /// This frame followed by `inner`, which is given relative to it.
    pub fn then(&self, inner: Matrix) -> Matrix {
        let a = self.0;
        std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                (0..3).map(|k| a[i][k] * inner[k][j]).sum::<f32>()
                    + if j == 3 { a[i][3] } else { 0. }
            })
        })
    }
    /// How large what is in this frame is outside of it: 1 for a rigid one,
    /// as nearly all are.
    pub fn scale(&self) -> f32 {
        let x = self.axis(0);
        let k = dot(x, x).sqrt();
        // Rounding makes nothing larger.
        if (k - 1.).abs() < 1e-4 { 1. } else { k }
    }
    /// This and all in it, so many times as large and as far from the origin.
    pub fn times(self, k: f32) -> Matrix {
        self.0.map(|row| row.map(|v| v * k))
    }
    /// The same place, and all in it so many times as large.
    pub fn sized(self, k: f32) -> Matrix {
        self.0.map(|[x, y, z, at]| [x * k, y * k, z * k, at])
    }
    /// The inverse of a transform that only moves, turns and scales alike all
    /// ways.
    pub fn inverse(&self) -> Matrix {
        let a = self.0;
        let o = self.origin();
        let k = 1. / self.scale().powi(2);
        std::array::from_fn(|i| {
            let mut r = [a[0][i] * k, a[1][i] * k, a[2][i] * k, 0.];
            r[3] = -(0..3).map(|k| r[k] * o[k]).sum::<f32>();
            r
        })
    }
    /// A pose at `origin` that is level across, facing back along bearing
    /// `yaw` and tipped to face down from `rise` up: how a panel on a
    /// sphere faces the sphere's center.
    pub fn aimed(origin: [f32; 3], yaw: f32, rise: f32) -> Matrix {
        let ((s, c), (sr, cr)) = (yaw.sin_cos(), rise.sin_cos());
        [
            [c, -s * sr, -s * cr, origin[0]],
            [0., cr, -sr, origin[1]],
            [s, c * sr, c * cr, origin[2]],
        ]
    }
    /// This pose turned about its origin to face `eyes`, level across for
    /// someone whose up is `up`. Where that leaves no way up it keeps its
    /// own, and right at the eyes it stays.
    pub fn facing(&self, eyes: [f32; 3], up: [f32; 3]) -> Matrix {
        let unit = |v: [f32; 3]| {
            let length = dot(v, v).sqrt();
            (length > 0.05).then(|| v.map(|v| v / length))
        };
        let o = self.origin();
        let Some(z) = unit(std::array::from_fn(|i| eyes[i] - o[i])) else {
            return self.0;
        };
        let Some(x) = unit(cross(up, z)).or_else(|| unit(cross(self.axis(1), z))) else {
            return self.0;
        };
        let y = cross(z, x);
        std::array::from_fn(|i| [x[i], y[i], z[i], o[i]])
    }
    /// The turn that takes this pose's orientation to `to`'s, as a unit
    /// axis in standing space and an angle, the short way round.
    pub fn turn_to(&self, to: Matrix) -> ([f32; 3], f32) {
        let b = Pose(to);
        // D = R_to · R_selfᵀ, built from the axes both poses share.
        let d = |i: usize, j: usize| (0..3).map(|k| b.axis(k)[i] * self.axis(k)[j]).sum::<f32>();
        let trace = d(0, 0) + d(1, 1) + d(2, 2);
        let skew = [d(2, 1) - d(1, 2), d(0, 2) - d(2, 0), d(1, 0) - d(0, 1)];
        let length = dot(skew, skew).sqrt();
        if length < 1e-7 {
            // The same orientation. (Or a half turn, which a hand never
            // makes between two frames.)
            return ([0., 1., 0.], 0.);
        }
        // The skew is twice the sine and the trace has twice the cosine: from
        // both, small turns come out as exact as large ones.
        (skew.map(|v| v / length), length.atan2(trace - 1.))
    }
    /// The pose a fraction `t` of the way to `to`: its origin along the
    /// line between them and its orientation turned the short way round.
    pub fn blend(self, to: Matrix, t: f32) -> Matrix {
        let (axis, angle) = self.turn_to(to);
        let (a, b) = (self.origin(), Pose(to).origin());
        let mut m = self.about(a, axis, angle * t);
        for i in 0..3 {
            m[i][3] = a[i] + t * (b[i] - a[i])
        }
        m
    }
    /// This pose with what rounding has added up in its axes taken out, and any
    /// scale.
    pub fn squared(self) -> Matrix {
        let unit = |v: [f32; 3]| {
            let length = dot(v, v).sqrt();
            v.map(|v| v / length)
        };
        let z = unit(self.axis(2));
        let x = unit(cross(self.axis(1), z));
        let (y, o) = (cross(z, x), self.origin());
        std::array::from_fn(|i| [x[i], y[i], z[i], o[i]])
    }
    /// The pose turned by `angle` about `axis`, a unit vector, through `pivot`.
    pub fn about(self, pivot: [f32; 3], axis: [f32; 3], angle: f32) -> Matrix {
        let (sin, cos) = angle.sin_cos();
        let turn = |v: [f32; 3]| -> [f32; 3] {
            let along = dot(axis, v) * (1. - cos);
            let side = cross(axis, v);
            std::array::from_fn(|i| v[i] * cos + side[i] * sin + axis[i] * along)
        };
        let origin = self.origin();
        let columns = [0, 1, 2].map(|i| turn(self.axis(i)));
        let arm = turn(std::array::from_fn(|i| origin[i] - pivot[i]));
        std::array::from_fn(|i| {
            [
                columns[0][i],
                columns[1][i],
                columns[2][i],
                pivot[i] + arm[i],
            ]
        })
    }
    /// This pose as seen from `frame`: `frame`⁻¹ · `self`. In a frame that is
    /// scaled it is no longer rigid: see `squared`.
    pub fn within(self, frame: Matrix) -> Matrix {
        let (f, origin) = (Pose(frame), self.origin());
        let offset: [f32; 3] = std::array::from_fn(|i| origin[i] - frame[i][3]);
        let k = 1. / f.scale().powi(2);
        std::array::from_fn(|i| {
            let row = f.axis(i).map(|v| v * k);
            [
                dot(row, self.axis(0)),
                dot(row, self.axis(1)),
                dot(row, self.axis(2)),
                dot(row, offset),
            ]
        })
    }
    // Rigid standing-space transforms. Controller tips point along local -Z.
    pub fn ray_plane(&self, panel: Matrix) -> Option<(f32, [f64; 2])> {
        let ray = self.0;
        let dot = |axis: usize, dir: bool| {
            (0..3)
                .map(|i| {
                    panel[i][axis]
                        * if dir {
                            -ray[i][2]
                        } else {
                            ray[i][3] - panel[i][3]
                        }
                })
                .sum::<f32>()
        };
        let dz = dot(2, true);
        if dz >= -1e-5 {
            return None;
        }
        let t = -dot(2, false) / dz;
        if t <= 0. {
            return None;
        }
        let local = |i| (dot(i, false) + t * dot(i, true)) as f64;
        Some((t, [local(0), -local(1)]))
    }
}
/// A rectangle standing in the world: the one shape everything drawn and
/// everything pointed at has. It is centered on its pose and faces its +Z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub pose: Matrix,
    /// Width and height in meters; the width is measured along the bend.
    pub size: [f32; 2],
    /// The share of a full circle the width bends toward the viewer, round
    /// a vertical axis. 0 is flat.
    pub curve: f32,
}
impl Placement {
    pub fn flat(pose: Matrix, size: [f32; 2]) -> Self {
        Self {
            pose,
            size,
            curve: 0.,
        }
    }
    /// Where a ray first meets the front of it: how far along the ray, and
    /// the point in meters from the middle, x to the right and y down, x
    /// following the bend.
    pub fn hit(&self, ray: Matrix) -> Option<(f32, [f32; 2])> {
        self.meet(ray, self.size)
    }
    /// The same, also past its edges: as far as its bend still faces its
    /// front.
    pub fn reach(&self, ray: Matrix) -> Option<(f32, [f32; 2])> {
        let wide = if self.curve > 0. {
            self.size[0] / (2. * self.curve)
        } else {
            f32::INFINITY
        };
        self.meet(ray, [wide, f32::INFINITY])
    }
    fn meet(&self, ray: Matrix, [wide, high]: [f32; 2]) -> Option<(f32, [f32; 2])> {
        let local = Pose(ray).within(self.pose);
        let (o, d) = (Pose(local).origin(), local.map(|row| -row[2]));
        let inside = |t: f32, x: f32| {
            let y = -(o[1] + t * d[1]);
            (t > 0. && x.abs() <= wide / 2. && y.abs() <= high / 2.).then_some((t, [x, y]))
        };
        if self.curve <= 0. {
            if d[2] >= -1e-5 {
                return None;
            }
            let t = -o[2] / d[2];
            return inside(t, o[0] + t * d[0]);
        }
        // A cylinder of this radius whose axis stands in front of the middle.
        let r = self.size[0] / (TAU * self.curve);
        let (qx, qz) = (o[0], o[2] - r);
        let a = d[0] * d[0] + d[2] * d[2];
        let b = qx * d[0] + qz * d[2];
        let disc = b * b - a * (qx * qx + qz * qz - r * r);
        if a < 1e-9 || disc < 0. {
            return None;
        }
        [-1., 1.].into_iter().find_map(|sign| {
            let t = (-b + sign * disc.sqrt()) / a;
            let (x, z) = (o[0] + t * d[0], o[2] + t * d[2]);
            inside(t, x.atan2(r - z) * r)
        })
    }
}
pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
use std::f32::consts::{PI, TAU};
pub fn wrap(a: f32) -> f32 {
    (a + PI).rem_euclid(TAU) - PI
}
/// A camera-facing ribbon along the controller ray. Its local +Y ends at
/// the hit point. Use the controller's X axis for a head-on ray.
pub fn beam(ray: Matrix, t: f32, eye: [f32; 3]) -> Matrix {
    let y = ray.map(|r| -r[2]);
    let origin = Pose(ray).origin();
    let toward = std::array::from_fn(|i| eye[i] - origin[i]);
    let side = cross(y, toward);
    let length = side.iter().map(|a| a * a).sum::<f32>().sqrt();
    let x = if length > 0.001 {
        side.map(|v| v / length)
    } else {
        Pose(ray).axis(0)
    };
    let z = cross(x, y);
    std::array::from_fn(|i| [x[i], y[i], z[i], ray[i][3] + y[i] * t / 2.])
}

#[cfg(test)]
mod tests {
    use super::*;
    const LEVEL: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
    #[test]
    fn a_ray_meets_a_plane_from_the_front() {
        let panel = Pose(LEVEL).translate_local(0., 0., -2.);
        let ray = Pose(LEVEL).translate_local(0.125, 0., 0.);
        assert_eq!(Pose(ray).ray_plane(panel), Some((2., [0.125, 0.])));
        assert_eq!(Pose(panel).ray_plane(ray), None);
    }
    #[test]
    fn a_placement_is_met_inside_its_edges_flat_or_bent() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        let flat = Placement::flat(Pose(LEVEL).translate_local(0., 0., -2.), [1., 0.5]);
        let from = |x: f32, y: f32| Pose(LEVEL).translate_local(x, y, 0.);
        // Right of and above the middle: y runs down.
        let (t, [x, y]) = flat.hit(from(0.3, 0.2)).unwrap();
        assert!(near(t, 2.) && near(x, 0.3) && near(y, -0.2));
        assert_eq!(flat.hit(from(0.51, 0.)), None, "past the edge");
        assert_eq!(flat.hit(from(0., 0.26)), None);
        // From behind, and pointing away, there is nothing.
        let behind = Pose(Pose(LEVEL).about([0.; 3], [0., 1., 0.], PI)).translate_local(0., 0., 4.);
        assert_eq!(flat.hit(behind), None);
        assert_eq!(flat.hit(Pose(LEVEL).about([0.; 3], [0., 1., 0.], PI)), None);
        // Half a cylinder of radius 1 whose middle is 2 m ahead: its axis
        // is 1 m ahead, and its edges come round to either side of it.
        let bent = Placement {
            pose: flat.pose,
            size: [PI, 0.5],
            curve: 0.5,
        };
        let (t, [x, _]) = bent.hit(from(0., 0.)).unwrap();
        assert!(near(t, 2.) && near(x, 0.));
        // A ray from the axis, turned 45° right, meets it a quarter of a
        // turn's arc along, one radius away.
        let mut turned = Pose(LEVEL).about([0.; 3], [0., 1., 0.], -PI / 4.);
        turned[2][3] = -1.;
        let (t, [x, _]) = bent.hit(turned).unwrap();
        assert!(near(t, 1.) && near(x, PI / 4.), "{t} {x}");
        // The flat sheet of that width would be met somewhere else.
        let (_, [x, _]) = Placement::flat(bent.pose, bent.size).hit(turned).unwrap();
        assert!(near(x, 1.));
    }
    #[test]
    fn a_blend_turns_and_moves_part_of_the_way() {
        let from = Pose(LEVEL).translate_local(0., 1., 0.);
        let to = Pose(from).about([0., 1., 0.], [0., 1., 0.], 0.4);
        let to = Pose(to).translate_local(0.2, 0., 0.);
        let (axis, angle) = Pose(from).turn_to(to);
        assert!((angle - 0.4).abs() < 1e-4 && (axis[1] - 1.).abs() < 1e-4);
        let half = Pose(from).blend(to, 0.5);
        assert!((Pose(from).turn_to(half).1 - 0.2).abs() < 1e-4);
        let (a, b, m) = (Pose(from).origin(), Pose(to).origin(), Pose(half).origin());
        assert!((0..3).all(|i| (m[i] - (a[i] + b[i]) / 2.).abs() < 1e-5));
        assert_eq!(Pose(from).blend(to, 0.), from);
        let whole = Pose(from).blend(to, 1.);
        assert!((0..3).all(|i| (0..4).all(|j| (whole[i][j] - to[i][j]).abs() < 1e-5)));
    }
}
