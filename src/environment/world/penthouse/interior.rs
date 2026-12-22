//! Both suites share the terrace, glazing, and a passage beside the island.
use super::*;
use std::f32::consts::FRAC_PI_2;
#[cfg(test)]
use std::f32::consts::PI;

pub(super) const BACK: f32 = 11.;
const SOFA: f32 = -3.35;
const BAY: f32 = 7.15;
/// The middle of the bed.
const BED: f32 = 4.5;
/// Whoever lies there is propped up on pillows, well over the duvet.
const EYE: Point = [BED, 0.1, 9.93];
/// The middle of the pillows, behind the eyes of whoever lies on them.
const PILLOW: f32 = 10.08;
/// The eyes on the sofa are this far before its middle, clear of the cushion
/// at their back.
const FORWARD: f32 = 0.48;
const RISE: f32 = 1.94;
const REACH: f32 = 0.606;
fn canopy() -> Screen {
    Screen {
        // The normal passes through the middle pillow.
        center: [BED, EYE[1] + RISE, EYE[2] - REACH],
        angles: [0., RISE.atan2(REACH), 0.],
        half: [1.37, 1.37 * 9. / 16.],
    }
}
const TV: Screen = Screen {
    center: [-6.69, 0.59, BAY],
    angles: [-FRAC_PI_2, 0., 0.],
    half: [1.58, 1.58 * 9. / 16.],
};

fn rect(x: f32, z: f32, w: f32, d: f32) -> Vec<[f32; 2]> {
    vec![
        [x - w, z - d],
        [x + w, z - d],
        [x + w, z + d],
        [x - w, z + d],
    ]
}
pub(super) fn living() -> Part {
    let far = ALL[1][0];
    Part {
        label: Some(("Living Room", [-1.2, 9.6])),
        screen: TV,
        stage: rect(-6.68, BAY, 0.27, 2.1),
        across: TV.across(),
        area: [[-far, FRONT], [DIVIDER, far]],
    }
}
pub(super) fn bedroom() -> Part {
    let far = ALL[1][0];
    Part {
        label: Some(("Bed", [BED, 7.7])),
        screen: canopy(),
        stage: rect(BED, canopy().center[2], canopy().half[0], 0.18),
        across: canopy().across(),
        area: [[DIVIDER, FRONT], [far; 2]],
    }
}
/// Those on the sofa, then those in the bed.
pub(super) fn seats() -> impl Iterator<Item = Seat> {
    let sofa = (0..3).map(|i| {
        let z = BAY + (1. - i as f32) * 0.94;
        Seat {
            part: super::LIVING,
            row: 'B',
            number: i + 1,
            eye: [SOFA - FORWARD, 0.21, z],
            rest: Rest {
                cushion: 0.7,
                back: 0.38,
                lean: 0.12,
                front: 0.2,
                feet: 1.17,
                lying: false,
                arms: None,
            },
            shape: rect(SOFA - 0.17, z, 0.53, 0.465),
        }
    });
    let bed = (0..3).map(|i| {
        let x = BED + (i as f32 - 1.) * 0.72;
        Seat {
            part: super::BED,
            row: 'C',
            number: i + 1,
            eye: [x, EYE[1], EYE[2]],
            rest: Rest {
                // They sit on the duvet, and lean far back into the pillows.
                cushion: 0.36,
                back: -0.5,
                lean: 1.12,
                front: 2.,
                feet: 0.36,
                lying: true,
                arms: None,
            },
            shape: rect(x, PILLOW, 0.35, 0.37),
        }
    });
    sofa.chain(bed)
}
/// What is in the way of whoever walks through the rooms.
pub(super) fn walls() -> impl Iterator<Item = Area> {
    let [front, back] = PASSAGE;
    let curtain = |x: f32| around([x, 4.2], [0.45, 0.25]);
    [
        [[-9., FRONT], [-EDGE + 0.1, BACK]],
        [[EDGE - 0.1, FRONT], [9., BACK]],
        [[-9., BACK - 0.12], [9., 12.]],
        curtain(-6.5),
        curtain(1.5),
        curtain(2.5),
        curtain(6.5),
        [[DIVIDER - 0.12, FRONT], [DIVIDER + 0.12, front]],
        [[DIVIDER - 0.12, back], [DIVIDER + 0.2, BACK]],
        // The television's wall, the sofa and the tables before it.
        [[-9., BAY - 2.2], [-6.15, BAY + 2.2]],
        [[SOFA - 0.74, BAY - 1.67], [SOFA + 0.38, BAY + 1.67]],
        around([-4.86, 7.41], [0.52; 2]),
        around([-4.66, 6.56], [0.31; 2]),
        around([-5.94, 9.94], [0.4; 2]),
        around([1.01, 5.], [0.4; 2]),
        // Shelves, the way in, and the kitchen with its island and stools.
        [[-4.6, 10.1], [-2.4, BACK]],
        [[-2.4, 10.6], [-0.75, BACK]],
        [[-0.75, 10.12], [DIVIDER, BACK]],
        [[-0.78, 7.42], [1.54, 8.68]],
        [[-0.55, 6.77], [1.21, 7.42]],
        // The bed, what stands beside it and before it.
        [[BED - 1.28, 8.09], [BED + 1.28, BACK]],
        [[DIVIDER, 9.92], [EDGE, BACK]],
        around([6., 5.38], [0.4; 2]),
        [[6.36, 5.8], [9., 8.4]],
    ]
    .into_iter()
}

