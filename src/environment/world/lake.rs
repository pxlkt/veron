//! Stillwater, in metres: a round cedar deck on a mountain lake, with the
//! screen standing in the water before it. Only what is near is built. The
//! mountains and the sky are drawn by direction: see valley.glsl.
use super::*;
use std::f32::consts::{FRAC_PI_2, TAU};
/// The water, as LAKE in valley.glsl.
const LAKE: f32 = -3.2;
const FLOOR: f32 = -1.12;
/// The back row sits this much higher, and looks over the front one.
const RISER: f32 = 0.62;
/// The deck is a disc round here. lake.glsl lights it from its rim.
const MIDDLE: f32 = 3.9;
const RADIUS: f32 = 6.;
/// Where the riser starts.
const TIER: f32 = 1.9;
/// 20 m wide, in the size of the largest cinemas, from their best row.
pub(super) const SCREEN: Screen = Screen {
    center: [0., 2.775, -16.],
    half: [10., 5.625],
    angles: [0.; 3],
};
/// The bowls of fire, as FIRE in lake.glsl.
const FIRE: Point = [4.2, -1.3, -3.7];
const WIDTH: f32 = 1.02;
const FOOT: f32 = -1.42;
const HEAD: f32 = 0.98;
/// What a chair's back rests against stands this far behind the eyes.
const BEHIND: f32 = 0.45;
const FRONT: [f32; 3] = [-2.1, 0., 2.1];
const BACK: [f32; 4] = [-3.15, -1.05, 1.05, 3.15];
const BACK_ROW: f32 = 3.05;
/// Each table stands by the arm of one chair, so that whoever sits in the next
/// can get up past it.
const FRONT_TABLES: [f32; 2] = [-1.31, 1.31];
const BACK_TABLES: [f32; 3] = [-2.37, 0.27, 2.37];
/// Where the plan has the screen.
const NEARER: f32 = -3.7;

