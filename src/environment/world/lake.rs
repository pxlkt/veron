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
/// What a chair's back rests against stands this far behind the eyes, and how
/// far back it leans for each meter up.
const BEHIND: f32 = 0.45;
const RAKE: f32 = 0.52;
const FRONT: [f32; 3] = [-2.1, 0., 2.1];
const BACK: [f32; 4] = [-3.15, -1.05, 1.05, 3.15];
const BACK_ROW: f32 = 3.05;
/// Each table stands by the arm of one chair, so that whoever sits in the next
/// can get up past it.
const FRONT_TABLES: [f32; 2] = [-1.31, 1.31];
const BACK_TABLES: [f32; 3] = [-2.37, 0.27, 2.37];
/// The rings of steps down to the lake: where the middle of each is, how high
/// they are, and how wide.
const RINGS: [(f32, f32); 3] = [(6.24, -1.72), (6.86, -2.32), (7.48, -2.92)];
const RING: f32 = 0.88;
/// From the back of the deck, as far as the porch.
const JETTY: [f32; 2] = [MIDDLE + RADIUS - 0.35, 56.];
/// Angles from straight back, toward either side.
const WINDBREAK: [f32; 2] = [0.17, 1.22];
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
/// The deck and the rings of steps round it, and the jetty. Whoever leaves them
/// falls into the lake.
fn ground() -> Ground {
    let round = |r: f32, height| Floor {
        round: Some(([0., MIDDLE], r)),
        ..Floor::new([[-r, MIDDLE - r], [r, MIDDLE + r]], height)
    };
    let mut floors: Vec<_> = (RINGS.iter().rev())
        .map(|&(r, y)| round(r + RING / 2., y))
        .collect();
    floors.push(round(RADIUS + 0.05, FLOOR));
    let mut back = round(RADIUS + 0.05, FLOOR + RISER);
    back.area[0][1] = TIER;
    floors.push(back);
    let [from, to] = JETTY;
    floors.push(Floor::new(
        [[-0.85, from], [0.85, to]],
        FLOOR + RISER - 0.05,
    ));
    // The riser is too high to step up but for where the steps are.
    let mut walls = vec![[[-3.7, TIER - 0.02], [3.7, TIER + 0.02]]];
    for side in [-1., 1.] {
        for (k, h) in [(0, 0.207), (1, 0.413)] {
            let (x, z) = (side * 4.35, TIER - 0.46 + 0.3 * k as f32);
            floors.push(Floor::new(
                [[x - 0.65, z - 0.15], [x + 0.65, z + 0.15]],
                FLOOR + h,
            ))
        }
        walls.push(if side < 0. {
            [[-RADIUS, TIER - 0.7], [-5., TIER + 0.02]]
        } else {
            [[5., TIER - 0.7], [RADIUS, TIER + 0.02]]
        });
        // The slats behind the seats, which leave the jetty open.
        for i in 0..=20 {
            let [from, to] = WINDBREAK;
            let (s, c) = (side * (from + (to + 0.02 - from) * i as f32 / 20.)).sin_cos();
            let r = RADIUS - 0.35;
            walls.push(around([r * s, MIDDLE + r * c], [0.08; 2]))
        }
        walls.push(around([side * FIRE[0], FIRE[2]], [0.36; 2]));
        for z in posts() {
            walls.push(around([side * 0.9, z], [0.08; 2]))
        }
    }
    let half = [WIDTH / 2., (HEAD - FOOT) / 2.];
    let middle = (HEAD + FOOT) / 2.;
    walls.extend(FRONT.map(|x| around([x, middle], half)));
    walls.extend(BACK.map(|x| around([x, BACK_ROW + middle], half)));
    walls.extend(FRONT_TABLES.map(|x| around([x, 0.1], [0.25; 2])));
    walls.extend(BACK_TABLES.map(|x| around([x, BACK_ROW + 0.1], [0.25; 2])));
    walls.extend(lanterns().map(|[x, z]| around([x, z], [0.06; 2])));
    Ground {
        floors,
        walls,
        water: Some(LAKE),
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
    left(
        b,
        [BACK_TABLES[1] - 0.09, FLOOR + RISER + 0.44, BACK_ROW + 0.04],
        true,
    );
    left(b, [FRONT_TABLES[1] - 0.08, FLOOR + 0.44, 0.06], false);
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
/// A low daybed: cushions on a frame of cedar, raked for looking up.
fn chaise(b: &mut Builder, [x, eye, z]: Point) {
    let floor = eye + FLOOR;
    let at = |dx: f32, dy: f32, dz: f32| [x + dx, floor + dy, z + dz];
    let (length, mid) = (HEAD - FOOT, (HEAD + FOOT) / 2.);
    b.block(Metal, at(0., 0.055, mid), [WIDTH - 0.2, 0.11, length - 0.2]);
    b.block(
        Led,
        at(0., 0.105, mid),
        [WIDTH - 0.17, 0.012, length - 0.17],
    );
    // Rails all round, and slats across them, which show behind the back.
    b.block(
        Metal,
        at(0., 0.17, mid),
        [WIDTH - 0.17, 0.11, length - 0.13],
    );
    for side in [-1., 1.] {
        b.rounded(
            Beam,
            at(side * (WIDTH / 2. - 0.045), 0.19, mid),
            [0.09, 0.16, length],
            0.016,
            0.,
        );
        let end = mid + side * (length / 2. - 0.04);
        b.rounded(
            Plank,
            at(0., 0.186, end),
            [WIDTH - 0.17, 0.148, 0.07],
            0.012,
            0.,
        );
        b.tube(
            Bronze,
            [1., 0., 0.],
            &[
                (at(side * 0.32, 0.70, BEHIND + 0.285), 0.011),
                (at(side * 0.32, 0.25, BEHIND + 0.41), 0.011),
            ],
            10,
        );
    }
    for k in 0..7 {
        b.block(
            Plank,
            at(0., 0.243, 0.302 + 0.092 * k as f32),
            [WIDTH - 0.175, 0.032, 0.08],
        );
    }
    // Two seat cushions and a back, each with a cord along its edge.
    let (soft, wide) = (0.07, WIDTH - 0.06);
    let seam = soft * (1. - std::f32::consts::FRAC_1_SQRT_2);
    for (from, to) in [(FOOT + 0.04, -0.62), (-0.61, 0.22)] {
        let middle = (from + to) / 2.;
        b.rounded_mesh::<3>(
            Linen,
            at(0., 0.385, middle),
            [wide, 0.24, to - from],
            soft,
            0.,
        );
        cord(
            b,
            at(0., 0.505 - seam, middle),
            [[1., 0., 0.], [0., 0., 1.]],
            [wide / 2. - seam, (to - from) / 2. - seam],
        );
    }
    let back = [wide - 0.02, 0.72, 0.21];
    b.rounded_mesh::<3>(Linen, at(0., 0.69, BEHIND + 0.13), back, 0.08, RAKE);
    cord(
        b,
        at(0., 0.69, BEHIND + 0.13 - back[2] / 2. + 0.0234),
        [[1., 0., 0.], [0., 1., RAKE]],
        [back[0] / 2. - 0.0234, back[1] / 2. - 0.0234],
    );
    b.rounded(
        Slats,
        at(0., 0.65, BEHIND + 0.13 + 0.12),
        [WIDTH - 0.14, 0.72, 0.032],
        0.012,
        RAKE,
    );
    let lean = FRAC_PI_2 - RAKE.atan();
    b.pillow(
        Pillow,
        at(0., 0.975, BEHIND + 0.118),
        [0.62, 0.27],
        [0.072, 0.05],
        [lean, 0.],
    );
    b.pillow(
        Pillow,
        at(-0.23, 0.672, 0.365),
        [0.42, 0.4],
        [0.078, 0.06],
        [lean - 0.06, 0.16],
    );
    blanket(b, at(0., 0.505, FOOT + 0.14));
}
/// A cord round a cushion, as far from its middle as `half` says along each of
/// two ways square to each other.
fn cord(b: &mut Builder, middle: Point, [u, v]: [Point; 2], half: [f32; 2]) {
    const ROUND: f32 = 0.055;
    let side = crate::geom::cross(u, v);
    let long = crate::geom::dot(side, side).sqrt();
    let mut path = vec![];
    for k in 0..=24 {
        // Six places round each corner, from the middle of one side.
        let (corner, step) = ((k % 24) / 6, (k % 24) % 6);
        let turn = (corner as f32 + step as f32 / 5.) * FRAC_PI_2;
        let (s, c) = turn.sin_cos();
        let sign = [[1., 1.], [-1., 1.], [-1., -1.], [1., -1.]][corner];
        let [p, q] = [0, 1].map(|i| sign[i] * (half[i] - ROUND) + ROUND * [c, s][i]);
        path.push((
            std::array::from_fn(|i| middle[i] + u[i] * p + v[i] * q),
            0.0055,
        ))
    }
    b.tube(Linen, side.map(|v| v / long), &path, 6)
}
/// A blanket over the foot of a chaise, down both of its sides. `at` is the
/// middle of the cushion's top, where the blanket ends.
fn blanket(b: &mut Builder, [x, y, z]: Point) {
    const LONG: f32 = 0.54;
    const ROLL: f32 = 0.066;
    let half = WIDTH / 2. - 0.022;
    // Across it from hem to hem, how far along that is, and how it bulges.
    let mut across = vec![];
    for i in 0..=5 {
        across.push((0., i as f32 / 5.))
    }
    for i in 1..=5 {
        across.push((i as f32 / 5. * FRAC_PI_2, 1.))
    }
    let turns = across.len();
    let cols = 2 * turns + 13;
    b.surface(Throw, [cols, 18], false, |i, j| {
        // Its ends are as thick as it is.
        let (along, over) = match j {
            0 => (0., -0.012),
            1 => (0., -0.003),
            17 => (LONG, -0.003),
            18 => (LONG, -0.012),
            _ => (0.004 + (LONG - 0.008) * (j - 2) as f32 / 14., 0.),
        };
        let fold = (along * 23. + x).sin() * 0.6 + (along * 41. + 2. * x).sin() * 0.4;
        let over = over + 0.009;
        let side = if i <= cols / 2 { -1. } else { 1. };
        let k = i.min(cols - i);
        let at = if k < turns {
            let (turn, down) = across[k];
            let (s, c) = turn.sin_cos();
            let hem = (1. - down) * (0.155 + 0.012 * fold);
            [
                x + side * (half - ROLL + (ROLL + over + 0.006 * fold * (1. - down)) * c),
                y - ROLL + (ROLL + over) * s - hem,
                z + along,
            ]
        } else {
            let u = (k + 1 - turns) as f32 / 7.5 - 1.;
            let crease = 0.0025 * (fold + (9. * u + along * 13.).sin());
            [
                x - side * u * (half - ROLL),
                y + over + crease * (1. - u * u),
                z + along,
            ]
        };
        (at, 0.93 + 0.07 * fold)
    });
}
fn table(b: &mut Builder, x: f32, floor: f32, z: f32) {
    b.turned(
        Metal,
        [x, floor, z],
        &[
            [0.132, 0.],
            [0.134, 0.006],
            [0.128, 0.014],
            [0.06, 0.022],
            [0.032, 0.034],
            [0.022, 0.06],
            [0.022, 0.34],
            [0.03, 0.37],
            [0.075, 0.396],
            [0.075, 0.402],
        ],
        28,
    );
    b.turned(
        Plank,
        [x, floor + 0.40, z],
        &[
            [0.02, 0.],
            [0.215, 0.],
            [0.236, 0.007],
            [0.245, 0.019],
            [0.242, 0.032],
            [0.231, 0.04],
            [0.231, 0.04],
            [0.001, 0.04],
        ],
        48,
    );
    // A small lamp in a cage, no higher than the armrest it stands by.
    let at = [x + 0.07, floor + 0.44, z + 0.05];
    b.turned(
        Bronze,
        at,
        &[[0.046, 0.], [0.046, 0.008], [0.042, 0.013], [0.027, 0.016]],
        24,
    );
    b.turned(
        Led,
        at,
        &[[0.024, 0.014], [0.027, 0.03], [0.027, 0.072], [0.024, 0.09]],
        20,
    );
    for k in 0..8 {
        let (s, c) = ((k as f32 + 0.5) * TAU / 8.).sin_cos();
        let bar = [at[0] + 0.033 * s, at[1] + 0.049, at[2] + 0.033 * c];
        b.block(Bronze, bar, [0.0045, 0.076, 0.0045]);
    }
    b.turned(
        Bronze,
        at,
        &[
            [0.026, 0.085],
            [0.037, 0.085],
            [0.037, 0.09],
            [0.028, 0.101],
            [0.012, 0.107],
            [0.001, 0.108],
        ],
        24,
    );
}
/// What someone has left on a table: a mug, or a book.
fn left(b: &mut Builder, [x, y, z]: Point, mug: bool) {
    if !mug {
        b.rounded(Throw, [x, y + 0.003, z], [0.135, 0.005, 0.195], 0.002, 0.);
        b.block(Linen, [x + 0.002, y + 0.013, z], [0.127, 0.016, 0.187]);
        b.rounded(Throw, [x, y + 0.023, z], [0.135, 0.005, 0.195], 0.002, 0.);
        b.block(Throw, [x - 0.066, y + 0.013, z], [0.004, 0.02, 0.193]);
        return;
    }
    b.turned(
        Stone,
        [x, y, z],
        &[
            [0.03, 0.],
            [0.037, 0.005],
            [0.041, 0.03],
            [0.041, 0.078],
            [0.0395, 0.082],
            [0.037, 0.079],
            [0.036, 0.062],
            [0.001, 0.062],
        ],
        28,
    );
    let handle: Vec<_> = (0..=8)
        .map(|k| {
            let (s, c) = (k as f32 / 8. * std::f32::consts::PI).sin_cos();
            ([x - 0.038 - 0.026 * s, y + 0.045 + 0.022 * c, z], 0.0055)
        })
        .collect();
    b.tube(Stone, [0., 0., 1.], &handle, 8);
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
    // The riser, in three boards under a cap.
    let w = half(TIER);
    b.block(
        Metal,
        [0., FLOOR + RISER / 2., TIER + 0.012],
        [2. * w, RISER, 0.02],
    );
    for k in 0..3 {
        b.rounded(
            Plank,
            [0., FLOOR + 0.0965 + 0.193 * k as f32, TIER],
            [2. * w, 0.185, 0.03],
            0.006,
            0.,
        );
    }
    b.rounded(
        Bronze,
        [0., FLOOR + RISER, TIER - 0.02],
        [2. * w, 0.03, 0.05],
        0.008,
        0.,
    );
    b.block(
        Led,
        [0., FLOOR + RISER - 0.035, TIER - 0.022],
        [2. * w - 0.1, 0.014, 0.02],
    );
    // Two steps up on either side: boards that stand out over what holds them,
    // with a light under each.
    for side in [-1., 1.] {
        for (k, h) in [(0, 0.207), (1, 0.413)] {
            let z = TIER - 0.46 + 0.3 * k as f32;
            let x = side * 4.35;
            let depth = 0.285 + 0.3 * (1 - k) as f32;
            let body = z - 0.125 + depth / 2.;
            b.block(
                Metal,
                [x, FLOOR + (h - 0.03) / 2., body],
                [1.22, h - 0.03, depth],
            );
            b.rounded(
                Plank,
                [x, FLOOR + h - 0.108, z - 0.128],
                [1.245, 0.137, 0.022],
                0.005,
                0.,
            );
            b.block(Led, [x, FLOOR + h - 0.036, z - 0.137], [1.2, 0.01, 0.01]);
            for board in [-1., 0., 1.] {
                b.rounded(
                    Plank,
                    [x, FLOOR + h - 0.016, z + board * 0.1035],
                    [1.3, 0.032, 0.098],
                    0.009,
                    0.,
                );
            }
        }
    }
    turned(
        b,
        Bronze,
        [0., FLOOR, MIDDLE],
        &[
            [RADIUS + 0.05, -0.05, 0.9],
            [RADIUS + 0.05, 0.004, 1.],
            [RADIUS + 0.042, 0.014, 1.],
            [RADIUS - 0.022, 0.014, 1.],
            [RADIUS - 0.03, 0.002, 1.],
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
        Bent,
        [0., FLOOR, MIDDLE],
        &[
            [RADIUS - 2., -0.5, 0.2],
            [RADIUS, -0.42, 0.5],
            [RADIUS, -0.085, 0.9],
        ],
        128,
    );
    // Rings of steps run down into the lake.
    for (r, y) in RINGS {
        let r = r - RING / 2. + 0.3;
        turned(
            b,
            Bent,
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
    b.grid(Bent, [96, 1], |i, j| {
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
        log(b, [r * s, FLOOR - 0.1, MIDDLE - r * c], 0.13);
    }
}
/// A curved wall of slats behind the seats, open where the jetty comes in.
fn windbreak(b: &mut Builder) {
    let r = RADIUS - 0.35;
    let floor = FLOOR + RISER;
    let tall = 1.95;
    for side in [-1., 1.] {
        let [from, to] = WINDBREAK;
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
        arc(Bent, r, floor + tall, 0.05, 0.26, 1.);
        arc(Led, r - 0.05, floor + tall - 0.03, 0.018, 0.03, 1.);
        arc(Bent, r, floor, 0.09, 0.14, 0.8);
        arc(Led, r - 0.12, floor + 0.01, 0.018, 0.03, 1.);
        for i in 0..=30 {
            let a = side * (from + (to - from) * i as f32 / 30.);
            let (s, c) = a.sin_cos();
            // Slats turned a little across the arc, so the lake shows between.
            let at = [r * s, floor, MIDDLE + r * c];
            slat(b, at, tall, [0.065, 0.017], a + side * 0.6);
        }
        // Posts close the ends of its rails.
        for a in [from - 0.006, to + 0.006].map(|a| side * a) {
            let (s, c) = a.sin_cos();
            let at = [r * s, floor, MIDDLE + r * c];
            slat(b, at, tall + 0.065, [0.036, 0.138], a);
        }
    }
}
/// What holds up all that stands in the lake, down from `at`.
fn log(b: &mut Builder, [x, y, z]: Point, r: f32) {
    let deep = LAKE - y - 0.5;
    b.turned(Slats, [x, y, z], &[[r * 1.06, deep], [r, 0.]], 14);
}
/// An upright board, half as wide and as thick as `half` says.
fn slat(b: &mut Builder, [x, y, z]: Point, h: f32, half: [f32; 2], turn: f32) {
    let (s, c) = turn.sin_cos();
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
    b.grid(Slats, [1, 1], |i, j| {
        let (u, v) = (
            half[0] * (2. * i as f32 - 1.),
            half[1] * (2. * j as f32 - 1.),
        );
        (
            [x + u * c + v * s, y + h, z + v * c - u * s],
            [0., 1., 0.],
            1.,
        )
    });
}
fn fire(b: &mut Builder, side: f32) {
    let [x, y, z] = FIRE;
    let at = [side * x, y, z];
    b.turned(
        Stone,
        at,
        &[
            [0.105, -2.6],
            [0.085, -1.2],
            [0.075, -0.62],
            [0.082, -0.52],
            [0.11, -0.42],
        ],
        40,
    );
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
    // What the flames are seen in, down to the embers under them: lake.glsl
    // follows each ray through it.
    turned(
        b,
        Flame,
        at,
        &[
            [0.415, -0.012, 1.],
            [0.36, 0.06, 1.],
            [0.36, 0.40, 1.],
            [0.22, 0.58, 1.],
            [0.001, 0.6, 1.],
        ],
        40,
    );
}
/// A round post beside the jetty, `y` its top, with a band where it is worn.
fn post(b: &mut Builder, [x, y, z]: Point) {
    let deep = LAKE - y - 0.5;
    b.turned(
        Slats,
        [x, y, z],
        &[
            [0.085, deep],
            [0.08, -0.02],
            [0.08, -0.02],
            [0.062, 0.],
            [0.062, 0.],
            [0.001, 0.004],
        ],
        18,
    );
    b.turned(
        Metal,
        [x, y - 0.12, z],
        &[[0.081, 0.], [0.084, 0.003], [0.084, 0.032], [0.081, 0.035]],
        18,
    );
}
/// A lantern on a post at the edge of the jetty.
fn lantern(b: &mut Builder, [x, y, z]: Point) {
    b.rounded(Metal, [x, y + 0.008, z], [0.13, 0.016, 0.13], 0.005, 0.);
    b.rounded(Slats, [x, y + 0.42, z], [0.062, 0.84, 0.062], 0.012, 0.);
    b.rounded(Bronze, [x, y + 0.85, z], [0.15, 0.022, 0.15], 0.006, 0.);
    b.turned(
        Led,
        [x, y + 0.86, z],
        &[[0.042, 0.], [0.046, 0.03], [0.046, 0.14], [0.04, 0.17]],
        20,
    );
    for (dx, dz) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
        b.block(
            Bronze,
            [x + dx * 0.06, y + 0.95, z + dz * 0.06],
            [0.01, 0.18, 0.01],
        );
    }
    for h in [0.905, 0.985] {
        for side in [-1., 1.] {
            b.block(Bronze, [x + side * 0.06, y + h, z], [0.006, 0.006, 0.12]);
            b.block(Bronze, [x, y + h, z + side * 0.06], [0.12, 0.006, 0.006]);
        }
    }
    // A hipped roof.
    let (low, wide) = (y + 1.04, 0.1);
    b.block(Bronze, [x, low + 0.006, z], [2. * wide, 0.012, 2. * wide]);
    for k in 0..4 {
        let (s, c) = (k as f32 * FRAC_PI_2).sin_cos();
        b.grid(Bronze, [1, 1], |i, j| {
            let r = if j == 0 { wide } else { 0.018 };
            let a = r * (2. * i as f32 - 1.);
            (
                [
                    x + a * c + r * s,
                    low + 0.012 + 0.06 * j as f32,
                    z + r * c - a * s,
                ],
                [0.6 * s, 0.8, 0.6 * c],
                1.,
            )
        });
    }
    b.turned(
        Bronze,
        [x, low + 0.07, z],
        &[[0.018, 0.], [0.018, 0.012], [0.008, 0.02], [0.001, 0.021]],
        12,
    );
}
/// From the back of the deck to a cabin on stilts, near the shore.
/// Posts on either side of the jetty, and lanterns by turns.
fn posts() -> impl Iterator<Item = f32> {
    (0..12).map(|k| 11.5 + 4. * k as f32)
}
fn lanterns() -> impl Iterator<Item = [f32; 2]> {
    (0..5).map(|k| [if k % 2 == 0 { -0.816 } else { 0.816 }, 14. + 9. * k as f32])
}
fn jetty(b: &mut Builder) {
    let y = FLOOR + RISER - 0.05;
    let [from, to] = JETTY;
    b.grid(Plank, [2, 48], |i, j| {
        let z = from + (to - from) * j as f32 / 48.;
        ([0.8 * (i as f32 - 1.), y, z], [0., 1., 0.], 0.95)
    });
    for side in [-1., 1.] {
        b.rounded(
            Beam,
            [side * 0.79, y - 0.108, (from + to) / 2.],
            [0.07, 0.2, to - from],
            0.012,
            0.,
        );
        for z in posts() {
            post(b, [side * 0.9, y + 0.26, z]);
        }
    }
    for z in posts() {
        b.rounded(Plank, [0., y - 0.27, z], [1.9, 0.14, 0.12], 0.015, 0.);
    }
    for [x, z] in lanterns() {
        lantern(b, [x, y, z])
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