#[cfg(test)]
pub(super) fn build(b: &mut Builder, plan: &Plan) {
    lounge_room(b, plan);
    suite(b, plan);
    kitchen(b);
    ceiling(b);
    media_wall(b);
    remote(b);
    b.block(Oak, [0., -1.1, 7.5], [14., 0.2, 7.]);
    b.block(Chalk, [0., 2.42, 7.5], [14., 0.08, 7.]);
    b.block(Chalk, [0., 0.7, BACK], [14., 3.4, 0.18]);
    for x in [-EDGE, EDGE] {
        b.block(Chalk, [x, 0.7, 7.5], [0.18, 3.4, 7.]);
    }
    // Open pocket door with a deep walnut reveal.
    let [front, back] = PASSAGE;
    for (y, z, h, d) in [
        (0.7, (FRONT + front) / 2., 3.4, front - FRONT),
        (0.7, (back + BACK) / 2., 3.4, BACK - back),
        (2., (front + back) / 2., 0.8, back - front),
    ] {
        b.block(Oak, [DIVIDER, y, z], [0.18, h, d]);
    }
    for z in PASSAGE {
        b.block(Bronze, [DIVIDER, 0.3, z], [0.23, 2.63, 0.04]);
    }
    for (x, w) in [(-2.5, 8.72), (BED, 4.72)] {
        for z in [4.42, 10.56] {
            b.block(Oak, [x, 2.28, z], [w - 0.56, 0.22, 0.36]);
            b.block(
                Led,
                [x, 2.28, z + if z < 6. { 0.20 } else { -0.20 }],
                [w - 0.56, 0.04, 0.03],
            );
        }
        for side in [-1., 1.] {
            let edge = x + side * (w / 2. - 0.13);
            b.block(Oak, [edge, 2.28, 7.5], [0.28, 0.22, 6.84]);
            b.block(Led, [edge - side * 0.15, 2.28, 7.5], [0.027, 0.038, 6.79]);
            // Folded floor-length drapes drawn back to the piers.
            b.grid(Mist, [48, 3], |i, j| {
                let u = i as f32 / 48.;
                let a = u * TAU * 5.;
                (
                    [
                        edge - side * (0.06 + u * (0.52 - j as f32 * 0.024)),
                        -0.968 + 1.045 * j as f32,
                        4.32 + 0.064 * a.sin(),
                    ],
                    [side * a.cos(), 0., 0.55],
                    0.74 + 0.23 * a.sin(),
                )
            });
        }
    }
    for x in [-5.65, -3.25, -0.85, 3.08, 5.92] {
        for z in [5.32, 8.85] {
            drum(b, Bronze, [x, 2.35, z], 0.107, 0.04);
            drum(b, Led, [x, 2.34, z], 0.078, 0.015);
        }
    }
}

