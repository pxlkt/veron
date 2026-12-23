//! The Marquee. Metres from the viewer's eyes, looking down -Z.
use super::*;
#[cfg(test)]
use std::f32::consts::{PI, TAU};

/// Just before the masking, inside the brass and the curtains.
const SCREEN: Screen = Screen {
    center: [0., 0.38, -4.1],
    half: [3.35, 3.35 * 9. / 16.],
    angles: [0.; 3],
};
const ROWS: usize = 8;
const COLUMNS: usize = 12;
/// The seat at the origin: row C, seat 7.
const HOME: [usize; 2] = [2, 6];
/// How high the eyes are above the floor of a row: over the chairs in front,
/// with room for someone who has sunk a little into theirs.
const EYES: f32 = 1.5;
/// How steeply the floor rises before the home row and behind it. From the
/// last row the whole picture still clears the chairs.
const RAKE: [f32; 2] = [0.41, 0.3];
/// The middle of the side walls and of the rear one, and how thick all are.
const SIDE: f32 = 5.24;
const REAR: f32 = 6.3;
const THICK: f32 = 0.1;
/// Pilasters stand on the side walls at both edges of every bay.
const PILASTER: [f32; 2] = [5.12, 0.15];
const BAY_EDGE: f32 = 0.93;
/// The masking behind the screen, and the stage in front of it: x is half
/// its width, then the middle of its depth, then the depth.
const MASKING: f32 = -4.21;
const STAGE: [f32; 3] = [5.2, -3.66, 0.88];
/// The arms of a chair reach this far to the side, its cushion this far
/// forward and its raked shell this far back.
const ARM: [f32; 2] = [0.276, 0.084];
const CUSHION: [f32; 2] = [-0.16, 0.53];
const SHELL: [f32; 2] = [0.61, 0.33];
/// The middle of the step a row stands on, from its eyes, and how deep it is.
const TREAD: [f32; 2] = [-0.15, 1.04];
/// A chair stands this far back from the eyes of whoever sits in it, which
/// leaves room for their head before its rest.
const BEHIND: f32 = 0.2;

