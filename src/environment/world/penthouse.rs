//! One building, in metres. The deck faces -Z. Behind the sliding doors
//! (z = FRONT), the living room occupies x = -7..2 and the bedroom 2..7,
//! both extending to z = 11. Keep all plans, screens and eyes in this frame.
use super::*;
mod interior;
pub(super) use interior::{TV, bedroom, canopy, living};
use std::f32::consts::TAU;
const FLOOR: f32 = -1.;
const EDGE: f32 = 7.;
const RAIL: f32 = -5.;
const FRONT: f32 = 4.;
const DIVIDER: f32 = 2.;
pub(super) const SCREEN: Screen = Screen {
    center: [0., 1.12, -4.8],
    half: [3.48, 3.48 * 9. / 16.],
    angles: [0.; 3],
};
const WIDTH: f32 = 1.08;
const FOOT: f32 = 1.74;
const HEAD: f32 = 0.44;
/// A lounger stands this far back from the eyes of whoever lies in it, which
/// leaves room for their head well before its rest.
const BEHIND: f32 = 0.42;
pub(super) fn plan() -> Plan {
    let seats = (-1..=1)
        .map(|i| {
            let x = i as f32 * 2.35;
            let w = WIDTH / 2.;
            Seat {
                row: 'A',
                number: (i + 2) as u8,
                eye: [x, 0., 0.],
                rest: Rest {
                    cushion: 0.48,
                    hips: 0.4,
                    feet: 0.48,
                    lying: true,
                },
                shape: [
                    [x - w, -FOOT],
                    [x + w, -FOOT],
                    [x + w, 0.],
                    [x + w - 0.08, HEAD],
                    [x - w + 0.08, HEAD],
                    [x - w, 0.],
                ]
                .map(|[x, z]| [x, BEHIND + z])
                .to_vec(),
            }
        })
        .collect();
    let w = SCREEN.half[0] + 0.06;
    Plan {
        seats,
        home: 1,
        outline: vec![[-EDGE, RAIL], [EDGE, RAIL], [EDGE, FRONT], [-EDGE, FRONT]],
        stage: vec![[-w, RAIL], [w, RAIL], [w, -4.7], [-w, -4.7]],
        floors: vec![[0., FLOOR]],
    }
}
pub(super) fn build(b: &mut Builder, world: World) {
    for seat in &World::Deck.plan().seats {
        let start = b.indices.len() as u32;
        lounge(b, seat.eye[0]);
        if world == World::Deck {
            b.chairs.push(start..b.indices.len() as u32)
        }
    }
    interior::build(b, world);
    if world == World::Deck {
        deck_screen(b);
    }
    terrace(b);
    facade(b);
    // Continue the slab into the tower below the parapet.
    b.block(Tower, [0., -53.15, 3.], [13.72, 103.9, 15.7]);
    skyline(b);
}
fn lounge(b: &mut Builder, x: f32) {
    for side in [-1., 1.] {
        let a = x + side * (WIDTH / 2. - 0.04);
        for z in [-1.53, 0.04].map(|z| BEHIND + z) {
            b.block(Metal, [a, -0.85, z], [0.065, 0.30, 0.09]);
        }
        b.rounded(
            Teak,
            [a, -0.73, BEHIND - 0.76],
            [0.08, 0.12, 1.96],
            0.018,
            0.,
        );
        for z in [-0.74, 0.04].map(|z| BEHIND + z) {
            b.block(Metal, [a, -0.57, z], [0.04, 0.3, 0.05]);
        }
        b.rounded(
            Teak,
            [a, -0.4, BEHIND - 0.35],
            [0.08, 0.055, 0.94],
            0.018,
            0.,
        );
    }
    b.block(Metal, [x, -0.74, BEHIND - 0.76], [0.95, 0.08, 1.88]);
    for z in [-1.23, -0.32].map(|z| BEHIND + z) {
        b.rounded(Linen, [x, -0.59, z], [0.90, 0.22, 0.90], 0.08, 0.);
    }
    b.rounded(
        Teak,
        [x, -0.21, BEHIND + 0.195],
        [0.93, 0.86, 0.065],
        0.025,
        0.5,
    );
    b.rounded(
        Linen,
        [x, -0.18, BEHIND + 0.09],
        [0.90, 0.78, 0.18],
        0.08,
        0.5,
    );
    b.rounded(
        Jade,
        [x, -0.36, BEHIND - 0.17],
        [0.73, 0.27, 0.24],
        0.10,
        0.35,
    );
    b.rounded(
        Linen,
        [x, 0.055, BEHIND + 0.096],
        [0.68, 0.21, 0.17],
        0.08,
        0.5,
    );
}
fn drum(b: &mut Builder, m: Material, [x, y, z]: Point, r: f32, h: f32) {
    b.grid(m, [32, 3], |i, j| {
        let (s, c) = (i as f32 * TAU / 32.).sin_cos();
        let d = if j == 3 { 0. } else { r };
        (
            [x + c * d, y + h * j.min(1) as f32, z + s * d],
            if j >= 2 { [0., 1., 0.] } else { [c, 0., s] },
            0.66 + 0.34 * j.min(1) as f32,
        )
    });
}
fn lantern(b: &mut Builder, x: f32, y: f32, z: f32) {
    drum(b, Metal, [x, y, z], 0.104, 0.036);
    drum(b, Led, [x, y + 0.036, z], 0.076, 0.20);
    for i in 0..16 {
        let (s, c) = (i as f32 * TAU / 16.).sin_cos();
        b.block(
            Metal,
            [x + c * 0.079, y + 0.135, z + s * 0.079],
            [0.005, 0.202, 0.005],
        );
    }
    drum(b, Metal, [x, y + 0.236, z], 0.096, 0.025);
    for dx in [-0.083, 0.083] {
        b.block(Metal, [x + dx, y + 0.14, z], [0.012, 0.23, 0.018]);
    }
}
// Broad folded leaves, growing in a spiral with an arch along the midrib.
fn plant(b: &mut Builder, x: f32, z: f32, height: f32) {
    drum(b, Stone, [x, FLOOR, z], 0.41, 0.61);
    drum(b, Metal, [x, -0.39, z], 0.37, 0.02);
    for k in 0..37 {
        let (s, c) = (k as f32 * 2.4 + x).sin_cos();
        let a = k as f32 / 37.;
        b.grid(Leaf, [2, 7], |i, j| {
            let u = j as f32 / 7.;
            let d = (i as f32 - 1.) * 0.118 * (u * std::f32::consts::PI).sin();
            let r = (0.22 + 0.67 * a) * u;
            let h = height * (u * (1.55 - 0.48 * a) - u * u * (0.38 + 0.67 * a));
            (
                [
                    x + r * c - d * s,
                    -0.38 + h - d.abs() * 0.47,
                    z + r * s + d * c,
                ],
                [-c, 0.4 + u, s.signum() * d * 4. - s],
                0.33 + 0.54 * u + 0.21 * a,
            )
        });
    }
}
fn deck_screen(b: &mut Builder) {
    let [_, y, z] = SCREEN.center;
    let [w, h] = SCREEN.half;
    b.block(
        Bezel,
        [0., y, z - 0.065],
        [2. * w + 0.11, 2. * h + 0.11, 0.115],
    );
    for side in [-1., 1.] {
        b.block(Metal, [side * 2.9, -0.88, z - 0.08], [0.095, 0.24, 0.12]);
    }
}
fn terrace(b: &mut Builder) {
    b.block(
        Teak,
        [0., FLOOR - 0.18, (FRONT + RAIL) / 2.],
        [2. * EDGE, 0.36, FRONT - RAIL],
    );
    for side in [-1., 1.] {
        let x = side * 1.175;
        drum(b, Metal, [x, FLOOR, -0.47], 0.256, 0.055);
        drum(b, Teak, [x, -0.945, -0.47], 0.19, 0.425);
        drum(b, Metal, [x, -0.554, -0.47], 0.31, 0.032);
        drum(b, Stone, [x, -0.52, -0.47], 0.36, 0.055);
        lantern(b, x, -0.465, -0.47);
        for (x, z, h) in [(5.66, -4.05, 1.37), (6.02, 2.79, 2.27), (4.95, 3.09, 1.21)] {
            plant(b, side * x, z, h);
        }
        for z in [-3.5, -0.5, 2.5] {
            lantern(b, side * 6.67, FLOOR, z);
        }
    }
    // Slim uprights, tension wires and a continuous light along the curb.
    for (y, h, d, m) in [
        (-0.92, 0.16, 0.16, Stone),
        (-0.85, 0.025, 0.17, Led),
        (0.06, 0.053, 0.077, Metal),
        (-0.26, 0.009, 0.009, Metal),
        (-0.56, 0.009, 0.009, Metal),
    ] {
        b.block(m, [0., y, RAIL], [2. * EDGE, h, d]);
        for side in [-1., 1.] {
            b.block(m, [side * EDGE, y, -0.5], [d, h, FRONT - RAIL]);
        }
    }
    for i in -4..=4 {
        b.block(Metal, [i as f32 * 1.75, -0.4, RAIL], [0.05, 0.92, 0.05]);
    }
    for side in [-1., 1.] {
        for i in 1..=5 {
            b.block(
                Metal,
                [side * EDGE, -0.4, RAIL + i as f32 * 1.8],
                [0.05, 0.92, 0.05],
            );
        }
    }
}
fn facade(b: &mut Builder) {
    b.block(Stone, [0., 2.72, 6.5], [14.8, 0.38, 10.]);
    b.block(Slats, [0., 2.5, 6.5], [14.4, 0.07, 9.7]);
    b.block(Led, [0., 2.45, 1.81], [14.2, 0.03, 0.035]);

    for x in [-EDGE, DIVIDER, EDGE] {
        b.block(Stone, [x, 0.73, FRONT - 0.13], [0.48, 3.46, 0.48]);
        b.block(Slats, [x, 0.73, FRONT - 0.39], [0.37, 3.46, 0.06]);
        b.block(Led, [x, 0.88, FRONT - 0.43], [0.045, 1.23, 0.04]);
    }
    for i in -7..=7 {
        let x = i as f32;
        b.block(Metal, [x, 0.72, FRONT - 0.04], [0.046, 3.44, 0.07]);
        if i % 2 == 0 {
            drum(b, Led, [x, 2.44, 2.8], 0.078, 0.04);
        }
    }
    for x in [-2.09, -1.91, 3.91, 4.09] {
        b.block(Metal, [x, 0.24, FRONT - 0.12], [0.031, 0.67, 0.05]);
    }
    for y in [-0.96, 1.98, 2.4] {
        b.block(Metal, [0., y, FRONT - 0.066], [14., 0.063, 0.052]);
    }
}
// A waterfront with several streets of towers. Each building has its
// own seed for the glazing, floor spacing and pattern of occupied offices.
fn skyline(b: &mut Builder) {
    let mut seed = 71u32;
    let mut rand = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    for ring in 0..7 {
        let radius = 85. + ring as f32 * 69.;
        let count = (TAU * radius / 47.) as usize;
        for i in 0..count {
            let a = (i as f32 + rand() * 0.23) * TAU / count as f32;
            let (s, c) = a.sin_cos();
            if c > 0.58 && ring < 3 {
                continue;
            }
            let r = radius + rand() * 18.;
            let (x, z) = (r * s, -r * c);
            let w = 17. + rand() * 16.;
            let d = 17. + rand() * 14.;
            let top = -69. + rand().powi(3) * if ring == 0 { 86. } else { 128. } + ring as f32 * 5.;
            let style = rand();
            let top = if ring == 3 && (s.abs() - 0.67).abs() < 0.048 {
                115. * (0.5 + style)
            } else {
                top
            };
            let tower = |b: &mut Builder, y, h, scale| {
                let start = b.vertices.len();
                b.block(Tower, [x, y + h / 2., z], [w * scale, h, d * scale]);
                for v in &mut b.vertices[start..] {
                    v[7] = style;
                }
            };
            tower(b, -105., top + 105., 1.);
            if style < 0.27 {
                for j in 0..3 {
                    let y = top + 8. * j as f32;
                    tower(b, y, 8., 0.86 - j as f32 * 0.18);
                    b.block(
                        Beacon,
                        [x, y + 7.9, z],
                        [
                            w * (0.88 - j as f32 * 0.18),
                            0.48,
                            d * (0.88 - j as f32 * 0.18),
                        ],
                    );
                }
                b.block(Metal, [x, top + 36., z], [0.84, 24., 0.84]);
                b.block(Beacon, [x, top + 48., z], [1.1, 1.1, 1.1]);
            } else if style > 0.45 {
                tower(b, top, 7., 0.78);
                if style > 0.78 {
                    tower(b, top + 7., 6., 0.54);
                    b.block(Beacon, [x, top + 13., z], [w * 0.55, 0.72, d * 0.55]);
                    b.block(Metal, [x, top + 20., z], [0.73, 14., 0.73]);
                    b.block(Beacon, [x, top + 27., z], [1.04, 1.2, 1.04]);
                }
            }
        }
    }
    b.block(Streets, [0., -105.5, 0.], [1800., 1., 1800.]);
    b.block(SkyDome, [0.; 3], [2000.; 3]);
}
