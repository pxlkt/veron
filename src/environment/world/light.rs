//! What lights the rooms, for the bake. room.glsl has the same sky, and says
//! how much there is of each kind of light at a time of day.
use super::{Point, World};
use crate::geom::dot;

/// Day, dusk and night, the lamps, and the film on the screen of each part.
/// The cinema has no sky: its guide lights along the steps are where the night
/// would be.
pub(super) const GROUPS: usize = FILM + PARTS;
/// The first of the film's.
pub(super) const FILM: usize = LAMPS + 1;
/// Parts a world has at most.
const PARTS: usize = 3;
const NIGHT: usize = 2;
const LAMPS: usize = 3;
pub(super) fn lamps_in(world: World, guide: bool) -> usize {
    if world == World::Cinema && guide {
        NIGHT
    } else {
        LAMPS
    }
}
pub(super) struct Sun {
    pub toward: Point,
    /// What it gives a white surface that faces it.
    pub light: Point,
    /// How far its rays spread, which softens shadows.
    pub wide: f32,
}
/// As SUNS in room.glsl. All three stand before the deck, so that they shine
/// in through the glass and past the television.
pub(super) const SUNS: [Sun; 3] = [
    Sun {
        toward: [-0.5, 0.62, -0.85],
        light: [2.9, 2.6, 2.15],
        wide: 0.012,
    },
    Sun {
        toward: [-0.72, 0.17, -1.],
        light: [2.1, 0.86, 0.29],
        wide: 0.022,
    },
    Sun {
        toward: [0.98, 0.51, -1.],
        light: [0.032, 0.041, 0.062],
        wide: 0.02,
    },
];
/// The sky along `r`, but for its clouds and what shines in it. See `air` in
/// room.glsl.
pub(super) fn air(time: usize, r: Point) -> Point {
    let (top, low, fall) = [
        ([0.10, 0.27, 0.62], [0.62, 0.74, 0.86], 4.),
        ([0.045, 0.060, 0.16], [0.40, 0.21, 0.19], 4.6),
        ([0.004, 0.006, 0.017], [0.045, 0.032, 0.034], 7.),
    ][time];
    let toward = SUNS[time].toward;
    let long = dot(toward, toward).sqrt();
    let near = (dot(r, toward) / long).max(0.);
    let glow = [
        [0.55, 0.45, 0.32].map(|c| c * near.powi(14)),
        [1.10, 0.42, 0.13].map(|c| c * (0.75 * near.powi(6) + 1.1 * near.powi(60))),
        [0.; 3],
    ][time];
    let share = (-fall * r[1].max(0.)).exp2();
    // Below the horizon there are streets, in what light reaches them.
    let ground = if r[1] < 0. { 0.4 } else { 1. };
    std::array::from_fn(|i| (top[i] + (low[i] - top[i]) * share + glow[i]) * ground)
}
/// Two corners of each part of a world, for what its shiny things show. The
/// deck has the glass behind it and is open otherwise.
pub(super) fn walls(world: World) -> &'static [[Point; 2]] {
    match world {
        World::Cinema => &[[[-5.17, -2.4, -4.], [5.17, 3.2, 6.1]]],
        World::Penthouse => &[
            [[-60., -1., -60.], [60., 60., 4.]],
            [[-6.9, -1., 4.], [1.9, 2.35, 10.9]],
            [[2.1, -1., 4.], [6.9, 2.35, 10.8]],
        ],
        World::Lake => unreachable!("the lake is lit as it is drawn"),
    }
}
/// How far inside the penthouse a place is, from 0 on the deck to 1 behind
/// the glass. As `indoors` in room.glsl.
pub(super) fn indoors(world: World, [_, _, z]: Point) -> f32 {
    if world != World::Penthouse {
        return 0.;
    }
    let t = ((z - 3.9) / 0.4).clamp(0., 1.);
    t * t * (3. - 2. * t)
}