fn bays() -> impl Iterator<Item = f32> {
    (0..5).map(|bay| bay as f32 * 2. - 2.8)
}
/// Where a row stands: its z and its floor.
fn row(row: usize) -> [f32; 2] {
    let z = (row as f32 - HOME[0] as f32) * 1.04;
    [z, RAKE[usize::from(row >= HOME[0])] * z - EYES]
}
/// Two aisles part a row's seats into three, six and three.
fn column(col: usize) -> f32 {
    let aisle = match col {
        0..=2 => -0.84,
        9.. => 0.84,
        _ => 0.,
    };
    (col as f32 - HOME[1] as f32) * 0.64 + aisle
}
pub(super) fn plan() -> Plan {
    let seats = (0..ROWS * COLUMNS)
        .map(|i| {
            let (r, col) = (i / COLUMNS, i % COLUMNS);
            let ([z, floor], x) = (row(r), column(col));
            Seat {
                part: 0,
                row: (b'A' + r as u8) as char,
                number: col as u8 + 1,
                eye: [x, floor + EYES, z],
                yaw: 0.,
                rest: Rest {
                    cushion: 0.86,
                    back: 0.13,
                    lean: 0.09,
                    front: 0.22,
                    feet: EYES,
                    lying: false,
                    arms: Some(Arms {
                        apart: ARM[0] - ARM[1] / 2.,
                        wide: ARM[1],
                        top: 0.735,
                        front: 0.22,
                    }),
                },
                shape: footprint().map(|[a, b]| [x + a, z + BEHIND + b]).collect(),
            }
        })
        .collect();
    // Down the right wall from the masking, round each pilaster, along the
    // rear and back up the left.
    let (wall, edge) = (SIDE - THICK / 2., PILASTER[0] - PILASTER[1] / 2.);
    let (front, rear) = (MASKING + THICK / 2., REAR - THICK / 2.);
    let mut right = vec![[wall, front]];
    for z in bays().flat_map(|z| [z - BAY_EDGE, z + BAY_EDGE]) {
        let [a, b] = [z - PILASTER[1] / 2., z + PILASTER[1] / 2.];
        match right.last_mut() {
            // Two bays meet in one pilaster.
            Some(last) if last[1] >= a - 0.01 => {
                right.pop();
                right.pop();
                right.extend([[edge, b], [wall, b]])
            }
            _ => right.extend([[wall, a], [edge, a], [edge, b], [wall, b]]),
        }
    }
    right.push([wall, rear]);
    let left: Vec<_> = right.iter().rev().map(|&[x, z]| [-x, z]).collect();
    let [half, middle, depth] = STAGE;
    let (back, lip) = (middle - depth / 2., middle + depth / 2.);
    Plan {
        outline: [right, left].concat(),
        inside: vec![],
        parts: vec![Part {
            label: None,
            screen: SCREEN,
            copies: vec![],
            stage: vec![[-half, back], [half, back], [half, lip], [-half, lip]],
            across: SCREEN.across(),
            area: ALL,
            chart: None,
        }],
        seats,
        home: HOME[0] * COLUMNS + HOME[1],
        ground: ground(),
    }
}
/// The aisles, the way along each row, and the floor before the stage.
fn ground() -> Ground {
    // The rail along the walls stands out from them.
    let wall = SIDE - 0.27;
    let lip = STAGE[1] + STAGE[2] / 2.;
    let mut walls = vec![
        [[-9., -9.], [9., lip]],
        [[-9., -9.], [-wall, 9.]],
        [[wall, -9.], [9., 9.]],
        [[-9., REAR - 0.4], [9., 9.]],
    ];
    let mut floors = vec![Floor::new([[-9., -9.], [9., 9.]], -2.4).of(Tread::Carpet)];
    for r in 0..ROWS {
        let [z, floor] = row(r);
        floors.push(
            Floor::new([[-9., z + TREAD[0] - TREAD[1] / 2.], [9., 9.]], floor).of(Tread::Carpet),
        );
        // The legs of whoever goes past a chair go a little under it.
        for [from, to] in [[0, 2], [3, 8], [9, 11]] {
            let arm = ARM[0] + ARM[1] / 2.;
            walls.push([
                [column(from) - arm, z - 0.05],
                [column(to) + arm, z + BEHIND + SHELL[1] - 0.05],
            ])
        }
    }
    Ground {
        floors,
        walls,
        water: None,
        pool: None,
    }
}
/// A chair from above: arms at its sides and a rounded shell behind.
fn footprint() -> impl Iterator<Item = [f32; 2]> {
    let arm = ARM[0] + ARM[1] / 2.;
    let front = CUSHION[0] - CUSHION[1] / 2.;
    let [shell, back] = [SHELL[0] / 2., SHELL[1]];
    let half = [
        [arm - 0.03, front],
        [arm, front + 0.03],
        [arm, 0.09],
        [shell, 0.14],
        [shell, back - 0.09],
        [shell - 0.03, back - 0.03],
        [shell - 0.09, back],
    ];
    let other = half.map(|[x, z]| [-x, z]);
    half.into_iter().chain(other.into_iter().rev())
}
#[cfg(test)]
pub(super) fn build(b: &mut Builder, plan: &Plan) {
    seating(b, plan);
    stage(b);
    walls(b);
    booth(b);
    ceiling(b);
}
#[cfg(test)]
fn seating(b: &mut Builder, plan: &Plan) {
    for seat in &plan.seats {
        let start = b.indices.len() as u32;
        let [x, y, z] = seat.eye;
        chair(b, x, y - EYES, z + BEHIND);
        b.chairs.push(start..b.indices.len() as u32)
    }
    for [z, floor] in (0..ROWS).map(row) {
        b.block(
            Carpet,
            [0., floor - 0.25, z + TREAD[0]],
            [10.4, 0.5, TREAD[1]],
        );
        for side in [-1., 1.] {
            let x = side * 2.34 - 0.32;
            b.block(Brass, [x, floor - 0.025, z - 0.675], [0.75, 0.05, 0.02]);
            b.block(Lamp, [x, floor - 0.035, z - 0.69], [0.52, 0.016, 0.012]);
            for edge in [-0.38, 0.38] {
                b.block(
                    Cove,
                    [x + edge, floor + 0.007, z - 0.52],
                    [0.028, 0.008, 0.2],
                );
                b.block(
                    Brass,
                    [x + edge, floor + 0.002, z - 0.15],
                    [0.012, 0.005, 1.03],
                );
            }
        }
    }
    b.block(Carpet, [0., -2.5, 1.05], [10.5, 0.2, 10.7]);
    b.block(Carpet, [0., -0.07, 6.], [10.5, 0.3, 0.87]);
}
#[cfg(test)]
fn stage(b: &mut Builder) {
    b.block(Black, [0., 0.35, MASKING], [10.5, 6., THICK]);
    // Scalloped velvet swags with a pair of sewn gold hems.
    for panel in -2..=2 {
        for (material, offset, height) in [
            (Curtain, 0., 0.86),
            (Brass, 0.006, 0.023),
            (Brass, 0.048, 0.009),
        ] {
            b.grid(material, [160, 6], |i, j| {
                let t = i as f32 / 160.;
                let wave = (t * PI).sin();
                let fold = t * TAU * 10.;
                let h = offset + height * j as f32 / 6.;
                (
                    [
                        (panel as f32 + t - 0.5) * 1.95,
                        2.68 - 0.29 * wave + h,
                        -3.39 + 0.055 * fold.cos() + 0.04 * wave + offset * 0.3,
                    ],
                    [1.85 * fold.sin(), -0.22, 1.],
                    0.78 + 0.22 * fold.cos(),
                )
            });
        }
    }
    // Stepped brass reveals around the stage, with a recessed footlight.
    for i in 0..3 {
        let f = i as f32;
        let x = 3.57 + 0.12 * f;
        let z = -4.05 + f * 0.08;
        b.block(Brass, [0., 2.47 + 0.1 * f, z], [2. * x, 0.035, 0.045]);
        for s in [-1., 1.] {
            b.block(Brass, [s * x, 0.23, z], [0.035, 4.5 + 0.2 * f, 0.045]);
        }
    }
    let [half, middle, depth] = STAGE;
    b.block(Panel, [0., -2.12, middle], [2. * half, 0.82, depth]);
    b.block(Cove, [0., -1.755, -3.21], [9.9, 0.02, 0.02]);
    b.block(Brass, [0., -1.71, -3.21], [10., 0.018, 0.04]);
    for side in [-1., 1.] {
        b.grid(Curtain, [144, 12], |i, j| {
            let h = j as f32 / 12.;
            let t = i as f32 / 144.;
            let a = t * TAU * 12. + h * 0.7;
            let x = 3.16 + 2.15 * t + 0.32 * (1. - t) * ((h * PI).sin() + 0.1);
            (
                [
                    side * x,
                    h * 4.98 - 1.73,
                    -3.66 + 0.105 * a.cos() - 0.34 * t,
                ],
                [side * (3.6 * a.sin() + 0.16), 0., 1.],
                0.74 + 0.26 * a.cos(),
            )
        });
        // Gilded ropes gathering the curtain, round its edge from behind, and
        // a tassel that hangs from them.
        for k in 0..2 {
            let rope: Vec<_> = (0..=32)
                .map(|i| {
                    let t = i as f32 / 32.;
                    let edge = (1. - t * 9.).max(0.);
                    let at = [
                        side * (3.47 + t * 1.71),
                        0.40 - 0.30 * (t * PI).sin() + k as f32 * 0.036,
                        -3.47 - t * 0.27 - 0.16 * edge * edge,
                    ];
                    (at, 0.017)
                })
                .collect();
            b.tube(Brass, [0., 0., 1.], &rope, 8);
        }
        let tassel = [
            [0.042, 0.],
            [0.040, 0.10],
            [0.030, 0.20],
            [0.016, 0.235],
            [0.026, 0.25],
            [0.034, 0.275],
            [0.026, 0.30],
            [0.010, 0.315],
            [0.006, 0.36],
        ]
        .map(|[r, h]| ([side * 3.62, h - 0.02, -3.445], r));
        b.tube(Brass, [0., 0., -1.], &tassel, 16);
    }
}
#[cfg(test)]
fn walls(b: &mut Builder) {
    b.block(Panel, [0., 0.35, REAR], [10.5, 6., THICK]);
    for side in [-1., 1.] {
        b.block(Panel, [side * SIDE, 0.35, 1.], [THICK, 6., 10.6]);
        for z in bays() {
            for edge in [-BAY_EDGE, BAY_EDGE] {
                let [x, wide] = PILASTER;
                b.block(Panel, [x * side, 0.3, z + edge], [wide, 5.9, wide]);
                b.block(Brass, [5.035 * side, 0.3, z + edge], [0.02, 5.9, 0.016]);
            }
            for k in -3..=3 {
                b.block(
                    Fluting,
                    [5.172 * side, 0.3, z + k as f32 * 0.21],
                    [0.06, 5.9, 0.035],
                );
            }
            let y = 1.08 + 0.2 * z;
            b.block(Brass, [side * 5.04, y, z], [0.25, 0.92, 0.18]);
            for i in -1..=1 {
                b.block(
                    Lamp,
                    [side * 4.9, y, z + 0.11 * i as f32],
                    [0.1, if i == 0 { 0.7 } else { 0.46 }, 0.086],
                );
            }
            for h in [-0.13, 0.13] {
                b.block(Brass, [side * 4.83, y + h, z], [0.06, 0.038, 0.36]);
            }
        }
        for h in [0.15, 0.21, 2.48, 2.54] {
            b.block(Brass, [side * 5.014, h, 1.], [0.055, 0.019, 10.3]);
        }
        // Rear acoustic panels and projection booth.
        for i in 0..9 {
            let x = side * (0.42 + i as f32 * 0.55);
            b.block(Velvet, [x, 1.36, 6.15], [0.51, 3.2, 0.16]);
            b.block(Brass, [x, 1.36, 6.06], [0.014, 3.2, 0.02]);
        }
    }
}
#[cfg(test)]
fn booth(b: &mut Builder) {
    // Gilded sunburst over the booth, repeated in the ceiling rose.
    for k in -18..=18 {
        let angle = k as f32 * PI / 37.;
        let r = if k % 3 == 0 { 1.7 } else { 1.39 };
        b.grid(if k % 3 == 0 { Cove } else { Brass }, [1, 1], |i, j| {
            let a = angle + (i as f32 - 0.5) * 0.027;
            let f = if j == 0 { 0.4 } else { r };
            (
                [a.sin() * f * 1.95, 1.58 + a.cos() * f * 0.86, 6.],
                [0., 0., -1.],
                1.,
            )
        });
    }
    for r in [0.68, 0.78, 1.24, 1.3] {
        b.grid(Brass, [80, 1], |i, j| {
            let a = PI * (i as f32 / 80. - 0.5);
            let f = r + j as f32 * 0.022;
            (
                [a.sin() * f * 1.95, 1.58 + a.cos() * f * 0.86, 5.99],
                [0., 0., -1.],
                1.,
            )
        });
    }
    b.block(Brass, [0., 1.94, 6.02], [2.5, 0.55, 0.08]);
    b.block(Black, [0., 1.94, 5.96], [2.46, 0.51, 0.08]);
    for x in [-0.8, 0., 0.8] {
        for (mat, r, z) in [
            (Brass, 0.145, 5.91),
            (Black, 0.127, 5.90),
            (Lens, 0.08, 5.89),
        ] {
            b.grid(mat, [24, 1], |i, j| {
                let a = TAU * i as f32 / 24.;
                let f = j as f32 * r;
                ([x + f * a.sin(), 1.94 + f * a.cos(), z], [0., 0., -1.], 1.)
            });
        }
    }
    for x in [-1.75, 1.75] {
        for k in -2..=2 {
            b.block(
                Cove,
                [x + k as f32 * 0.067, 1.83, 5.95],
                [0.035, 0.54 - 0.15 * (k as f32).abs(), 0.025],
            );
        }
    }
}
#[cfg(test)]
fn ceiling(b: &mut Builder) {
    b.block(Plaster, [0., 3.28, 1.], [10.6, 0.12, 10.8]);
    for (r, width, mat) in [
        (0., 0.38, Brass),
        (0.38, 0.06, Lamp),
        (0.49, 0.024, Brass),
        (0.6, 0.018, Cove),
        (1.51, 0.02, Brass),
        (1.58, 0.014, Brass),
        (2.6, 0.025, Brass),
        (2.7, 0.014, Cove),
    ] {
        b.grid(mat, [144, 1], |i, j| {
            let a = TAU * i as f32 / 144.;
            let f = r + j as f32 * width;
            ([f * a.cos(), 3.17, 1. + f * a.sin()], [0., -1., 0.], 1.)
        });
    }
    for ray in 0..48 {
        let a = TAU * ray as f32 / 48.;
        for s in [-1., 1.] {
            b.grid(if ray % 4 == 0 { Cove } else { Brass }, [1, 1], |i, j| {
                let angle = a + s * 0.058 * j as f32 + i as f32 * 0.009;
                let f = if j == 1 {
                    0.63
                } else if ray % 2 == 0 {
                    2.56
                } else {
                    1.47
                };
                (
                    [f * angle.cos(), 3.19, 1. + f * angle.sin()],
                    [0., -1., 0.],
                    1.,
                )
            });
        }
    }
    for i in 0..3 {
        let r = 4.95 - i as f32 * 0.38;
        let y = 2.86 + i as f32 * 0.12;
        for side in [-1., 1.] {
            b.block(Panel, [side * r, y, 1.], [0.42, 0.18, 2. * r + 0.42]);
            b.block(Panel, [0., y, 1. + side * r], [2. * r, 0.18, 0.42]);
            b.block(
                Cove,
                [side * (r - 0.16), y - 0.091, 1.],
                [0.028, 0.01, 2. * r - 0.32],
            );
            b.block(
                Cove,
                [0., y - 0.091, 1. + side * (r - 0.16)],
                [2. * r - 0.32, 0.01, 0.028],
            );
        }
    }
}
#[cfg(test)]
fn chair(b: &mut Builder, x: f32, y: f32, z: f32) {
    b.block(Leather, [x, y + 0.27, z - 0.12], [0.46, 0.53, 0.52]);
    b.rounded_mesh::<2>(
        Velvet,
        [x, y + 0.55, z + CUSHION[0]],
        [0.53, 0.18, CUSHION[1]],
        0.08,
        0.,
    );
    b.rounded_mesh::<2>(
        Leather,
        [x, y + 0.83, z + 0.16],
        [SHELL[0], 0.88, 0.19],
        0.09,
        0.17,
    );
    b.rounded(
        Quilt,
        [x, y + 0.86, z + 0.064],
        [0.54, 0.53, 0.18],
        0.08,
        0.17,
    );
    // A sewn edge following the rounded rear shell.
    b.grid(Piping, [36, 1], |i, j| {
        let i = i % 36;
        let a = (i / 9) as f32 * PI / 2. + (i % 9) as f32 * PI / 16.;
        let (s, c) = a.sin_cos();
        let radius = 0.067 + j as f32 * 0.004;
        let h = if i / 9 == 0 || i / 9 == 1 {
            0.19
        } else {
            -0.22
        };
        let w = if i / 9 == 0 || i / 9 == 3 {
            0.14
        } else {
            -0.14
        };
        let dy = h + s * radius;
        (
            [x + w + c * radius, y + 0.89 + dy, z + 0.267 + dy * 0.17],
            [0., -0.17, 1.],
            1.,
        )
    });
    b.rounded_mesh::<2>(
        Velvet,
        [x, y + 1.17, z + 0.045],
        [0.49, 0.2, 0.18],
        0.07,
        0.17,
    );
    for side in [-1., 1.] {
        b.rounded(
            Leather,
            [x + side * ARM[0], y + 0.69, z - 0.17],
            [ARM[1], 0.15, 0.51],
            0.04,
            0.,
        );
        let arm = x + side * ARM[0];
        // Clear of the end of the arm, which is round.
        b.block(Brass, [arm, y + 0.67, z - 0.431], [0.055, 0.018, 0.022]);
        // Cup well with polished lip.
        for (mat, r, width, h) in [(Black, 0., 0.034, 0.767), (Brass, 0.034, 0.005, 0.769)] {
            b.grid(mat, [28, 1], |i, j| {
                let a = i as f32 * TAU / 28.;
                let f = r + j as f32 * width;
                (
                    [arm + f * a.cos(), y + h, z - 0.32 + f * a.sin()],
                    [0., 1., 0.],
                    1.,
                )
            });
        }
    }
}
