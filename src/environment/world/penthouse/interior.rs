//! Both suites share the terrace, glazing, and a passage beside the island.
use super::*;
use std::f32::consts::FRAC_PI_2;

pub(super) const BACK: f32 = 11.;
const SOFA: f32 = -3.35;
const BAY: f32 = 7.15;
/// The middle of the bed.
const BED: f32 = 4.5;
const EYE: Point = [BED, -0.06, 9.93];
/// The middle of the pillows, behind the eyes of whoever lies on them.
const PILLOW: f32 = 10.08;
/// The eyes on the sofa are this far before its middle, clear of the cushion
/// at their back.
const FORWARD: f32 = 0.48;
const RISE: f32 = 2.1;
const REACH: f32 = 0.606;
fn canopy() -> Screen {
    Screen {
        // A 16 degree pillow lift. The normal passes through the middle pillow.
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
        level: false,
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
        level: true,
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
                // They lie flat, on the pillow and the duvet.
                cushion: 0.2,
                back: -0.5,
                lean: 1.48,
                front: 2.,
                feet: 0.2,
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
    let bedding = Builder::rounded_mesh::<8>;
    bedding(
        b,
        Linen,
        [BED, -0.533, 9.42],
        [2.33, 0.286, 2.46],
        0.135,
        0.,
    );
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
    for seat in plan.seats.iter().filter(|s| s.part == super::BED) {
        let start = b.indices.len() as u32;
        bedding(
            b,
            Pillow,
            [seat.eye[0], -0.327, PILLOW],
            [0.70, 0.148, 0.74],
            0.073,
            0.,
        );
        bedding(
            b,
            Mist,
            [seat.eye[0], -0.326, PILLOW],
            [0.706, 0.012, 0.748],
            0.005,
            0.,
        );
        b.chairs.push(start..b.indices.len() as u32)
    }
    // The duvet rolls over the sides, with a folded linen cuff and a throw.
    bedding(b, Linen, [BED, -0.383, 8.92], [2.42, 0.25, 1.62], 0.12, 0.);
    // Shallow baffles, rolling into the folded edge.
    b.grid(Linen, [108, 36], |i, j| {
        let x = i as f32 / 108. * 2.22 - 1.11;
        let z = j as f32 / 36. * 1.4 + 8.23;
        let a = x * TAU / 0.37;
        let c = (z - 8.23) * TAU / 0.35;
        let h = 0.007 * (1. - a.cos()) * (1. - c.cos());
        (
            [BED + x, -0.257 + h, z],
            [
                -0.119 * a.sin() * (1. - c.cos()),
                1.,
                -0.126 * c.sin() * (1. - a.cos()),
            ],
            0.9 + 5. * h,
        )
    });
    bedding(
        b,
        Cuff,
        [BED, -0.265, 9.55],
        [2.408, 0.117, 0.32],
        0.058,
        0.,
    );
    bedding(
        b,
        Throw,
        [BED, -0.245, 8.55],
        [2.46, 0.093, 0.59],
        0.045,
        0.,
    );
    for side in [-1., 1.] {
        bedding(
            b,
            Throw,
            [BED + side * 1.204, -0.431, 8.55],
            [0.072, 0.41, 0.59],
            0.035,
            0.,
        );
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
    b.block(Oak, [6.67, -0.22, 7.1], [0.48, 0.32, 2.45]);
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
#[cfg(test)]
fn vase(b: &mut Builder, x: f32, y: f32, z: f32) {
    drum(b, Clay, [x, y, z], 0.116, 0.22);
    drum(b, Clay, [x, y + 0.22, z], 0.067, 0.105);
    drum(b, Metal, [x, y + 0.325, z], 0.052, 0.002);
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
            [SOFA + 0.231, -0.36, z],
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
                vase(b, x, y - 0.18, 10.34);
            } else {
                for j in 0..8 {
                    let h = 0.22 + 0.09 * (j as f32 * 3.7 + x + y).sin();
                    b.block(
                        [Jade, Clay, Linen, Oak][j % 4],
                        [x - 0.34 + j as f32 * 0.078, y - 0.184 + h / 2., 10.34],
                        [0.073, h, 0.218],
                    );
                }
            }
        }
    }
    b.block(Metal, [-1.63, 0.29, 10.85], [1.29, 2.58, 0.146]);
    b.block(Oak, [-1.63, 0.25, 10.77], [1.18, 2.5, 0.06]);
    b.block(Bronze, [-1.18, 0.12, 10.69], [0.044, 0.68, 0.11]);
}
#[cfg(test)]
fn kitchen(b: &mut Builder) {
    for i in 0..4 {
        let x = -0.43 + i as f32 * 0.59;
        b.block(Oak, [x, -0.55, 10.55], [0.578, 0.9, 0.69]);
        b.block(Mist, [x, 1.46, 10.67], [0.579, 1.35, 0.45]);
        b.block(Bronze, [x, -0.22, 10.19], [0.29, 0.029, 0.055]);
    }
    b.block(Stone, [0.46, -0.075, 10.53], [2.39, 0.063, 0.76]);
    b.block(Stone, [0.46, 0.36, 10.861], [2.39, 0.8, 0.061]);
    b.block(Led, [0.46, 0.764, 10.51], [2.34, 0.026, 0.055]);
    b.block(Metal, [0.88, -0.039, 10.56], [0.74, 0.017, 0.46]);
    b.block(Bronze, [0.89, 0.176, 10.822], [0.044, 0.44, 0.047]);
    b.block(Bronze, [0.89, 0.39, 10.694], [0.044, 0.043, 0.29]);
    vase(b, -0.39, -0.043, 10.48);
    b.block(Oak, [0.38, -0.53, 8.21], [1.97, 0.94, 0.84]);
    b.block(Stone, [0.38, -0.036, 8.05], [2.27, 0.084, 1.22]);
    for x in [-0.29, 0.96] {
        drum(b, Bronze, [x, 1.39, 8.05], 0.014, 1.);
        drum(b, Clay, [x, 1.18, 8.05], 0.199, 0.24);
        drum(b, Led, [x, 1.16, 8.05], 0.17, 0.025);
        drum(b, Metal, [x, -1., 7.01], 0.24, 0.046);
        drum(b, Bronze, [x, -0.96, 7.01], 0.042, 0.56);
        drum(b, Jade, [x, -0.405, 7.01], 0.242, 0.112);
        drum(b, Linen, [x, 0.008, 7.76], 0.182, 0.022);
        drum(b, Mist, [x, 0.034, 7.76], 0.143, 0.009);
    }
    vase(b, 0.35, 0.007, 8.22);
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
