//! What lights the rooms, for the bake. room.glsl has the same sky, and says
//! how much there is of each kind of light at a time of day.
use super::{Point, World, cabin};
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
const SUNS: [Sun; 3] = [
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
/// SUN and HIGH in valley.glsl, and what `lighted` in deck.glsl has of them. The
/// moon stands where the sun does by day.
const OVER_THE_LAKE: [Sun; 3] = [
    Sun {
        toward: [0.6455, 0.6157, 0.4520],
        light: [1.5, 1.38, 1.15],
        wide: 0.012,
    },
    Sun {
        toward: [-0.9617, 0.0872, -0.2577],
        light: [0.75, 0.24, 0.075],
        wide: 0.03,
    },
    Sun {
        toward: [0.6455, 0.6157, 0.4520],
        light: [0.030, 0.040, 0.060],
        wide: 0.02,
    },
];
/// What shines in through a world's windows by day, at dusk and by night.
pub(super) fn suns(world: World) -> &'static [Sun] {
    match world {
        World::Cinema => &[],
        World::Penthouse => &SUNS,
        World::Lake => &OVER_THE_LAKE,
        _ if world.has_daylight() => &SUNS,
        _ => &[],
    }
}
/// The sky over the lake along `r`, as `air` in lake.glsl has it.
fn mountain_air(time: usize, r: Point) -> Point {
    let (top, low, fall) = [
        ([0.055, 0.17, 0.46], [0.50, 0.66, 0.82], 5.),
        ([0.030, 0.048, 0.135], [0.205, 0.135, 0.215], 4.6),
        ([0.0022, 0.0046, 0.0145], [0.0125, 0.0225, 0.041], 4.2),
    ][time];
    let (mut low, mut fall, mut glow) = (low, fall, [0.; 3]);
    if time == 1 {
        let sun = OVER_THE_LAKE[1].toward;
        let level = (r[0] * sun[0] + r[2] * sun[2]) / sun[0].hypot(sun[2]);
        let west = (0.5 + 0.5 * level / r[0].hypot(r[2]).max(1e-3)).powi(2);
        let most = [0.78, 0.31, 0.115];
        low = std::array::from_fn(|i| low[i] + west * (most[i] - low[i]));
        fall += west * 1.2;
        let near = dot(r, sun).max(0.);
        glow = [1., 0.36, 0.09].map(|c| c * (0.55 * near.powi(90) + 0.24 * near.powi(9)));
    }
    let share = (-fall * r[1].max(0.)).exp2();
    // Below the horizon there is water, which is darker than what it shows.
    let water = if r[1] < 0. { 0.35 } else { 1. };
    std::array::from_fn(|i| (top[i] + (low[i] - top[i]) * share + glow[i]) * water)
}
/// The sky along `r`, but for its clouds and what shines in it. See `air` in
/// room.glsl.
pub(super) fn air(world: World, time: usize, r: Point) -> Point {
    if world == World::Lake {
        return mountain_air(time, r);
    }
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
    if let Some(file) = world.file() {
        return &file.light.walls;
    }
    match world {
        World::Cinema => &[[[-5.17, -2.4, -4.], [5.17, 3.2, 6.1]]],
        World::Penthouse => &[
            [[-60., -1., -60.], [60., 60., 4.]],
            [[-6.9, -1., 4.], [1.9, 2.35, 10.9]],
            [[2.1, -1., 4.], [6.9, 2.35, 10.8]],
        ],
        // The cabin's porch and all outside it, and the room.
        World::Lake => &[
            [[-60., -3.2, -60.], [60., 60., 36.7]],
            [[-3.2, -0.5, 36.8], [3.2, 3.4, 43.]],
        ],
        _ => unreachable!("it is a file"),
    }
}
/// How far inside the penthouse a place is, from 0 on the deck to 1 behind
/// the glass, as `indoors` in room.glsl, or inside the cabin.
pub(super) fn indoors(world: World, at: Point) -> f32 {
    let t = match world {
        World::Cinema => return 0.,
        World::Penthouse => (at[2] - 3.9) / 0.4,
        World::Lake => cabin::within(at),
        _ => return 0.,
    };
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