pub(super) fn plan() -> Plan {
    let seat = |row, i: usize, [x, y, z]: Point| Seat {
        part: 0,
        row,
        number: i as u8 + 1,
        eye: [x, y, z],
        rest: Rest {
            cushion: 0.615,
            back: 0.37,
            lean: 0.48,
            front: 1.4,
            feet: 0.615,
            lying: true,
            arms: None,
        },
        shape: {
            let w = WIDTH / 2.;
            [[-w, FOOT], [w, FOOT], [w, HEAD], [-w, HEAD]]
                .map(|[a, b]| [x + a, z + b])
                .to_vec()
        },
    };
    let arc = |r: f32, from: f32, to: f32, n: usize| {
        (0..=n).map(move |i| {
            let (s, c) = (from + (to - from) * i as f32 / n as f32).sin_cos();
            [r * s, MIDDLE - r * c]
        })
    };
    let w = 5.2;
    let front = FRONT.iter().enumerate();
    let back = BACK.iter().enumerate();
    Plan {
        seats: front
            .map(|(i, &x)| seat('A', i, [x, 0., 0.]))
            .chain(back.map(|(i, &x)| seat('B', i, [x, RISER, BACK_ROW])))
            .collect(),
        home: 1,
        // The deck, open to the lake, and the screen as if it stood close by.
        outline: (arc(RADIUS, FRAC_PI_2, FRAC_PI_2 * 3., 32))
            .chain([[-w - 0.4, NEARER], [w + 0.4, NEARER]])
            .collect(),
        inside: vec![],
        parts: vec![Part {
            label: None,
            screen: SCREEN,
            level: false,
            stage: vec![
                [-w, NEARER],
                [w, NEARER],
                [w, NEARER + 0.3],
                [-w, NEARER + 0.3],
            ],
            across: [[-w, NEARER + 0.3], [w, NEARER + 0.3]],
            area: ALL,
        }],
        ground: ground(),
    }
}
/// The deck, up to its rim and its wall of slats.
fn ground() -> Ground {
    let inner = RADIUS - 0.5;
    let wide = [[-RADIUS, MIDDLE - RADIUS], [RADIUS, MIDDLE + RADIUS]];
    let mut floors = vec![
        (wide, FLOOR),
        ([[-RADIUS, TIER], [RADIUS, MIDDLE + RADIUS]], FLOOR + RISER),
    ];
    // The riser is too high to step up but for where the steps are.
    let mut walls = vec![[[-3.7, TIER - 0.02], [3.7, TIER + 0.02]]];
    for side in [-1., 1.] {
        for (k, h) in [(0, 0.207), (1, 0.413)] {
            let (x, z) = (side * 4.35, TIER - 0.46 + 0.3 * k as f32);
            floors.push(([[x - 0.65, z - 0.15], [x + 0.65, z + 0.15]], FLOOR + h))
        }
        walls.push(if side < 0. {
            [[-9., TIER - 0.7], [-5., TIER + 0.02]]
        } else {
            [[5., TIER - 0.7], [9., TIER + 0.02]]
        });
    }
    let half = [WIDTH / 2., (HEAD - FOOT) / 2.];
    let middle = (HEAD + FOOT) / 2.;
    walls.extend(FRONT.map(|x| around([x, middle], half)));
    walls.extend(BACK.map(|x| around([x, BACK_ROW + middle], half)));
    walls.extend(FRONT_TABLES.map(|x| around([x, 0.1], [0.25; 2])));
    walls.extend(BACK_TABLES.map(|x| around([x, BACK_ROW + 0.1], [0.25; 2])));
    Ground {
        floors,
        walls,
        round: Some(([0., MIDDLE], inner)),
    }
}
fn around([x, z]: [f32; 2], [w, d]: [f32; 2]) -> Area {
    [[x - w, z - d], [x + w, z + d]]
}
pub(super) fn build(b: &mut Builder, plan: &Plan) {
    for seat in &plan.seats {
        let start = b.indices.len() as u32;
        chaise(b, seat.eye);
        b.chairs.push(start..b.indices.len() as u32)
    }
    deck(b);
    windbreak(b);
    for side in [-1., 1.] {
        fire(b, side);
    }
    for x in FRONT_TABLES {
        table(b, x, FLOOR, 0.1)
    }
    for x in BACK_TABLES {
        table(b, x, FLOOR + RISER, BACK_ROW + 0.1)
    }
    jetty(b);
    monolith(b);
    // The lake, finer where it is near, then the far end of the world.
    ring(
        b,
        Water,
        [0., LAKE, 0.],
        &[0.01, 9., 24., 70., 300., 2000., 16000.],
        64,
    );
    b.block(SkyDome, [0.; 3], [40000.; 3]);
}
/// Flat rings round a point, facing up.
fn ring(b: &mut Builder, m: Material, [x, y, z]: Point, radii: &[f32], cols: usize) {
    b.grid(m, [cols, radii.len() - 1], |i, j| {
        let (s, c) = (i as f32 * TAU / cols as f32).sin_cos();
        ([x + radii[j] * s, y, z - radii[j] * c], [0., 1., 0.], 1.)
    });
}
/// A surface of revolution: radius, height and shade of each of its edges, up
/// its outside and then in over its top.
fn turned(b: &mut Builder, m: Material, [x, y, z]: Point, edges: &[[f32; 3]], cols: usize) {
    for pair in edges.windows(2) {
        let [[r0, y0, a0], [r1, y1, a1]] = [pair[0], pair[1]];
        let (dr, dy) = (r1 - r0, y1 - y0);
        let len = dr.hypot(dy).max(1e-6);
        b.grid(m, [cols, 1], |i, j| {
            let (s, c) = (i as f32 * TAU / cols as f32).sin_cos();
            let (r, h, ao) = if j == 0 { (r0, y0, a0) } else { (r1, y1, a1) };
            (
                [x + r * s, y + h, z - r * c],
                [dy / len * s, -dr / len, -dy / len * c],
                ao,
            )
        });
    }
}
/// A low daybed: cushions on a plinth of cedar, raked for looking up.
fn chaise(b: &mut Builder, [x, eye, z]: Point) {
    let floor = eye + FLOOR;
    let at = |dy: f32, dz: f32| [x, floor + dy, z + dz];
    let length = HEAD - FOOT;
    b.rounded(
        Teak,
        at(0.19, (HEAD + FOOT) / 2.),
        [WIDTH, 0.16, length],
        0.02,
        0.,
    );
    b.block(
        Metal,
        at(0.055, (HEAD + FOOT) / 2.),
        [WIDTH - 0.2, 0.11, length - 0.2],
    );
    b.block(
        Led,
        at(0.105, (HEAD + FOOT) / 2.),
        [WIDTH - 0.17, 0.012, length - 0.17],
    );
    // Two seat cushions, a back and a rest for the head.
    for (from, to) in [(FOOT + 0.04, -0.62), (-0.61, 0.22)] {
        b.rounded_mesh::<2>(
            Linen,
            at(0.385, (from + to) / 2.),
            [WIDTH - 0.06, 0.24, to - from],
            0.07,
            0.,
        );
    }
    b.rounded_mesh::<2>(
        Linen,
        [x, floor + 0.69, z + BEHIND + 0.13],
        [WIDTH - 0.08, 0.72, 0.21],
        0.08,
        0.52,
    );
    b.rounded_mesh::<2>(
        Pillow,
        [x, floor + 0.98, z + BEHIND + 0.13],
        [0.62, 0.23, 0.15],
        0.07,
        0.52,
    );
    b.rounded_mesh::<2>(
        Pillow,
        [x - 0.25, floor + 0.60, z + 0.21],
        [0.42, 0.34, 0.14],
        0.065,
        0.55,
    );
    // A blanket over the foot, down both of its sides. It is as wide as it is
    // so that these are between two of the stripes that lake.glsl gives it.
    b.rounded_mesh::<2>(
        Throw,
        at(0.40, FOOT + 0.40),
        [WIDTH + 0.02, 0.25, 0.52],
        0.075,
        0.,
    );
}
fn table(b: &mut Builder, x: f32, floor: f32, z: f32) {
    turned(
        b,
        Metal,
        [x, floor, z],
        &[
            [0.13, 0., 0.5],
            [0.12, 0.02, 0.7],
            [0.022, 0.03, 0.7],
            [0.022, 0.40, 0.9],
        ],
        20,
    );
    turned(
        b,
        Teak,
        [x, floor + 0.40, z],
        &[
            [0.02, 0., 0.5],
            [0.23, 0., 0.5],
            [0.245, 0.02, 1.],
            [0.23, 0.04, 1.],
            [0.001, 0.04, 1.],
        ],
        32,
    );
    // A small lamp, no higher than the armrest it stands by.
    let at = [x + 0.07, floor + 0.44, z + 0.05];
    b.turned(
        Bronze,
        at,
        &[[0.046, 0.], [0.046, 0.008], [0.042, 0.013], [0.027, 0.016]],
        20,
    );
    b.turned(
        Led,
        at,
        &[[0.024, 0.014], [0.029, 0.03], [0.029, 0.072], [0.024, 0.09]],
        20,
    );
    b.turned(
        Bronze,
        at,
        &[
            [0.026, 0.085],
            [0.036, 0.085],
            [0.036, 0.09],
            [0.028, 0.101],
            [0.012, 0.107],
            [0.001, 0.108],
        ],
        20,
    );
}
fn deck(b: &mut Builder) {
    // The floor, darker beneath the seats, with a rim of bronze and a strip
    // of light tucked below it.
    let shade = |x: f32, z: f32, rows: &[(f32, f32)]| {
        let mut open = 1f32;
        for &(cx, cz) in rows {
            let d = [
                ((x - cx).abs() - WIDTH / 2.).max(0.),
                ((z - cz - (HEAD + FOOT) / 2.).abs() - (HEAD - FOOT) / 2.).max(0.),
            ];
            open *= 1. - 0.7 * (-7. * d[0].hypot(d[1])).exp()
        }
        open
    };
    let front: Vec<_> = FRONT.map(|x| (x, 0.)).to_vec();
    let back: Vec<_> = BACK.map(|x| (x, BACK_ROW)).to_vec();
    let half = |z: f32| (RADIUS * RADIUS - (z - MIDDLE).powi(2)).max(0.).sqrt();
    b.grid(Teak, [48, 24], |i, j| {
        let z = MIDDLE - RADIUS + (TIER - MIDDLE + RADIUS) * j as f32 / 24.;
        let x = half(z) * (i as f32 / 24. - 1.);
        ([x, FLOOR, z], [0., 1., 0.], shade(x, z, &front))
    });
    b.grid(Teak, [48, 40], |i, j| {
        let z = TIER + (MIDDLE + RADIUS - TIER) * j as f32 / 40.;
        let x = half(z) * (i as f32 / 24. - 1.);
        ([x, FLOOR + RISER, z], [0., 1., 0.], shade(x, z, &back))
    });
    let w = half(TIER);
    b.block(Teak, [0., FLOOR + RISER / 2., TIER], [2. * w, RISER, 0.03]);
    b.block(
        Bronze,
        [0., FLOOR + RISER, TIER - 0.02],
        [2. * w, 0.03, 0.05],
    );
    b.block(
        Led,
        [0., FLOOR + RISER - 0.035, TIER - 0.022],
        [2. * w - 0.1, 0.014, 0.02],
    );
    // Two steps up on either side.
    for side in [-1., 1.] {
        for (k, h) in [(0, 0.207), (1, 0.413)] {
            b.block(
                Teak,
                [side * 4.35, FLOOR + h / 2., TIER - 0.46 + 0.3 * k as f32],
                [1.3, h, 0.3],
            );
        }
    }
    turned(
        b,
        Bronze,
        [0., FLOOR, MIDDLE],
        &[
            [RADIUS + 0.05, -0.05, 0.9],
            [RADIUS + 0.05, 0.012, 1.],
            [RADIUS - 0.03, 0.012, 1.],
        ],
        128,
    );
    turned(
        b,
        Led,
        [0., FLOOR, MIDDLE],
        &[[RADIUS + 0.02, -0.06, 1.], [RADIUS + 0.02, -0.085, 1.]],
        128,
    );
    turned(
        b,
        Teak,
        [0., FLOOR, MIDDLE],
        &[
            [RADIUS - 2., -0.5, 0.2],
            [RADIUS, -0.42, 0.5],
            [RADIUS, -0.085, 0.9],
        ],
        128,
    );
    // Rings of steps run down into the lake.
    for (k, y) in [(0., -1.72), (1., -2.32), (2., -2.92)] {
        let r = RADIUS + 0.1 + 0.62 * k;
        turned(
            b,
            Teak,
            [0., y, MIDDLE],
            &[
                [r - 0.3, -0.11, 0.3],
                [r + 0.58, -0.11, 0.6],
                [r + 0.58, -0.03, 0.9],
                [r + 0.55, 0., 0.9],
                [r - 0.3, 0., 0.45],
            ],
            128,
        );
        turned(
            b,
            Led,
            [0., y, MIDDLE],
            &[[r + 0.52, -0.115, 1.], [r + 0.52, -0.135, 1.]],
            128,
        );
    }
    // The riser's outer wall runs round the back alone.
    let turn = ((MIDDLE - TIER) / RADIUS).acos();
    b.grid(Teak, [96, 1], |i, j| {
        let (s, c) = (turn + (TAU - 2. * turn) * i as f32 / 96.).sin_cos();
        (
            [RADIUS * s, FLOOR + RISER * j as f32, MIDDLE - RADIUS * c],
            [s, 0., -c],
            0.8,
        )
    });
    for i in 0..12 {
        let (s, c) = ((i as f32 + 0.5) * TAU / 12.).sin_cos();
        let r = RADIUS - 0.9;
        b.block(
            Metal,
            [r * s, (LAKE + FLOOR) / 2. - 0.7, MIDDLE - r * c],
            [0.22, FLOOR - LAKE + 1.2, 0.22],
        );
    }
}
/// A curved wall of slats behind the seats, open where the jetty comes in.
fn windbreak(b: &mut Builder) {
    let r = RADIUS - 0.35;
    let floor = FLOOR + RISER;
    let tall = 1.95;
    for side in [-1., 1.] {
        // Angles from straight back, toward either side.
        let (from, to) = (0.17, 1.22);
        let mut arc = |m, radius: f32, y: f32, h: f32, d: f32, ao: f32| {
            for (dr, face) in [(-d / 2., -1.), (d / 2., 1.)] {
                b.grid(m, [28, 1], |i, j| {
                    let a = side * (from + (to - from) * i as f32 / 28.);
                    let (s, c) = a.sin_cos();
                    let r = radius + dr;
                    (
                        [r * s, y + h * j as f32, MIDDLE + r * c],
                        [face * s, 0., face * c],
                        ao,
                    )
                });
            }
            for (dy, up) in [(0., -1.), (h, 1.)] {
                b.grid(m, [28, 1], |i, j| {
                    let a = side * (from + (to - from) * i as f32 / 28.);
                    let (s, c) = a.sin_cos();
                    let r = radius + d * (j as f32 - 0.5);
                    ([r * s, y + dy, MIDDLE + r * c], [0., up, 0.], ao)
                });
            }
        };
        arc(Teak, r, floor + tall, 0.05, 0.26, 1.);
        arc(Led, r - 0.05, floor + tall - 0.03, 0.018, 0.03, 1.);
        arc(Teak, r, floor, 0.09, 0.14, 0.8);
        arc(Led, r - 0.12, floor + 0.01, 0.018, 0.03, 1.);
        for i in 0..=30 {
            let a = side * (from + (to - from) * i as f32 / 30.);
            let (s, c) = a.sin_cos();
            // Slats turned a little across the arc, so the lake shows between.
            slat(b, [r * s, floor, MIDDLE + r * c], tall, a + side * 0.6);
        }
    }
}
fn slat(b: &mut Builder, [x, y, z]: Point, h: f32, turn: f32) {
    let (s, c) = turn.sin_cos();
    let half = [0.065, 0.017];
    for face in 0..4 {
        let a = face as f32 * FRAC_PI_2;
        let (fs, fc) = a.sin_cos();
        // Out along the face, and along its width.
        let (out, wide) = if face % 2 == 0 {
            (half[1], half[0])
        } else {
            (half[0], half[1])
        };
        b.grid(Slats, [1, 4], |i, j| {
            let w = wide * (2. * i as f32 - 1.);
            let (u, v) = (w * fc + out * fs, out * fc - w * fs);
            let up = j as f32 / 4.;
            (
                [x + u * c + v * s, y + h * up, z + v * c - u * s],
                [fs * c + fc * s, 0., fc * c - fs * s],
                0.62 + 0.38 * (4. * up * (1. - up)).sqrt(),
            )
        });
    }
}
fn fire(b: &mut Builder, side: f32) {
    let [x, y, z] = FIRE;
    let at = [side * x, y, z];
    turned(b, Stone, at, &[[0.10, -2.6, 0.5], [0.11, -0.42, 0.7]], 40);
    // A bowl with a round belly and a lip.
    let bowl = [
        [0.11, -0.42, 0.6],
        [0.20, -0.39, 0.6],
        [0.30, -0.32, 0.65],
        [0.38, -0.23, 0.72],
        [0.435, -0.12, 0.85],
        [0.46, -0.02, 1.],
        [0.468, 0., 1.],
        [0.458, 0.012, 1.],
        [0.438, 0.006, 0.95],
        [0.40, -0.03, 0.8],
        [0.33, -0.05, 0.6],
    ];
    b.surface(Stone, [56, bowl.len() - 1], true, |i, j| {
        let (s, c) = ((i % 56) as f32 * TAU / 56.).sin_cos();
        let [r, h, ao] = bowl[j];
        ([at[0] + r * s, y + h, z - r * c], ao)
    });
    turned(
        b,
        Led,
        at,
        &[[0.34, -0.045, 1.], [0.18, -0.02, 1.], [0.001, -0.01, 1.]],
        24,
    );
    // What the flames are seen in: lake.glsl follows each ray through it.
    turned(
        b,
        Flame,
        at,
        &[
            [0.36, 0.01, 1.],
            [0.36, 0.40, 1.],
            [0.22, 0.58, 1.],
            [0.001, 0.6, 1.],
        ],
        24,
    );
}
/// From the back of the deck to a cabin on stilts, near the shore.
fn jetty(b: &mut Builder) {
    let y = FLOOR + RISER - 0.05;
    let (from, to) = (MIDDLE + RADIUS - 0.35, 56.);
    b.grid(Teak, [2, 48], |i, j| {
        let z = from + (to - from) * j as f32 / 48.;
        ([0.8 * (i as f32 - 1.), y, z], [0., 1., 0.], 0.95)
    });
    for side in [-1., 1.] {
        b.block(
            Teak,
            [side * 0.8, y - 0.09, (from + to) / 2.],
            [0.09, 0.2, to - from],
        );
        for k in 0..12 {
            let z = 11.5 + 4. * k as f32;
            b.block(Teak, [side * 0.72, y - 1.6, z], [0.15, 3.1, 0.15]);
        }
    }
    for k in 0..5 {
        let x = if k % 2 == 0 { -0.8 } else { 0.8 };
        let z = 14. + 9. * k as f32;
        b.block(Metal, [x, y + 0.46, z], [0.05, 0.95, 0.05]);
        b.block(Metal, [x, y + 1.06, z], [0.16, 0.03, 0.16]);
        b.block(Led, [x, y + 0.96, z], [0.10, 0.17, 0.10]);
    }
    let (w, d, z) = (3.1, 3.6, 60.);
    b.block(
        Teak,
        [0., y - 0.1, z - 0.6],
        [2. * w + 2., 0.2, 2. * d + 3.],
    );
    for side in [-1., 1.] {
        for k in 0..3 {
            b.block(
                Teak,
                [side * w, y - 1.6, z - d + d * k as f32],
                [0.25, 3.1, 0.25],
            );
        }
        b.block(Slats, [side * w, y + 1.3, z], [0.16, 2.6, 2. * d]);
        b.block(Pane, [side * (w + 0.09), y + 1.35, z], [0.02, 1.1, 2.4]);
        // A steep roof, reaching over the porch.
        let (eaves, top) = ([side * (w + 0.8), y + 2.2], [0., y + 5.3]);
        for (dy, up) in [(0., -1.), (0.16, 1.)] {
            b.grid(Metal, [1, 1], |i, j| {
                let [x0, y0] = if i == 0 { eaves } else { top };
                (
                    [x0, y0 + dy, z - d - 1.6 + (2. * d + 2.2) * j as f32],
                    [up * side * 0.65, up * 0.76, 0.],
                    1.,
                )
            });
        }
        // Tall panes either side of the door, and the gable over them.
        b.block(
            Pane,
            [side * 1.75, y + 1.25, z - d + 0.04],
            [1.5, 2.1, 0.04],
        );
        for x in [0.96, 1.75, 2.54] {
            b.block(Slats, [side * x, y + 1.3, z - d], [0.11, 2.6, 0.12]);
        }
        b.grid(Pane, [1, 1], |i, j| {
            let x = if i == 0 { 0. } else { side * 2.6 };
            let top = if i == 0 { 5. } else { 2.75 };
            (
                [x, y + if j == 0 { 2.72 } else { top }, z - d + 0.03],
                [0., 0., -1.],
                1.,
            )
        });
    }
    b.block(Slats, [0., y + 1.3, z - d + 0.02], [1.8, 2.6, 0.1]);
    b.block(Slats, [0., y + 2.66, z - d], [2. * w, 0.14, 0.14]);
    b.block(Slats, [0., y + 3.9, z - d], [0.12, 2.5, 0.12]);
    b.block(Slats, [0., y + 1.9, z + d], [2. * w, 3.8, 0.16]);
}
/// A slab of black glass, as thin as it can look at its size.
fn monolith(b: &mut Builder) {
    let [_, y, z] = SCREEN.center;
    let [w, h] = SCREEN.half;
    b.block(
        Bezel,
        [0., y, z - 0.19],
        [2. * w + 0.22, 2. * h + 0.22, 0.34],
    );
    b.block(Bezel, [0., LAKE - 0.4, z - 0.25], [2. * w - 1.2, 2.4, 0.24]);
}