// Work in screen coordinates so bezel, rear housing and panel stay parallel.
#[cfg(test)]
fn display(b: &mut Builder, s: Screen) {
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
#[cfg(test)]
fn suite(b: &mut Builder, plan: &Plan) {
    display(b, canopy());
    // Twin ceiling plates and pivoting yokes on the VESA rails.
    for x in [BED - 0.72, BED + 0.72] {
        b.block(Metal, [x, 2.35, 9.49], [0.19, 0.07, 0.62]);
        b.block(Bronze, [x, 2.23, 9.48], [0.09, 0.22, 0.12]);
        b.block(Metal, [x, 2.19, 9.42], [0.16, 0.105, 0.18]);
    }
    b.rounded(Wool, [BED, -0.98, 9.06], [3.76, 0.04, 3.44], 0.017, 0.);
    b.block(Metal, [BED, -0.87, 9.42], [2.08, 0.23, 2.32]);
    b.rounded(Oak, [BED, -0.73, 9.42], [2.55, 0.17, 2.58], 0.065, 0.);
    b.rounded_mesh::<3>(Linen, [BED, -0.533, 9.42], [2.33, 0.286, 2.46], 0.05, 0.);
    b.block(Oak, [BED, 0.05, 10.8], [4.76, 2.1, 0.19]);
    b.block(Led, [BED, 1.113, 10.8], [4.65, 0.026, 0.065]);
    for i in -3..=3 {
        b.rounded(
            Pad,
            [BED + i as f32 * 0.385, 0.034, 10.61],
            [0.378, 1.56, 0.2],
            0.088,
            0.,
        );
    }
    for side in [-1., 1.] {
        for i in 0..5 {
            b.block(
                Bronze,
                [BED + side * (1.41 + i as f32 * 0.056), 0.16, 10.68],
                [0.02, 1.74, 0.054],
            );
        }
    }
    for y in [0.85, 0.92] {
        b.block(Bronze, [BED, y, 10.68], [2.78, 0.02, 0.058]);
    }
    let before = b.chairs.len();
    for (range, pillow) in pillows(plan)
        .iter()
        .enumerate()
        .map(|(i, p)| (i / LAID.len(), p))
    {
        let start = b.indices.len() as u32;
        pillow.put(b);
        // Those of a place go with it.
        let end = b.indices.len() as u32;
        match b.chairs.get_mut(before + range) {
            Some(all) => all.end = end,
            None if range < 3 => b.chairs.push(start..end),
            None => {}
        }
    }
    duvet(b);
    for side in [-1., 1.] {
        let x = BED + side * 1.79;
        b.block(Oak, [x, -0.532, 10.32], [0.79, 0.31, 0.67]);
        b.block(Mist, [x, -0.531, 9.974], [0.742, 0.24, 0.034]);
        b.block(Bronze, [x, -0.51, 9.94], [0.2, 0.025, 0.04]);
        drum(b, Bronze, [x, 1.99, 10.16], 0.016, 0.4);
        drum(b, Bronze, [x, 0.55, 10.16], 0.012, 1.45);
        drum(b, Led, [x, 0.21, 10.16], 0.135, 0.36);
        for k in 0..18 {
            let (s, c) = (k as f32 * TAU / 18.).sin_cos();
            b.block(
                Bronze,
                [x + 0.136 * c, 0.39, 10.16 + 0.136 * s],
                [0.009, 0.35, 0.009],
            );
        }
        for y in [0.259, 0.517] {
            drum(b, Bronze, [x, y, 10.16], 0.143, 0.014);
        }
        for y in [0.19, 0.565] {
            drum(b, Bronze, [x, y, 10.16], 0.149, 0.04);
        }
        books(b, x, -0.37, 10.26);
    }
    plant(b, 6., 5.38, 1.86);
    // Dressing console and a framed landscape facing the bed.
    b.block(Oak, [6.68, -0.22, 7.1], [0.46, 0.32, 2.45]);
    for i in -1..=1 {
        let z = 7.1 + i as f32 * 0.808;
        b.block(Mist, [6.436, -0.225, z], [0.034, 0.27, 0.796]);
        b.block(Bronze, [6.41, -0.145, z], [0.035, 0.014, 0.213]);
    }
    b.block(Stone, [6.65, -0.038, 7.1], [0.52, 0.055, 2.51]);
    art(b, 6.86, 1., 7.16, 1.98, 1.44);
    vase(b, 6.62, 0., 6.25);
    books(b, 6.6, 0., 7.98);
    // Flush ensuite door with a dark pull.
    b.block(Metal, [2.11, 0.285, 7.42], [0.072, 2.61, 1.39]);
    b.block(Oak, [2.115, 0.28, 7.42], [0.078, 2.56, 1.33]);
    b.block(Metal, [2.17, 0.13, 7.88], [0.04, 0.53, 0.06]);
}
#[cfg(test)]
fn books(b: &mut Builder, x: f32, y: f32, z: f32) {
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
/// A pillow, or a side of one: how large it is, how far it swells to either
/// side of its seam, and how it lies.
#[cfg(test)]
struct Cushion {
    m: Material,
    at: Point,
    size: [f32; 2],
    swell: [f32; 2],
    /// How far it is turned up from lying flat, then round.
    turned: [f32; 2],
    /// Its corners, side by side. Where it lies on others it is pressed flat.
    sides: [Vec<Point>; 2],
}
/// Corners across a side of a pillow and along it.
#[cfg(test)]
const WEAVE: [usize; 2] = [24, 18];
#[cfg(test)]
impl Cushion {
    fn new(
        m: Material,
        at: Point,
        size: [f32; 2],
        swell: [f32; 2],
        turned: [f32; 2],
        under: &[Self],
    ) -> Self {
        let mut new = Self {
            m,
            at,
            size,
            swell,
            turned,
            sides: Default::default(),
        };
        new.sides = [1., -1.].map(|side| {
            let all = (0..=WEAVE[1]).flat_map(|j| (0..=WEAVE[0]).map(move |i| [i, j]));
            all.map(|[i, j]| {
                // Finer toward the seam, where it curves most.
                let near = |k: usize, n: usize| ((k as f32 / n as f32 - 0.5) * PI).sin();
                let (u, v) = (near(i, WEAVE[0]), side * near(j, WEAVE[1]));
                let crease =
                    0.004 * (9. * u + 4. * v + 40. * at[0]).sin() * (7. * v - 3. * u).cos();
                let swell = swell[(side < 0.) as usize] + crease;
                let h = side * full(u, v) * swell;
                let [a, e] = new.seam(u, v);
                (under.iter()).fold(new.place([a, h, e]), |p, other| other.press(p, at))
            })
            .collect()
        });
        new
    }
    /// Its corners stick out from sides that are drawn in.
    fn seam(&self, u: f32, v: f32) -> [f32; 2] {
        let [w, d] = self.size;
        [
            w / 2. * u * (1. - 0.055 * (1. - v * v)),
            d / 2. * v * (1. - 0.075 * (1. - u * u)),
        ]
    }
    fn place(&self, [a, h, e]: Point) -> Point {
        let [[s, c], [sr, cr]] = self.turned.map(|t| [t.sin(), t.cos()]);
        let back = e * c - h * s;
        let [x, y, z] = self.at;
        [
            x + a * cr + back * sr,
            y + h * c + e * s,
            z + back * cr - a * sr,
        ]
    }
    fn within(&self, p: Point) -> Point {
        let [[s, c], [sr, cr]] = self.turned.map(|t| [t.sin(), t.cos()]);
        let [x, y, z] = std::array::from_fn(|i| p[i] - self.at[i]);
        let (a, back) = (x * cr - z * sr, x * sr + z * cr);
        [a, y * c - back * s, y * s + back * c]
    }
    /// How far below its upper side and above its lower one a point is, by
    /// how it lies in it.
    fn depth(&self, p: Point) -> Option<[f32; 2]> {
        let [a, h, e] = self.within(p);
        let [w, d] = self.size;
        let (mut u, mut v) = (2. * a / w, 2. * e / d);
        for _ in 0..4 {
            u = 2. * a / w / (1. - 0.055 * (1. - v * v).max(0.));
            v = 2. * e / d / (1. - 0.075 * (1. - u * u).max(0.))
        }
        if u.abs() >= 1. || v.abs() >= 1. {
            return None;
        }
        let [over, under] = self.swell.map(|s| full(u, v) * s);
        (h < over && h > -under).then_some([over - h, h + under])
    }
    /// What is in it goes out to the side that this lies on.
    fn press(&self, p: Point, middle: Point) -> Point {
        const CLEAR: f32 = 0.007;
        let Some([over, under]) = self.depth(p) else {
            return p;
        };
        let [a, h, e] = self.within(p);
        let upper = self.within(middle)[1] > 0.;
        let h = if upper {
            h + over + CLEAR
        } else {
            h - under - CLEAR
        };
        self.place([a, h, e])
    }
    fn put(&self, b: &mut Builder) {
        for side in &self.sides {
            b.surface(self.m, WEAVE, false, |i, j| {
                (side[j * (WEAVE[0] + 1) + i], 1.)
            })
        }
    }
}
#[cfg(test)]
fn full(u: f32, v: f32) -> f32 {
    ((1. - u.powi(4)) * (1. - v.powi(4))).max(0.).sqrt()
}
/// What each place has: one that stands against the headboard, one that lies
/// flat, and one on that and against the other, for a head. Its height and how
/// far back it is, its size, how it swells, how far it is turned up, and how
/// much of how crooked that place's are it has.
#[cfg(test)]
type Laid = ([f32; 2], [f32; 2], [f32; 2], f32, f32);
#[cfg(test)]
const LAID: [Laid; 3] = [
    ([-0.05, 10.4], [0.68, 0.6], [0.1, 0.06], 1.3, 0.5),
    ([-0.292, 9.985], [0.68, 0.56], [0.12, 0.09], 0.04, 1.),
    ([-0.065, 10.13], [0.67, 0.5], [0.12, 0.08], 0.5, -1.),
];
/// Place by place, then two small ones between them. Nobody has put them down
/// quite straight.
#[cfg(test)]
fn pillows(plan: &Plan) -> Vec<Cushion> {
    let mut all: Vec<Cushion> = vec![];
    for seat in plan.seats.iter().filter(|s| s.part == super::BED) {
        let off = [0.05, -0.06, 0.04][seat.number as usize - 1];
        for ([y, z], size, swell, up, by) in LAID {
            let at = [seat.eye[0] + off * by * 0.3, y, z];
            all.push(Cushion::new(Pillow, at, size, swell, [up, off * by], &all))
        }
    }
    for (side, m, turn) in [(-1., Jade, 0.16), (1., Clay, -0.12)] {
        let at = [BED + side * 0.36, 0.235, 10.31];
        let small = Cushion::new(m, at, [0.38, 0.36], [0.075, 0.055], [1.1, turn], &all);
        all.push(small)
    }
    all
}
/// How the duvet lies: its top and half its width, the end at the pillows and
/// the one at the foot, how it rolls over its edges and how far down it hangs.
#[cfg(test)]
const TOP: f32 = -0.285;
#[cfg(test)]
const SPREAD: f32 = 1.205;
#[cfg(test)]
const ENDS: [f32; 2] = [9.7, 8.14];
#[cfg(test)]
const ROLL: f32 = 0.1;
#[cfg(test)]
const HANG: f32 = 0.345;
/// How much higher than its edges the duvet is, `x` from the middle of the bed.
#[cfg(test)]
fn puff(x: f32, z: f32) -> f32 {
    let edge = (SPREAD - ROLL - x.abs()).min(z - ENDS[1] - ROLL) / 0.22;
    let edge = edge.clamp(0., 1.);
    let folds = (5.3 * x + 2.1 * z).sin() * (3.7 * z - 1.9 * x).cos()
        + 0.5 * (9.1 * z + 3.3 * x + 1.).sin() * (6.7 * x).cos();
    edge * edge * (3. - 2. * edge) * (0.03 + 0.016 * folds)
}
/// How far out a fold stands where it hangs, `q` meters along its edge.
#[cfg(test)]
fn fold(q: f32) -> f32 {
    0.009 * (q * 17.).sin() + 0.005 * (q * 29. + 1.).sin()
}
/// Cloth hanging over an edge: how far out and down it is at step `j` of 10,
/// from its hem up.
#[cfg(test)]
fn hanging(j: usize, hang: f32, fold: f32) -> [f32; 2] {
    if j > 5 {
        let (s, c) = ((10 - j) as f32 / 5. * FRAC_PI_2).sin_cos();
        return [ROLL * s, ROLL * (1. - c)];
    }
    let down = ROLL + (hang - ROLL) * (1. - j as f32 / 5.);
    [ROLL + fold * (down - ROLL) / (HANG - ROLL), down]
}
/// It hangs over both sides and the foot. A cuff is turned down before the
/// pillows, and a throw lies across the foot.
#[cfg(test)]
fn duvet(b: &mut Builder) {
    let [head, foot] = ENDS;
    let (w, near) = (SPREAD - ROLL, foot + ROLL);
    b.surface(Linen, [56, 32], false, |i, j| {
        let x = w * (i as f32 / 28. - 1.);
        let z = near + (head - near) * j as f32 / 32.;
        ([BED + x, TOP + puff(x, z), z], 1.)
    });
    // Along its edge, from the head on the left round the foot.
    let (long, round) = (head - near, FRAC_PI_2 * ROLL);
    let mut edge: Vec<([f32; 2], f32, f32)> = vec![];
    for i in 0..=24 {
        let k = i as f32 / 24.;
        edge.push(([-w, head - long * k], -FRAC_PI_2, long * k))
    }
    for i in 1..6 {
        let k = i as f32 / 6.;
        edge.push(([-w, near], FRAC_PI_2 * (k - 1.), long + round * k))
    }
    for i in 0..=36 {
        let k = i as f32 / 36.;
        edge.push(([w * (2. * k - 1.), near], 0., long + round + 2. * w * k))
    }
    for i in 1..6 {
        let k = i as f32 / 6.;
        edge.push(([w, near], FRAC_PI_2 * k, long + round * (1. + k) + 2. * w))
    }
    for i in 0..=24 {
        let k = i as f32 / 24.;
        let q = long * (1. + k) + 2. * (round + w);
        edge.push(([w, near + long * k], FRAC_PI_2, q))
    }
    b.surface(Linen, [edge.len() - 1, 10], false, |i, j| {
        let ([x, z], turn, q) = edge[i];
        let [out, down] = hanging(j, HANG, fold(q));
        let (s, c) = turn.sin_cos();
        ([BED + x + out * s, TOP - down, z - out * c], 1.)
    });
    let all = 2. * (long + round + w);
    // Its two ends along z, how far it lies over the duvet, how far down it
    // hangs and how thick its ends look.
    let mut across = |m, [from, to]: [f32; 2], over: f32, hang: f32, thick: [f32; 2]| {
        let mut along = vec![(from, -thick[0]), (from, -0.01), (from + 0.004, -0.003)];
        along.extend((0..=10).map(|k| {
            let (a, b) = (from + 0.014, to - 0.014);
            (a + (b - a) * k as f32 / 10., 0.)
        }));
        along.extend([(to - 0.004, -0.003), (to, -0.01), (to, -thick[1])]);
        b.surface(m, [52, along.len() - 1], false, |i, j| {
            let (z, out) = along[j];
            let out = over + out;
            if (10..=42).contains(&i) {
                let x = w * ((i as f32 - 10.) / 16. - 1.);
                return ([BED + x, TOP + puff(x, z) + out, z], 1.);
            }
            let (side, step) = if i < 10 { (-1., i) } else { (1., 52 - i) };
            let q = if i < 10 { head - z } else { all - (head - z) };
            let [far, down] = hanging(step, hang, fold(q));
            // What it lies over is square to this.
            let turn = ((10 - step) as f32 / 5.).min(1.) * FRAC_PI_2;
            let (s, c) = turn.sin_cos();
            let x = side * (w + far + out * s);
            ([BED + x, TOP - down + out * c, z], 1.)
        })
    };
    across(Cuff, [9.39, 9.72], 0.02, HANG - 0.02, [0.02, 0.09]);
    across(Throw, [8.27, 8.84], 0.013, HANG - 0.005, [0.014; 2]);
}
#[cfg(test)]
fn vase(b: &mut Builder, x: f32, y: f32, z: f32) {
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
#[cfg(test)]
fn jar(b: &mut Builder, x: f32, y: f32, z: f32) {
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
#[cfg(test)]
fn pull(b: &mut Builder, [x, y, z]: Point, long: f32, out: f32, upright: bool) {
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
#[cfg(test)]
fn art(b: &mut Builder, x: f32, y: f32, z: f32, w: f32, h: f32) {
    b.block(Bronze, [x, y, z], [0.073, h, w]);
    b.block(Linen, [x, y, z], [0.081, h - 0.06, w - 0.06]);
    b.block(Print, [x, y, z], [0.09, h - 0.21, w - 0.21]);
}
#[cfg(test)]
fn lounge_room(b: &mut Builder, plan: &Plan) {
    display(b, TV);
    b.block(Oak, [-6.84, 0.65, BAY], [0.12, 3.24, 4.26]);
    b.block(Metal, [-6.755, 0.4, BAY], [0.08, 1.2, 2.1]);
    for z in [BAY - 2.16, BAY + 2.16] {
        b.block(Led, [-6.84, 0.55, z], [0.032, 2.92, 0.036]);
    }
    b.block(Oak, [-6.57, -0.705, BAY], [0.65, 0.33, 4.28]);
    b.block(Stone, [-6.56, -0.514, BAY], [0.66, 0.044, 4.31]);
    for i in -2..=2 {
        b.block(
            Mist,
            [-6.231, -0.706, BAY + i as f32 * 0.85],
            [0.036, 0.29, 0.836],
        );
    }
    b.rounded(Bezel, [-6.42, -0.43, BAY], [0.18, 0.114, 1.57], 0.045, 0.);
    vase(b, -6.49, -0.49, 8.99);
    books(b, -6.5, -0.49, 5.4);
    b.rounded(Wool, [-4.58, -0.977, BAY], [3.68, 0.046, 4.15], 0.021, 0.);
    b.block(Oak, [SOFA - 0.15, -0.86, BAY], [1.07, 0.19, 3.08]);
    let cushion = Builder::rounded_mesh::<6>;
    for seat in plan.seats.iter().filter(|s| s.part == super::LIVING) {
        let z = seat.eye[2];
        let start = b.indices.len() as u32;
        cushion(
            b,
            Mist,
            [SOFA - 0.17, -0.664, z],
            [1.06, 0.34, 0.93],
            0.132,
            0.,
        );
        cushion(
            b,
            Pad,
            // Just behind the seat, and not in one plane with it.
            [SOFA + 0.243, -0.36, z],
            [0.255, 0.836, 0.93],
            0.119,
            0.,
        );
        cushion(
            b,
            Linen,
            [SOFA + 0.04, -0.255, z],
            [0.24, 0.639, 0.89],
            0.116,
            0.,
        );
        b.chairs.push(start..b.indices.len() as u32)
    }
    for side in [-1., 1.] {
        cushion(
            b,
            Mist,
            [SOFA - 0.16, -0.545, BAY + side * 1.534],
            [1.12, 0.59, 0.26],
            0.118,
            0.,
        );
        cushion(
            b,
            Jade,
            [SOFA - 0.275, -0.311, BAY + side * 1.264],
            [0.53, 0.46, 0.25],
            0.12,
            side * 0.24,
        );
    }
    for (x, z, r, h) in [(-4.86, 7.41, 0.57, 0.446), (-4.66, 6.56, 0.34, 0.353)] {
        drum(b, Oak, [x, -0.96, z], r * 0.64, h);
        drum(b, Bronze, [x, -0.96 + h, z], r, 0.027);
        drum(b, Stone, [x, -0.934 + h, z], r, 0.042);
    }
    books(b, -4.86, -0.445, 7.59);
    drum(b, Clay, [-4.63, -0.539, 6.53], 0.09, 0.129);
    drum(b, Bezel, [-4.63, -0.41, 6.53], 0.079, 0.002);
    plant(b, -5.94, 9.94, 1.96);
    plant(b, 1.01, 5., 1.52);
    art(b, 1.86, 1., 7.16, 1.22, 1.44);
    // Library and entry beyond the sofa.
    for (col, x) in [-4.04, -2.98].into_iter().enumerate() {
        b.block(Oak, [x, 0.52, 10.69], [1.05, 3.04, 0.42]);
        for i in 0..5 {
            let y = -0.42 + i as f32 * 0.47;
            b.block(Mist, [x, y, 10.47], [0.94, 0.429, 0.05]);
            b.block(Oak, [x, y - 0.207, 10.35], [1.05, 0.041, 0.35]);
            if (i + col) % 2 == 1 {
                if i % 3 == 1 {
                    jar(b, x, y - 0.187, 10.34);
                } else {
                    vase(b, x, y - 0.187, 10.34);
                }
            } else {
                for j in 0..8 {
                    let h = 0.22 + 0.09 * (j as f32 * 3.7 + x + y).sin();
                    let at = [x - 0.34 + j as f32 * 0.078, y - 0.184 + h / 2., 10.34];
                    b.block([Jade, Clay, Linen, Oak][j % 4], at, [0.073, h, 0.218]);
                    // Its pages, between the covers.
                    b.block(Linen, at, [0.055, h + 0.003, 0.206]);
                }
            }
        }
    }
    b.block(Metal, [-1.63, 0.29, 10.85], [1.29, 2.58, 0.146]);
    b.block(Oak, [-1.63, 0.25, 10.77], [1.18, 2.5, 0.06]);
    pull(b, [-1.18, 0.12, 10.74], 0.68, 0.055, true);
}
#[cfg(test)]
fn kitchen(b: &mut Builder) {
    // The hole that the sink hangs in, in the third cupboard.
    const SINK: [f32; 2] = [0.75, 10.49];
    const HOLE: [f32; 2] = [0.235, 0.18];
    let ([x, z], [w, d]) = (SINK, HOLE);
    for i in 0..4 {
        let x = -0.43 + i as f32 * 0.59;
        if i == 2 {
            b.block(Oak, [x, -0.51, 10.215], [0.578, 0.82, 0.02]);
            b.block(Metal, [x, -0.61, 10.56], [0.578, 0.62, 0.67]);
        } else {
            b.block(Oak, [x, -0.51, 10.55], [0.578, 0.82, 0.69]);
        }
        b.block(Mist, [x, 1.46, 10.67], [0.579, 1.35, 0.45]);
        pull(b, [x, -0.2, 10.205], 0.24, 0.036, false);
    }
    b.block(Metal, [0.455, -0.96, 10.57], [2.36, 0.08, 0.6]);
    // The counter, 2.39 by 0.76 m, round the sink.
    let (left, right, front, back) = (-0.735, 1.655, 10.15, 10.91);
    for [x0, x1, z0, z1] in [
        [left, right, front, z - d],
        [left, right, z + d, back],
        [left, x - w, z - d, z + d],
        [x + w, right, z - d, z + d],
    ] {
        b.block(
            Stone,
            [(x0 + x1) / 2., -0.075, (z0 + z1) / 2.],
            [x1 - x0, 0.063, z1 - z0],
        );
    }
    // Its end by the way in is in one piece.
    b.block(
        Stone,
        [left - 0.002, -0.075, (front + back) / 2.],
        [0.004, 0.063, back - front],
    );
    b.block(Stone, [0.46, 0.36, 10.861], [2.39, 0.8, 0.061]);
    b.block(Led, [0.46, 0.764, 10.51], [2.34, 0.026, 0.055]);
    basin(b, [x, -0.0435, z], HOLE);
    tap(b, [x, -0.0435, 10.765]);
    // A hob of black glass, with a ring for each pan.
    let hob = [-0.12, -0.0405, 10.5];
    b.block(Bezel, hob, [0.56, 0.006, 0.48]);
    for [dx, dz, r] in [
        [-0.14, -0.1, 0.085],
        [0.14, -0.1, 0.07],
        [-0.14, 0.11, 0.07],
        [0.14, 0.11, 0.085],
    ] {
        let at = [hob[0] + dx, -0.0372, hob[2] + dz];
        b.turned(Metal, at, &[[r + 0.003, 0.], [r, 0.]], 40);
    }
    vase(b, -0.58, -0.0435, 10.62);
    // The island: fronts with a gap between them, on a plinth.
    b.block(Metal, [0.38, -0.49, 8.21], [1.94, 0.86, 0.80]);
    b.block(Metal, [0.38, -0.96, 8.21], [1.85, 0.08, 0.72]);
    for side in [-1., 1.] {
        b.block(
            Oak,
            [0.38 + side * 0.9775, -0.49, 8.21],
            [0.015, 0.86, 0.84],
        );
        for i in -1..=1 {
            let x = 0.38 + i as f32 * 0.648;
            b.block(Oak, [x, -0.49, 8.21 + side * 0.41], [0.64, 0.86, 0.02]);
            if side > 0. {
                b.rounded(Bronze, [x, -0.17, 8.656], [0.24, 0.014, 0.014], 0.006, 0.);
                for dx in [-0.09, 0.09] {
                    b.block(Bronze, [x + dx, -0.17, 8.64], [0.01, 0.01, 0.036]);
                }
            }
        }
    }
    b.block(Stone, [0.38, -0.036, 8.05], [2.27, 0.084, 1.22]);
    for x in [-0.29, 0.96] {
        drum(b, Bronze, [x, 1.39, 8.05], 0.014, 1.);
        drum(b, Clay, [x, 1.18, 8.05], 0.199, 0.24);
        drum(b, Led, [x, 1.16, 8.05], 0.17, 0.025);
        stool(b, x, 7.01);
        // A plate with a raised rim, and a bowl on it.
        let plate = [
            [0.095, 0.],
            [0.13, 0.006],
            [0.176, 0.019],
            [0.178, 0.022],
            [0.172, 0.023],
            [0.13, 0.011],
            [0.11, 0.009],
        ];
        b.turned(Stone, [x, 0.006, 7.76], &plate, 48);
        b.disc(Stone, [x, 0.015, 7.76], 0.11, 48);
        let bowl = [
            [0.036, 0.],
            [0.04, 0.008],
            [0.068, 0.024],
            [0.084, 0.05],
            [0.087, 0.056],
            [0.082, 0.056],
            [0.064, 0.028],
            [0.036, 0.013],
        ];
        b.turned(Clay, [x, 0.015, 7.76], &bowl, 32);
        b.disc(Clay, [x, 0.028, 7.76], 0.036, 32);
    }
    vase(b, 0.35, 0.006, 8.22);
}
/// A sink let into a hole that is so far from its middle to each side: a rim on
/// the counter, walls that round into the floor, and the drain in that.
#[cfg(test)]
fn basin(b: &mut Builder, [x, y, z]: Point, [w, d]: [f32; 2]) {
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
#[cfg(test)]
fn tap(b: &mut Builder, [x, y, z]: Point) {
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
#[cfg(test)]
fn stool(b: &mut Builder, x: f32, z: f32) {
    b.turned(
        Metal,
        [x, -1., z],
        &[
            [0.236, 0.],
            [0.24, 0.006],
            [0.235, 0.015],
            [0.16, 0.026],
            [0.07, 0.037],
            [0.042, 0.055],
            [0.034, 0.09],
        ],
        48,
    );
    drum(b, Bronze, [x, -0.95, z], 0.03, 0.54);
    // A ring for the feet.
    let ring: Vec<_> = (0..=10)
        .map(|k| {
            let (s, c) = (k as f32 / 10. * TAU).sin_cos();
            [0.155 + 0.01 * c, -0.68 + 0.01 * s]
        })
        .collect();
    b.turned(Bronze, [x, 0., z], &ring, 40);
    b.block(Bronze, [x, -0.68, z], [0.31, 0.012, 0.014]);
    b.block(Bronze, [x, -0.68, z], [0.014, 0.012, 0.31]);
    // The cushion, on a plate a little smaller.
    b.turned(
        Bronze,
        [x, -0.43, z],
        &[[0.05, 0.], [0.205, 0.012], [0.212, 0.02], [0.212, 0.034]],
        48,
    );
    b.turned(
        Jade,
        [x, -0.4, z],
        &[
            [0.21, 0.],
            [0.232, 0.010],
            [0.242, 0.034],
            [0.241, 0.058],
            [0.231, 0.078],
            [0.210, 0.094],
            [0.18, 0.103],
            [0.15, 0.1065],
            [0.12, 0.107],
        ],
        48,
    );
    b.disc(Jade, [x, -0.293, z], 0.12, 48);
}
// A shallow ceiling rosette above the coffee tables. The suspended
// rings have a rolled outer lip and an opal diffuser underneath.
#[cfg(test)]
fn ceiling(b: &mut Builder) {
    let (x, z) = (-4.12, BAY);
    for (r, y, m) in [
        (1.33, 2.36, Bronze),
        (1.29, 2.35, Oak),
        (1.095, 2.34, Bronze),
        (1.06, 2.33, Chalk),
    ] {
        drum(b, m, [x, y, z], r, 0.012);
    }
    for (r, y) in [(0.94, 2.14), (0.68, 2.03)] {
        for i in 0..4 {
            let (s, c) = (i as f32 * FRAC_PI_2 + 0.54).sin_cos();
            b.block(
                Bronze,
                [x + r * c, (2.35 + y) / 2., z + r * s],
                [0.013, 2.35 - y, 0.013],
            );
        }
        for (m, inner, outer, h) in [
            (Bronze, r - 0.052, r + 0.052, 0.),
            (Led, r - 0.032, r + 0.032, -0.005),
        ] {
            b.grid(m, [96, 1], |i, j| {
                let (s, c) = (TAU * i as f32 / 96.).sin_cos();
                let d = if j == 0 { inner } else { outer };
                ([x + d * c, y + h, z + d * s], [0., -1., 0.], 1.)
            });
        }
        for side in [-1., 1.] {
            b.grid(Bronze, [96, 1], |i, j| {
                let (s, c) = (TAU * i as f32 / 96.).sin_cos();
                let d = r + side * 0.052;
                (
                    [x + d * c, y + 0.067 * j as f32, z + d * s],
                    [c * side, 0., s * side],
                    1.,
                )
            });
        }
    }
    // Stepped surround for the ceiling mount, with a pair of bronze shadow lines.
    for (m, w, d, y) in [
        (Oak, 3.42, 2.26, 2.357),
        (Bronze, 3.26, 2.13, 2.329),
        (Oak, 3.21, 2.08, 2.312),
        (Bronze, 3.03, 1.93, 2.299),
        (Metal, 2.99, 1.89, 2.285),
    ] {
        b.block(m, [BED, y, 9.32], [w, 0.03, d]);
    }
}

#[cfg(test)]
fn remote(b: &mut Builder) {
    let (x, y, z) = (-4.61, -0.444, 7.21);
    b.rounded(Metal, [x, y + 0.018, z], [0.197, 0.036, 0.068], 0.016, 0.);
    drum(b, Bronze, [x - 0.045, y + 0.036, z], 0.023, 0.004);
    drum(b, Bezel, [x - 0.045, y + 0.04, z], 0.017, 0.002);
    for i in 0..3 {
        b.rounded(
            Mist,
            [x + 0.007 + i as f32 * 0.024, y + 0.038, z],
            [0.012, 0.006, 0.037],
            0.002,
            0.,
        );
    }
    // Glazed coffee cup, with a loop on the side toward the sofa.
    b.grid(Clay, [24, 10], |i, j| {
        let (s, c) = (i as f32 / 24. * TAU).sin_cos();
        let (u, v) = (j as f32 / 10. * TAU).sin_cos();
        let r = 0.051 + 0.012 * v;
        (
            [-4.55 + r * c, -0.473 + r * s, 6.53 + 0.012 * u],
            [v * c, v * s, u],
            1.,
        )
    });
}

#[cfg(test)]
fn media_wall(b: &mut Builder) {
    // Fluted panels with brass reveals around the walnut center slab.
    for side in [-1., 1.] {
        for i in 0..6 {
            let z = BAY + side * (1.69 + i as f32 * 0.079);
            b.rounded(Oak, [-6.745, 0.62, z], [0.078, 3.06, 0.066], 0.028, 0.);
        }
        for offset in [1.64, 2.13] {
            b.block(
                Bronze,
                [-6.698, 0.62, BAY + side * offset],
                [0.026, 3.1, 0.023],
            );
        }
        let z = BAY + side * 1.895;
        b.block(Metal, [-6.67, 0.8, z], [0.079, 1.19, 0.132]);
        for dz in [-0.067, 0., 0.067] {
            let h = if dz == 0. { 0.94 } else { 0.66 };
            b.rounded(Led, [-6.593, 0.8, z + dz], [0.068, h, 0.057], 0.024, 0.);
            for s in [-1., 1.] {
                b.block(
                    Bronze,
                    [-6.59, 0.8 + s * h * 0.5, z + dz],
                    [0.076, 0.045, 0.058],
                );
            }
        }
        for y in [0.65, 0.95] {
            b.block(Bronze, [-6.55, y, z], [0.025, 0.028, 0.236]);
        }
    }
    for y in [-0.395, 1.575] {
        b.block(Bronze, [-6.755, y, BAY], [0.033, 0.022, 3.25]);
    }
    // Floating console with underlighting and inset pulls.
    b.block(Led, [-6.39, -0.878, BAY], [0.022, 0.019, 4.04]);
    for i in -2..=2 {
        b.block(
            Bronze,
            [-6.201, -0.62, BAY + i as f32 * 0.85],
            [0.035, 0.014, 0.213],
        );
    }
}
#[test]
fn pillows_lie_on_each_other_and_not_in_each_other() {
    let all = pillows(&super::plan());
    assert_eq!(all.len(), 11);
    for (i, a) in all.iter().enumerate() {
        for p in a.sides.iter().flatten() {
            assert!(p[1] > -0.4 && p[2] < 10.52, "{i} is in the bed at {p:?}");
            for (k, b) in all[..i].iter().enumerate() {
                let deep = b.depth(*p).map(|d| d[0].min(d[1]));
                assert!(deep.is_none(), "{i} is {deep:?} into {k} at {p:?}")
            }
        }
    }
}
