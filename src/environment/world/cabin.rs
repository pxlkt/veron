//! The cabin at the end of Stillwater's jetty: one room on stilts, with a stove
//! and a bed, and a porch before it. Unlike the deck it is lit beforehand, as
//! The Marquee and the Penthouse are: scripts/rooms.sh cabin.
#[cfg(test)]
use super::props::*;
use super::*;
use std::f32::consts::FRAC_PI_2;
#[cfg(test)]
use std::f32::consts::{PI, TAU};

/// The room between its walls: half its width, and from the door to the back.
const SIDE: f32 = 3.2;
const FRONT: f32 = 36.8;
const BACK: f32 = 43.;
const THICK: f32 = 0.16;
/// Where the porch begins, and half its width.
pub(super) const PORCH: f32 = 34.4;
const WIDE: f32 = 3.5;
/// How high one walks, inside and on the porch.
const FLOOR: f32 = -0.5;
const BOARDS: f32 = -0.55;
/// Half the way in, and where the door stands that is open.
const DOOR: f32 = 0.56;
/// What stands in the room: its middle, its size in x and z.
const STOVE: [f32; 2] = [2.62, 39.42];
/// The air in it, where its flames are: from their foot, how far to either side
/// and up. fire.frag has the same.
pub(super) const HEARTH: [Point; 2] = [[2.62, -0.22, 39.42], [0.17, 0.42, 0.215]];
const SOFA: [f32; 2] = [-2.68, 38.72];
const CHAIR: [f32; 2] = [-0.3, 39.92];
const TABLE: [f32; 2] = [-1.25, 38.72];
const SHELF: [f32; 2] = [-3.03, 40.28];
const BED: [f32; 2] = [-1.95, 41.92];
const STAND: [f32; 2] = [-0.82, 42.72];
const DINING: [f32; 2] = [0.62, 42.3];
const KITCHEN: [f32; 2] = [2.88, 41.72];
const LAMP: [f32; 2] = [-2.85, 37.22];
const BASKET: [f32; 2] = [1.78, 40.14];
const PLANT: [f32; 2] = [2.92, 40.17];
/// The television in the corner by the window, turned to the sofa, on a chest.
const TV: Screen = Screen {
    center: [2.84, 0.47, 37.98],
    half: [0.78, 0.78 * 9. / 16.],
    angles: [1.43, 0., 0.],
};
/// The middle of the chest under it, half its width and depth, and how high
/// it is.
const CHEST: [f32; 2] = [2.83, 37.98];
const CHESTS: [f32; 3] = [0.74, 0.19, 0.46];
/// On the porch: a bench, and wood for the stove.
const BENCH: [f32; 2] = [-1.95, 36.3];
const WOOD: [f32; 2] = [2.15, 36.42];
const STOOLS: [[f32; 2]; 2] = [[0.02, 41.7], [0.86, 41.7]];
/// How high the seats of the stools are over the floor.
const STOOL: f32 = 0.458;
/// Where the porch ends and the room begins.
pub(super) const DOORWAY: f32 = FRONT - THICK;

/// The room, with a television of its own.
pub(super) fn part() -> Part {
    let far = ALL[1][0];
    /// How much larger it is on the plan than the deck, for its seats are smaller.
    const LARGER: f32 = 1.35;
    let (side, back) = (SIDE + THICK, BACK + THICK);
    let porch = BENCH[1] - 0.6;
    let across = TV.across();
    Part {
        label: Some(("Cabin", [0.6, 38.7])),
        screen: TV,
        copies: vec![],
        stage: turned(CHEST, [CHESTS[0], CHESTS[1]], TV.angles[0]),
        across,
        area: [[-far, DOORWAY], [far; 2]],
        // It is a long way down the jetty. Of its porch there is as much as
        // the bench stands on.
        chart: Some(Chart {
            outline: vec![[-side, porch], [side, porch], [side, back], [-side, back]],
            at: [-side * LARGER, 5.5],
            times: LARGER,
        }),
    }
}
/// The walls beside its door, which hide what is behind them.
pub(super) fn inside() -> Vec<[[f32; 2]; 2]> {
    let (side, z) = (SIDE + THICK, DOORWAY);
    vec![[[-side, z], [-DOOR, z]], [[DOOR, z], [side, z]]]
}
/// Those on the bench on the porch, the sofa, the armchair, then the stools.
pub(super) fn seats() -> impl Iterator<Item = Seat> {
    /// Where on what `seat` builds someone sits, from its middle on the floor:
    /// ahead and up.
    const SITS: [f32; 2] = [0.24, 1.14];
    let soft = Rest {
        cushion: 0.7,
        back: 0.38,
        lean: 0.14,
        front: 0.19,
        feet: SITS[1],
        lying: false,
        arms: None,
    };
    let ahead = |[x, z]: [f32; 2], yaw: f32, by: f32| [x + by * yaw.sin(), z - by * yaw.cos()];
    let tv = [TV.center[0], TV.center[2]];
    // Where their eyes are, and the middle of their half of the sofa.
    let sofa = [-1., 1.].map(|k| {
        let [at, half] = [0.39, 0.485].map(|by| [SOFA[0], SOFA[1] + k * by]);
        (at, half, FRAC_PI_2, 0.485)
    });
    let chair = (CHAIR, CHAIR, toward(CHAIR, tv), 0.58);
    let indoors = (sofa.into_iter().chain([chair]).enumerate()).map(move |(i, place)| {
        let (at, middle, yaw, wide) = place;
        let [x, z] = ahead(at, yaw, SITS[0]);
        let (row, number) = [('D', 1), ('D', 2), ('E', 1)][i];
        Seat {
            part: 1,
            row,
            number,
            eye: [x, FLOOR + SITS[1], z],
            yaw,
            rest: soft,
            shape: turned(ahead(middle, yaw, -0.036), [wide, 0.466], yaw),
        }
    });
    let stools = STOOLS.into_iter().enumerate().map(move |(i, at)| Seat {
        part: 1,
        row: 'F',
        number: i as u8 + 1,
        eye: [at[0], FLOOR + STOOL + PERCHED, at[1]],
        yaw: toward(at, tv),
        rest: perched(STOOL + PERCHED),
        shape: round(at, 0.17),
    });
    // They look out over the deck to the screen on the lake.
    let bench = [-0.37, 0.37].into_iter().enumerate().map(|(i, x)| Seat {
        part: 0,
        row: 'C',
        number: i as u8 + 1,
        eye: [BENCH[0] + x, BOARDS + 1.16, BENCH[1] - 0.14],
        yaw: 0.,
        rest: Rest {
            cushion: 0.72,
            back: 0.38,
            lean: 0.1,
            front: 0.1,
            feet: 1.16,
            lying: false,
            arms: None,
        },
        shape: turned([BENCH[0] + x, BENCH[1] + 0.06], [0.38, 0.297], 0.),
    });
    bench.chain(indoors).chain(stools)
}

pub(super) fn floors() -> [Floor; 3] {
    [
        Floor::new([[-WIDE, PORCH], [WIDE, FRONT]], BOARDS).of(Tread::Boards),
        Floor::new(
            [[-SIDE - THICK, FRONT - THICK], [SIDE + THICK, BACK + THICK]],
            FLOOR,
        ),
        // The rug.
        Floor::new([[-1.7, 37.75], [1., 39.75]], FLOOR).of(Tread::Carpet),
    ]
}
pub(super) fn walls() -> impl Iterator<Item = Area> {
    let (side, back) = (SIDE + THICK, BACK + THICK);
    let wall = [
        [[-side, FRONT - THICK], [-DOOR, FRONT]],
        [[DOOR, FRONT - THICK], [side, FRONT]],
        [[-side, FRONT - THICK], [-SIDE, back]],
        [[SIDE, FRONT - THICK], [side, back]],
        [[-side, BACK], [side, back]],
        // The curtains, the door and what goes round the porch.
        [[-SIDE, FRONT], [-0.88, FRONT + 0.16]],
        [[0.88, FRONT], [SIDE, FRONT + 0.16]],
        [[-DOOR - 0.06, FRONT], [-DOOR, FRONT + 1.06]],
        [[-WIDE, PORCH - 0.05], [-0.88, PORCH + 0.05]],
        [[0.88, PORCH - 0.05], [WIDE, PORCH + 0.05]],
        [[-WIDE - 0.05, PORCH], [-WIDE + 0.05, FRONT]],
        [[WIDE - 0.05, PORCH], [WIDE + 0.05, FRONT]],
    ];
    let things = [
        (STOVE, [0.32, 0.38]),
        (SOFA, [0.48, 0.98]),
        (TABLE, [0.32, 0.32]),
        (SHELF, [0.17, 0.46]),
        (BED, [0.86, 1.08]),
        (STAND, [0.24, 0.24]),
        (DINING, [0.42, 0.42]),
        (STOOLS[0], [0.16, 0.16]),
        (STOOLS[1], [0.16, 0.16]),
        (KITCHEN, [0.32, 1.28]),
        (LAMP, [0.18, 0.18]),
        (BASKET, [0.22, 0.22]),
        (PLANT, [0.17, 0.17]),
        // Lanterns by the door.
        ([-0.83, 36.57], [0.07, 0.08]),
        ([0.83, 36.57], [0.07, 0.08]),
        (BENCH, [0.78, 0.3]),
        (WOOD, [0.75, 0.2]),
    ];
    let tv = [TV.center[0], TV.center[2]];
    let askew = [
        turned(CHAIR, [0.57, 0.47], toward(CHAIR, tv)),
        turned(CHEST, [CHESTS[0], CHESTS[1]], TV.angles[0]),
    ];
    let straight = |([x, z], [w, d]): ([f32; 2], [f32; 2])| [[x - w, z - d], [x + w, z + d]];
    (wall.into_iter())
        .chain(things.into_iter().map(straight))
        .chain(askew.into_iter().flat_map(|shape| strips(&shape)))
}

/// How high the ceiling is over the walls and in the middle.
#[cfg(test)]
const EAVES: f32 = 1.95;
#[cfg(test)]
const RIDGE: f32 = 4.05;
/// How far the roof reaches, to its sides and along z, and how thick it is.
#[cfg(test)]
const REACH: f32 = 3.95;
#[cfg(test)]
const ROOF: [f32; 2] = [33.95, 43.75];
#[cfg(test)]
const DEEP: f32 = 0.15;
/// The windows in the front, on the left over the sofa, on the right over the
/// sink and in the back over the bed: from where to where along the wall, and
/// up.
#[cfg(test)]
const FRONTS: [f32; 4] = [1.1, 2.7, 0.3, 1.6];
#[cfg(test)]
const LEFT: [f32; 4] = [37.7, 39.5, 0.45, 1.55];
#[cfg(test)]
const RIGHT: [f32; 4] = [41.1, 42.3, 0.65, 1.5];
#[cfg(test)]
const REAR: [f32; 4] = [-2.75, -1.15, 0.72, 1.62];

#[cfg(test)]
fn ceiling(x: f32) -> f32 {
    RIDGE - (RIDGE - EAVES) / SIDE * x.abs()
}
/// How far inside the room a place is: 1 in it, 0 past its walls.
#[cfg(test)]
pub(super) fn within([x, y, z]: Point) -> f32 {
    if y > ceiling(x) + 0.05 || y < FLOOR - 0.05 {
        return 0.;
    }
    1. - (x.abs() - SIDE).max(FRONT - z).max(z - BACK).max(0.) / THICK
}
/// Builds something round its own middle on the floor, facing -z, and puts it
/// there. A quarter turn has it face -x.
#[cfg(test)]
fn put(b: &mut Builder, [x, y, z]: Point, turn: f32, build: impl FnOnce(&mut Builder)) {
    let first = b.vertices.len();
    build(b);
    let (s, c) = turn.sin_cos();
    let turned = |[a, h, d]: Point| [a * c + d * s, h, d * c - a * s];
    for v in &mut b.vertices[first..] {
        let at = turned([v[0], v[1], v[2]]);
        let n = turned([v[3], v[4], v[5]]);
        v[..3].copy_from_slice(&[x + at[0], y + at[1], z + at[2]]);
        v[3..6].copy_from_slice(&n)
    }
}
#[cfg(test)]
fn way(v: Point) -> Point {
    let long = crate::geom::dot(v, v).sqrt().max(1e-9);
    v.map(|x| x / long)
}
/// Four corners, two and two, that face about `toward`.
#[cfg(test)]
fn flat(b: &mut Builder, m: Material, [p, q, r, s]: [Point; 4], toward: Point) {
    let less = |a: Point, b: Point| std::array::from_fn(|k| a[k] - b[k]);
    // Two of them may be one.
    let n = way(crate::geom::cross(less(s, p), less(r, q)));
    let n = if crate::geom::dot(n, toward) < 0. {
        n.map(|x| -x)
    } else {
        n
    };
    b.grid(m, [1, 1], |i, j| ([[p, q], [r, s]][j][i], n, 1.))
}
/// A straight piece of wood from one place to another, `w` wide to its side and
/// `h` high.
#[cfg(test)]
fn bar(b: &mut Builder, m: Material, from: Point, to: Point, [w, h]: [f32; 2]) {
    let along = way(std::array::from_fn(|k| to[k] - from[k]));
    let up = if along[1].abs() > 0.95 {
        [0., 0., 1.]
    } else {
        [0., 1., 0.]
    };
    let side = way(crate::geom::cross(along, up));
    let up = crate::geom::cross(side, along);
    let at = |end: Point, a: f32, c: f32| -> Point {
        std::array::from_fn(|k| end[k] + side[k] * a * w / 2. + up[k] * c * h / 2.)
    };
    for (n, [a, c], [e, f]) in [
        (side, [1., -1.], [1., 1.]),
        (side.map(|x| -x), [-1., -1.], [-1., 1.]),
        (up, [-1., 1.], [1., 1.]),
        (up.map(|x| -x), [-1., -1.], [1., -1.]),
    ] {
        let corners = [at(from, a, c), at(to, a, c), at(from, e, f), at(to, e, f)];
        flat(b, m, corners, n)
    }
    for (end, n) in [(from, along.map(|x| -x)), (to, along)] {
        let corners = [
            at(end, -1., -1.),
            at(end, 1., -1.),
            at(end, -1., 1.),
            at(end, 1., 1.),
        ];
        flat(b, m, corners, n)
    }
}
/// A wall of boards round its windows: `at` has where on it so far along and so
/// high is.
#[cfg(test)]
fn wall(
    b: &mut Builder,
    m: Material,
    at: impl Fn(f32, f32) -> Point,
    toward: Point,
    [left, right, low, high]: [f32; 4],
    holes: &[[f32; 4]],
) {
    let mut cuts = vec![left, right];
    cuts.extend(holes.iter().flat_map(|h| [h[0], h[1]]));
    cuts.sort_by(f32::total_cmp);
    for pair in cuts.windows(2) {
        let (a, c) = (pair[0], pair[1]);
        if c - a < 1e-3 {
            continue;
        }
        let hole = holes
            .iter()
            .find(|h| h[0] < (a + c) / 2. && (a + c) / 2. < h[1]);
        let parts = match hole {
            Some(&[_, _, from, to]) => vec![[low, from], [to, high]],
            None => vec![[low, high]],
        };
        for [low, high] in parts {
            if high - low > 1e-3 {
                flat(
                    b,
                    m,
                    [at(a, low), at(c, low), at(a, high), at(c, high)],
                    toward,
                )
            }
        }
    }
}
/// A window's frame in a wall, round its middle: so wide and high, and in so
/// many panes. The room is on the side of +z.
#[cfg(test)]
fn window(b: &mut Builder, [w, h]: [f32; 2], [cols, rows]: [usize; 2]) {
    let deep = THICK / 2.;
    for side in [-1., 1.] {
        for end in [-1., 1.] {
            b.rounded(
                Beam,
                [side * (w / 2. + 0.035), 0., end * (deep + 0.012)],
                [0.09, h + 0.02, 0.028],
                0.006,
                0.,
            );
            b.rounded(
                Beam,
                [0., side * (h / 2. + 0.045), end * (deep + 0.014)],
                [w + 0.2, 0.09, 0.032],
                0.006,
                0.,
            );
        }
        b.block(Beam, [side * (w / 2. + 0.004), 0., 0.], [0.03, h, THICK]);
        b.block(Beam, [0., side * (h / 2. + 0.004), 0.], [w, 0.03, THICK]);
    }
    b.rounded(
        Beam,
        [0., -h / 2. - 0.005, deep + 0.05],
        [w + 0.24, 0.03, 0.15],
        0.008,
        0.,
    );
    for k in 1..cols {
        let x = w * (k as f32 / cols as f32 - 0.5);
        b.block(Beam, [x, 0., 0.], [0.032, h, 0.045]);
    }
    for k in 1..rows {
        let y = h * (k as f32 / rows as f32 - 0.5);
        b.block(Beam, [0., y, 0.], [w, 0.028, 0.04]);
    }
}
/// Builds what so many people sit on.
#[cfg(test)]
fn seated(b: &mut Builder, many: usize, build: impl FnOnce(&mut Builder)) {
    let start = b.indices.len() as u32;
    build(b);
    let chair = start..b.indices.len() as u32;
    b.chairs.extend(std::iter::repeat_n(chair, many))
}
#[cfg(test)]
pub(super) fn build(b: &mut Builder) {
    shell(b);
    roof(b);
    porch(b);
    let spot = |[x, z]: [f32; 2]| [x, FLOOR, z];
    put(b, spot(STOVE), FRAC_PI_2, stove);
    // A little apart from the walls, as people have them.
    seated(b, 2, |b| put(b, spot(SOFA), -FRAC_PI_2, |b| seat(b, 2)));
    let tv = [TV.center[0], TV.center[2]];
    seated(b, 1, |b| {
        put(b, spot(CHAIR), -toward(CHAIR, tv), |b| seat(b, 1))
    });
    put(b, spot(CHEST), -TV.angles[0], chest);
    display(b, TV);
    put(b, spot(TABLE), 0., coffee);
    put(b, spot(SHELF), -FRAC_PI_2, shelf);
    put(b, spot(BED), 0., bed);
    put(b, spot(STAND), 0., nightstand);
    put(b, spot(DINING), 0., dining);
    put(b, spot(KITCHEN), FRAC_PI_2, kitchen);
    for (k, at) in STOOLS.into_iter().enumerate() {
        seated(b, 1, |b| put(b, spot(at), 0.4 + k as f32, milking))
    }
    // A rug between the sofa and the stove.
    b.rounded(
        Wool,
        [-0.35, FLOOR + 0.014, 38.75],
        [2.7, 0.028, 2.0],
        0.012,
        0.,
    );
    for x in [-1.44, -1.36, 0.66, 0.74] {
        b.block(Throw, [x, FLOOR + 0.0285, 38.75], [0.045, 0.002, 1.97]);
    }
    put(b, [0.62, 0.95, BACK - 0.03], -FRAC_PI_2, |b| {
        art(b, 0., 0., 0., 1.0, 0.72)
    });
    pendant(b, [-0.35, 1.93, 38.55], 0.62, 0.21);
    pendant(b, [DINING[0], 1.93, 41.9], 0.62, 0.17);
    floor_lamp(b, spot(LAMP));
    drapes(b);
    basket(b, spot(BASKET));
    put(b, spot(PLANT), 0., |b| plant(b, 0.15, 0.95));
}
/// Floor, walls and what holds the roof up.
#[cfg(test)]
fn shell(b: &mut Builder) {
    let (side, back, front) = (SIDE + THICK, BACK + THICK, FRONT - THICK);
    // From one end of the porch to the back, and the beams and logs below.
    let deck = |b: &mut Builder, y: f32, [x, z0, z1]: [f32; 3]| {
        let corner = |y| [[-x, y, z0], [x, y, z0], [-x, y, z1], [x, y, z1]];
        flat(b, Teak, corner(y), [0., 1., 0.]);
        flat(b, Teak, corner(y - 0.06), [0., -1., 0.])
    };
    deck(b, BOARDS, [WIDE, PORCH, front]);
    deck(b, FLOOR, [SIDE, FRONT, BACK]);
    for x in [-3.3, 0., 3.3] {
        b.rounded(Beam, [x, -0.72, 38.8], [0.16, 0.22, 8.7], 0.012, 0.);
        for z in [34.75, 37.6, 40.4, 42.9] {
            b.turned(Beam, [x, -0.83, z], &[[0.125, -2.87], [0.115, 0.]], 14);
        }
    }
    for z in [34.45, 36.7, 39., 41., 43.1] {
        b.rounded(Beam, [0., -0.71, z], [7.04, 0.2, 0.1], 0.012, 0.);
    }
    for x in [-1., 1.] {
        b.rounded(Beam, [x * 3.5, -0.62, 35.5], [0.05, 0.16, 2.3], 0.01, 0.);
        b.rounded(Beam, [x * 3.38, -0.6, 39.9], [0.06, 0.26, 6.6], 0.01, 0.);
    }
    b.rounded(
        Beam,
        [0., FLOOR - 0.01, front + 0.06],
        [2. * DOOR, 0.05, 0.2],
        0.012,
        0.,
    );

    let door = [-DOOR, DOOR, FLOOR, 1.6];
    let [a, c, low, high] = FRONTS;
    let holes = [door, [-c, -a, low, high], [a, c, low, high]];
    let (out, within) = ([0., 0., -1.], [0., 0., 1.]);
    wall(
        b,
        Slats,
        |x, y| [x, y, front],
        out,
        [-side, side, BOARDS, EAVES],
        &holes,
    );
    wall(
        b,
        Chalk,
        |x, y| [x, y, FRONT],
        within,
        [-SIDE, SIDE, FLOOR, EAVES],
        &holes,
    );
    wall(
        b,
        Slats,
        |x, y| [x, y, back],
        within,
        [-side, side, -0.6, ceiling(side)],
        &[REAR],
    );
    wall(
        b,
        Chalk,
        |x, y| [x, y, BACK],
        out,
        [-SIDE, SIDE, FLOOR, EAVES],
        &[REAR],
    );
    for (k, hole) in [(-1., LEFT), (1., RIGHT)] {
        let top = ceiling(side);
        wall(
            b,
            Slats,
            |z, y| [k * side, y, z],
            [k, 0., 0.],
            [front, back, -0.6, top],
            &[hole],
        );
        wall(
            b,
            Chalk,
            |z, y| [k * SIDE, y, z],
            [-k, 0., 0.],
            [FRONT, BACK, FLOOR, EAVES],
            &[hole],
        );
        // The back's gable, inside and out. The front's is of glass.
        for (m, z, wide, n) in [(Slats, back, side, 1.), (Chalk, BACK, SIDE, -1.)] {
            let low = ceiling(wide);
            let corners = [
                [k * wide, low, z],
                [0., low, z],
                [k * wide, low, z],
                [0., RIDGE, z],
            ];
            flat(b, m, corners, [0., 0., n])
        }
        // Posts at the corners, and a skirting board inside.
        for z in [front + 0.02, back - 0.02] {
            b.rounded(
                Beam,
                [k * (side - 0.02), 0.63, z],
                [0.17, 2.42, 0.17],
                0.012,
                0.,
            );
        }
        b.rounded(
            Beam,
            [k * (SIDE - 0.012), FLOOR + 0.06, 39.9],
            [0.03, 0.12, 6.2],
            0.006,
            0.,
        );
        let long = SIDE - DOOR - 0.1;
        for (x, z, w) in [
            (k * (DOOR + 0.1 + long / 2.), FRONT + 0.012, long),
            (k * SIDE / 2., BACK - 0.012, SIDE),
        ] {
            b.rounded(Beam, [x, FLOOR + 0.06, z], [w, 0.12, 0.03], 0.006, 0.);
        }
        let middle = [k * (a + c) / 2., (low + high) / 2., (FRONT + front) / 2.];
        put(b, middle, 0., |b| window(b, [c - a, high - low], [3, 2]));
        // The frame of the door.
        for z in [front - 0.012, FRONT + 0.012] {
            b.rounded(
                Beam,
                [k * (DOOR + 0.045), 0.57, z],
                [0.1, 2.14, 0.03],
                0.006,
                0.,
            );
        }
        b.block(
            Beam,
            [k * (DOOR + 0.004), 0.55, (FRONT + front) / 2.],
            [0.03, 2.1, THICK],
        );
    }
    b.block(
        Beam,
        [0., 1.604, (FRONT + front) / 2.],
        [2. * DOOR, 0.03, THICK],
    );
    for z in [front - 0.014, FRONT + 0.014] {
        b.rounded(
            Beam,
            [0., 1.65, z],
            [2. * DOOR + 0.24, 0.1, 0.034],
            0.006,
            0.,
        );
    }
    let hang = |b: &mut Builder, at: Point, turn: f32, [from, to, low, high]: [f32; 4], panes| {
        put(b, at, turn, |b| window(b, [to - from, high - low], panes))
    };
    let mid = |a: f32, c: f32| (a + c) / 2.;
    hang(
        b,
        [
            -SIDE - THICK / 2.,
            mid(LEFT[2], LEFT[3]),
            mid(LEFT[0], LEFT[1]),
        ],
        FRAC_PI_2,
        LEFT,
        [3, 2],
    );
    hang(
        b,
        [
            SIDE + THICK / 2.,
            mid(RIGHT[2], RIGHT[3]),
            mid(RIGHT[0], RIGHT[1]),
        ],
        -FRAC_PI_2,
        RIGHT,
        [2, 2],
    );
    hang(
        b,
        [
            mid(REAR[0], REAR[1]),
            mid(REAR[2], REAR[3]),
            BACK + THICK / 2.,
        ],
        PI,
        REAR,
        [3, 2],
    );
    // The door, which stands open: boards with two braces and a small window.
    let x = -DOOR - 0.03;
    b.rounded(
        Panel,
        [x, 0.53, FRONT + 0.55],
        [0.042, 2.04, 1.04],
        0.008,
        0.,
    );
    for y in [-0.28, 0.6, 1.34] {
        b.rounded(
            Panel,
            [x + 0.028, y, FRONT + 0.55],
            [0.022, 0.13, 0.98],
            0.006,
            0.,
        );
    }
    bar(
        b,
        Panel,
        [x + 0.027, -0.2, FRONT + 0.12],
        [x + 0.027, 0.53, FRONT + 0.98],
        [0.018, 0.11],
    );
    b.rounded(
        Bronze,
        [x + 0.05, 0.5, FRONT + 0.97],
        [0.012, 0.2, 0.045],
        0.005,
        0.,
    );
    b.tube(
        Bronze,
        [0., 1., 0.],
        &[
            ([x + 0.05, 0.53, FRONT + 0.97], 0.008),
            ([x + 0.095, 0.53, FRONT + 0.97], 0.008),
            ([x + 0.105, 0.53, FRONT + 0.955], 0.008),
            ([x + 0.105, 0.53, FRONT + 0.86], 0.007),
            ([x + 0.105, 0.53, FRONT + 0.859], 0.001),
        ],
        10,
    );
}
#[cfg(test)]
fn roof(b: &mut Builder) {
    let (front, back) = (FRONT - THICK, BACK + THICK);
    let [near, far] = ROOF;
    let out = REACH + 0.04;
    for k in [-1., 1.] {
        let slope = |x: f32, up: f32, z: f32| [k * x, ceiling(x) + up, z];
        let plane =
            |b: &mut Builder, m, [x0, x1]: [f32; 2], [z0, z1]: [f32; 2], up: f32, n: f32| {
                let corners = [
                    slope(x0, up, z0),
                    slope(x1, up, z0),
                    slope(x0, up, z1),
                    slope(x1, up, z1),
                ];
                flat(b, m, corners, [0., n, 0.])
            };
        // Its boards from below: over the porch, the room and past the back.
        for z in [[near, front], [front, FRONT], [FRONT, BACK], [back, far]] {
            plane(b, Oak, [0., SIDE], z, 0., -1.)
        }
        for z in [[near, front], [front, back], [back, far]] {
            plane(b, Oak, [SIDE + THICK, REACH], z, 0., -1.)
        }
        for z in [[near, front], [back, far]] {
            plane(b, Oak, [SIDE, SIDE + THICK], z, 0., -1.)
        }
        // Sheets of metal with a standing seam between two of them.
        plane(b, Bent, [0., out], [near - 0.04, far + 0.04], DEEP, 1.);
        let sheets = 16;
        for i in 0..=sheets {
            let z = near + (far - near) * i as f32 / sheets as f32;
            bar(
                b,
                Bent,
                slope(0.03, DEEP + 0.015, z),
                slope(out, DEEP + 0.015, z),
                [0.022, 0.035],
            )
        }
        for z in [near - 0.02, far + 0.02] {
            bar(
                b,
                Beam,
                slope(0., DEEP / 2. - 0.02, z),
                slope(out, DEEP / 2. - 0.02, z),
                [0.035, 0.2],
            )
        }
        let at = slope(REACH + 0.02, DEEP / 2., (near + far) / 2.);
        b.rounded(Beam, at, [0.035, 0.18, far - near], 0.006, 0.);
        // Rafters, in the room and over the porch.
        for z in [
            near + 0.12,
            front + THICK / 2.,
            38.4,
            40.1,
            41.8,
            back - THICK / 2.,
        ] {
            let end = if (FRONT..BACK).contains(&z) {
                SIDE
            } else {
                REACH
            };
            bar(
                b,
                Beam,
                slope(0., -0.07, z),
                slope(end, -0.07, z),
                [0.11, 0.15],
            )
        }
        // What the walls carry, and what carries the porch.
        b.rounded(
            Beam,
            [k * (SIDE - 0.02), EAVES - 0.05, 39.9],
            [0.13, 0.15, 6.2],
            0.012,
            0.,
        );
        b.rounded(Beam, [k * 3.4, 1.72, 35.25], [0.15, 0.17, 2.75], 0.012, 0.);
        for x in [3.4, 1.05] {
            let y = if x > 3. { 1.64 } else { 1.86 };
            b.rounded(
                Beam,
                [k * x, (y + BOARDS) / 2., PORCH + 0.05],
                [0.13, y - BOARDS, 0.13],
                0.012,
                0.,
            );
        }
        let brace = |x: f32| {
            [
                [k * x, 1.35, PORCH + 0.05],
                [k * (x - 0.5), 1.86, PORCH + 0.05],
            ]
        };
        let [a, c] = brace(3.36);
        bar(b, Beam, a, c, [0.07, 0.09]);
        // Between the panes in the gable.
        for x in [0.9, 1.8] {
            let y = [EAVES + 0.08, ceiling(x) - 0.1];
            let z = front + THICK / 2.;
            bar(b, Beam, [k * x, y[0], z], [k * x, y[1], z], [0.05, 0.05])
        }
    }
    b.rounded(
        Beam,
        [0., RIDGE - 0.13, (near + far) / 2.],
        [0.15, 0.24, far - near - 0.1],
        0.012,
        0.,
    );
    b.rounded(
        Bent,
        [0., RIDGE + DEEP + 0.02, (near + far) / 2.],
        [0.24, 0.05, far - near + 0.1],
        0.015,
        0.,
    );
    // Beams across, with a post up to the ridge on each.
    for z in [front + THICK / 2., 38.4, 40.1, 41.8] {
        b.rounded(
            Beam,
            [0., EAVES + 0.03, z],
            [2. * SIDE, 0.18, 0.14],
            0.012,
            0.,
        );
        b.rounded(
            Beam,
            [0., (EAVES + RIDGE) / 2., z],
            [0.12, RIDGE - EAVES, 0.11],
            0.012,
            0.,
        );
    }
    b.rounded(Beam, [0., 1.93, PORCH + 0.05], [6.5, 0.17, 0.14], 0.012, 0.);
    b.rounded(Beam, [0., 2.95, PORCH + 0.05], [0.11, 1.9, 0.1], 0.012, 0.);
}
/// The rails, a bench, wood and lights.
#[cfg(test)]
fn porch(b: &mut Builder) {
    let y = |h: f32| BOARDS + h;
    for k in [-1., 1.] {
        for (h, thick) in [
            (0.95, [0.05, 0.09]),
            (0.62, [0.035, 0.05]),
            (0.3, [0.035, 0.05]),
        ] {
            let [t, w] = thick;
            b.rounded(Beam, [k * 2.2, y(h), PORCH + 0.05], [2.3, t, w], 0.01, 0.);
            b.rounded(Beam, [k * 3.44, y(h), 35.55], [w, t, 2.2], 0.01, 0.);
        }
        // Lanterns on either side of the door.
        let at = [k * 0.83, 1.12, FRONT - THICK];
        b.rounded(
            Metal,
            [at[0], at[1], at[2] - 0.012],
            [0.09, 0.26, 0.024],
            0.008,
            0.,
        );
        b.rounded(
            Metal,
            [at[0], at[1] + 0.13, at[2] - 0.07],
            [0.13, 0.018, 0.14],
            0.006,
            0.,
        );
        b.rounded(
            Metal,
            [at[0], at[1] - 0.09, at[2] - 0.07],
            [0.1, 0.014, 0.11],
            0.005,
            0.,
        );
        drum(b, Led, [at[0], at[1] - 0.08, at[2] - 0.07], 0.032, 0.17);
        for (dx, dz) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
            let p = [at[0] + dx * 0.043, at[1] + 0.02, at[2] - 0.07 + dz * 0.047];
            b.block(Metal, p, [0.007, 0.22, 0.007])
        }
    }
    // Small bulbs on a cord that hangs from post to post.
    for (from, to) in [(-3.35, -1.05), (-1.05, 1.05), (1.05, 3.35)] {
        let hang = |t: f32| {
            let x = from + (to - from) * t;
            [x, 1.8 - 0.6 * t * (1. - t), PORCH - 0.03]
        };
        let path: Vec<_> = (0..=12).map(|i| (hang(i as f32 / 12.), 0.0045)).collect();
        b.tube(Metal, [0., 0., 1.], &path, 5);
        for i in 0..5 {
            let [x, y, z] = hang((i as f32 + 0.5) / 5.);
            b.turned(
                Metal,
                [x, y - 0.035, z],
                &[[0.011, 0.], [0.011, 0.035], [0.001, 0.036]],
                8,
            );
            let bulb = [
                [0.001, -0.052],
                [0.014, -0.047],
                [0.021, -0.03],
                [0.018, -0.01],
                [0.01, 0.],
            ];
            b.turned(Led, [x, y - 0.035, z], &bulb, 10);
        }
    }
    let bench = [BENCH[0], BOARDS, BENCH[1]];
    let sat = |b: &mut Builder| {
        for z in [-0.17, -0.02, 0.13] {
            b.rounded(Plank, [0., 0.42, z], [1.5, 0.035, 0.135], 0.01, 0.);
        }
        for z in [0.55, 0.72, 0.89] {
            b.rounded(
                Plank,
                [0., z, 0.245 + (z - 0.42) * 0.12],
                [1.5, 0.12, 0.028],
                0.008,
                0.,
            );
        }
        for x in [-0.62, 0.62] {
            bar(b, Beam, [x, 0., -0.18], [x, 0.6, -0.18], [0.055, 0.055]);
            bar(b, Beam, [x, 0., 0.2], [x, 0.94, 0.33], [0.055, 0.055]);
            b.rounded(Beam, [x, 0.375, 0.], [0.05, 0.07, 0.42], 0.008, 0.);
            b.rounded(Plank, [x, 0.62, 0.02], [0.075, 0.03, 0.5], 0.01, 0.);
        }
    };
    seated(b, 2, |b| put(b, bench, 0., sat));
    put(b, [WOOD[0], BOARDS, WOOD[1]], 0., |b| {
        for x in [-0.72, 0.72] {
            for z in [-0.12, 0.12] {
                b.rounded(Beam, [x, 0.45, z], [0.05, 0.9, 0.05], 0.008, 0.);
            }
        }
        for z in [-0.12, 0.12] {
            b.rounded(Beam, [0., 0.06, z], [1.5, 0.05, 0.05], 0.008, 0.);
        }
        stack(b, [0., 0.09, 0.], [10, 5], 0.36)
    });
    for (x, z, high) in [(-3.1, 34.8, 0.7), (3.1, 34.82, 0.85)] {
        put(b, [x, BOARDS, z], x, |b| plant(b, 0.15, high))
    }
}
/// Split logs that lie on each other along z, so many to a row.
#[cfg(test)]
fn stack(b: &mut Builder, [x, y, z]: Point, [wide, rows]: [usize; 2], long: f32) {
    let r = 0.068;
    for j in 0..rows {
        for i in 0..wide - j % 2 {
            let odd = ((i * 7 + j * 13) as f32 * 2.3).sin();
            let at = x + (i as f32 - (wide - j % 2) as f32 / 2. + 0.5) * 2. * r;
            let up = y + r * (1. + 1.74 * j as f32);
            let r = r * (0.93 + 0.06 * odd);
            log(b, [at, up, z + 0.015 * odd], r, long)
        }
    }
}
/// One log along z: its bark, and the wood at its ends.
#[cfg(test)]
fn log(b: &mut Builder, [x, y, z]: Point, r: f32, long: f32) {
    let end = |k: f32| [x, y, z + k * long / 2.];
    b.tube(Beam, [1., 0., 0.], &[(end(-1.), r), (end(1.), r)], 9);
    for k in [-1., 1.] {
        b.grid(Plank, [9, 1], |i, j| {
            let (s, c) = (i as f32 * TAU / 9.).sin_cos();
            let r = if j == 0 { r } else { 0. };
            let [x, y, z] = end(k);
            ([x + r * s, y + r * c, z], [0., 0., k], 1.)
        })
    }
}
/// A sofa or an armchair for so many.
#[cfg(test)]
fn seat(b: &mut Builder, many: usize) {
    let w = 0.78 * many as f32;
    let cushion = Builder::rounded_mesh::<4>;
    b.rounded(Plank, [0., 0.2, 0.02], [w + 0.14, 0.1, 0.78], 0.015, 0.);
    for x in [-1., 1.] {
        for z in [-0.32, 0.36] {
            b.turned(
                Plank,
                [x * (w / 2. + 0.02), 0., z],
                &[[0.02, 0.], [0.032, 0.16]],
                12,
            );
        }
        cushion(
            b,
            Mist,
            [x * (w / 2. + 0.09), 0.4, 0.02],
            [0.2, 0.42, 0.86],
            0.085,
            0.,
        );
    }
    cushion(b, Mist, [0., 0.5, 0.38], [w + 0.34, 0.66, 0.2], 0.09, 0.08);
    for i in 0..many {
        let x = (i as f32 - (many as f32 - 1.) / 2.) * 0.78;
        cushion(b, Mist, [x, 0.34, -0.06], [0.77, 0.2, 0.74], 0.075, 0.);
        cushion(b, Mist, [x, 0.6, 0.235], [0.74, 0.42, 0.19], 0.085, 0.16);
    }
    if many == 1 {
        return;
    }
    // Pillows in the corners, where they leave room to sit.
    b.pillow(
        Clay,
        [-0.72, 0.58, -0.02],
        [0.36, 0.36],
        [0.07, 0.05],
        [1.2, 1.],
    );
    b.pillow(
        Jade,
        [0.73, 0.57, 0.],
        [0.34, 0.34],
        [0.065, 0.05],
        [1.2, -0.95],
    );
    // A blanket over the back.
    b.surface(Throw, [16, 18], false, |i, j| {
        let u = i as f32 / 16.;
        let fold = 0.004 * (u * 23.).sin();
        // Up the back, over it and down the front.
        let t = j as f32 / 18. * 1.15 - 0.575;
        let (h, d) = if t.abs() < 0.17 {
            let (s, c) = (t / 0.17 * FRAC_PI_2).sin_cos();
            (0.74 + (0.108 + fold) * c, (0.112 + fold) * -s)
        } else {
            (
                0.74 - (t.abs() - 0.17),
                -(0.112 + fold * (1. + 4. * (t.abs() - 0.17))) * t.signum(),
            )
        };
        ([0.28 - 0.56 * u, h, 0.38 + d + 0.08 * (h - 0.5)], 1.)
    });
}
#[cfg(test)]
fn coffee(b: &mut Builder) {
    let top = [
        [0.02, 0.36],
        [0.33, 0.36],
        [0.365, 0.368],
        [0.375, 0.385],
        [0.37, 0.4],
        [0.355, 0.408],
        [0.355, 0.408],
        [0.001, 0.408],
    ];
    b.turned(Plank, [0.; 3], &top, 48);
    for k in 0..3 {
        let (s, c) = (k as f32 * TAU / 3. + 0.4).sin_cos();
        bar(
            b,
            Beam,
            [0.29 * s, 0., 0.29 * c],
            [0.17 * s, 0.365, 0.17 * c],
            [0.045, 0.045],
        )
    }
    mug(b, [0.14, 0.408, -0.12], Clay);
    put(b, [-0.08, 0.408, 0.08], 0.5, |b| {
        b.rounded(Jade, [0., 0.014, 0.], [0.15, 0.028, 0.21], 0.003, 0.);
        b.block(Linen, [0.004, 0.014, 0.], [0.147, 0.02, 0.204]);
    });
}
#[cfg(test)]
fn mug(b: &mut Builder, [x, y, z]: Point, m: Material) {
    let edges = [
        [0.03, 0.],
        [0.037, 0.005],
        [0.041, 0.03],
        [0.041, 0.078],
        [0.0395, 0.082],
        [0.037, 0.079],
        [0.036, 0.062],
        [0.001, 0.062],
    ];
    b.turned(m, [x, y, z], &edges, 24);
    let handle: Vec<_> = (0..=8)
        .map(|k| {
            let (s, c) = (k as f32 / 8. * PI).sin_cos();
            ([x - 0.038 - 0.026 * s, y + 0.045 + 0.022 * c, z], 0.0055)
        })
        .collect();
    b.tube(m, [0., 0., 1.], &handle, 8);
}
/// A low chest of planks with three drawers, on short legs, that the
/// television stands on.
#[cfg(test)]
fn chest(b: &mut Builder) {
    let [w, d, h] = CHESTS;
    for x in [-w + 0.05, w - 0.05] {
        for z in [-d + 0.05, d - 0.05] {
            b.rounded(Beam, [x, 0.05, z], [0.045, 0.1, 0.045], 0.006, 0.);
        }
    }
    b.rounded(
        Plank,
        [0., h / 2. + 0.03, 0.006],
        [2. * w - 0.02, h - 0.1, 2. * d - 0.02],
        0.008,
        0.,
    );
    b.rounded(
        Plank,
        [0., h - 0.014, 0.],
        [2. * w, 0.028, 2. * d],
        0.01,
        0.,
    );
    let wide = (2. * w - 0.05) / 3.;
    for k in -1..=1 {
        let x = k as f32 * wide;
        let front = -d + 0.004;
        b.rounded(
            Plank,
            [x, h / 2. + 0.025, front],
            [wide - 0.012, h - 0.135, 0.02],
            0.006,
            0.,
        );
        b.rounded(
            Bronze,
            [x, h / 2. + 0.09, front - 0.018],
            [0.13, 0.012, 0.014],
            0.005,
            0.,
        );
    }
    // The foot of the television.
    b.rounded(Metal, [0., h + 0.006, 0.], [0.46, 0.012, 0.2], 0.005, 0.);
    b.block(Metal, [0., h + 0.05, 0.07], [0.09, 0.1, 0.03]);
}
/// Books and what else has gathered on five shelves.
#[cfg(test)]
fn shelf(b: &mut Builder) {
    let (w, h, d) = (0.86, 1.92, 0.3);
    for x in [-1., 1.] {
        b.rounded(
            Plank,
            [x * (w / 2. - 0.014), h / 2., 0.],
            [0.028, h, d],
            0.004,
            0.,
        );
    }
    b.block(
        Plank,
        [0., h / 2., d / 2. - 0.008],
        [w - 0.03, h - 0.02, 0.014],
    );
    for i in 0..6 {
        let y = 0.07 + i as f32 * 0.366;
        b.rounded(
            Plank,
            [0., y, -0.004],
            [w - 0.05, 0.026, d - 0.02],
            0.004,
            0.,
        );
        if i == 5 {
            break;
        }
        let y = y + 0.013;
        match i {
            1 => jar(b, 0.22, y, 0.),
            3 => vase(b, -0.24, y, 0.),
            4 => mug(b, [0.3, y, -0.02], Stone),
            _ => {}
        }
        let (from, to) = [
            (-0.38, 0.36),
            (-0.38, 0.04),
            (-0.12, 0.38),
            (-0.06, 0.38),
            (-0.38, 0.12),
        ][i];
        let mut x: f32 = from;
        let mut k = i * 5;
        while x < to {
            let odd = (k as f32 * 3.7 + 1.).sin();
            let (thick, high) = (0.034 + 0.012 * odd, 0.235 + 0.04 * (k as f32 * 2.1).sin());
            let at = [x + thick / 2., y + high / 2., 0.02 + 0.012 * odd];
            b.block(
                [Jade, Clay, Cuff, Throw, Panel][k % 5],
                at,
                [thick, high, 0.2],
            );
            b.block(Linen, at, [thick - 0.008, high + 0.002, 0.192]);
            x += thick + 0.002;
            k += 1
        }
    }
}
/// How high the bed is under its blanket.
#[cfg(test)]
const TOP: f32 = 0.6;
#[cfg(test)]
fn bed(b: &mut Builder) {
    let (w, d) = (1.6, 2.06);
    // Its frame, with a head of three boards against the wall.
    for x in [-1., 1.] {
        b.rounded(
            Plank,
            [x * (w / 2. + 0.02), 0.28, 0.],
            [0.045, 0.2, d],
            0.01,
            0.,
        );
        b.rounded(
            Plank,
            [x * (w / 2. + 0.02), 0.56, d / 2. - 0.03],
            [0.08, 1.12, 0.08],
            0.012,
            0.,
        );
        b.rounded(
            Plank,
            [x * (w / 2. + 0.02), 0.26, 0.02 - d / 2.],
            [0.08, 0.52, 0.08],
            0.012,
            0.,
        );
    }
    b.rounded(Plank, [0., 0.33, 0.02 - d / 2.], [w, 0.26, 0.04], 0.01, 0.);
    for y in [0.62, 0.8, 0.98] {
        b.rounded(Plank, [0., y, d / 2. - 0.03], [w, 0.165, 0.036], 0.01, 0.);
    }
    b.rounded_mesh::<3>(Linen, [0., 0.43, 0.], [w - 0.03, 0.3, d - 0.12], 0.06, 0.);
    for (x, turn) in [(-0.39, 0.06), (0.4, -0.05)] {
        b.pillow(
            Pillow,
            [x, 0.65, 0.68],
            [0.7, 0.48],
            [0.12, 0.08],
            [0.32, turn],
        );
        b.pillow(
            Pillow,
            [x * 0.97, 0.76, 0.84],
            [0.66, 0.46],
            [0.11, 0.07],
            [1.0, -turn],
        );
    }
    b.pillow(
        Clay,
        [0.02, 0.76, 0.6],
        [0.42, 0.4],
        [0.075, 0.06],
        [0.95, 0.1],
    );
    // Bedding over both sides, turned back before the pillows, and a throw.
    spread(b, Cuff, [-0.985, 0.42], 0.0, 0.115);
    spread(b, Linen, [0.22, 0.44], 0.022, 0.105);
    spread(b, Throw, [-0.86, -0.32], 0.016, 0.125);
}
/// Cloth across the bed from one place along it to another, so far over it, that
/// hangs so far down at the sides.
#[cfg(test)]
fn spread(b: &mut Builder, m: Material, [from, to]: [f32; 2], over: f32, hang: f32) {
    const ROLL: f32 = 0.07;
    let half = 0.83;
    let rows = 14;
    b.surface(m, [44, rows], false, |i, j| {
        let (z, end) = match j {
            0 => (from, -0.02),
            1 => (from, -0.003),
            j if j == rows - 1 => (to, -0.003),
            j if j == rows => (to, -0.02),
            _ => (
                from + 0.006 + (to - from - 0.012) * (j - 2) as f32 / (rows - 4) as f32,
                0.,
            ),
        };
        let over = over + end;
        let side = if i <= 22 { -1. } else { 1. };
        let k = i.min(44 - i);
        let fold = (z * 17. + side).sin() * 0.6 + (z * 31.).sin() * 0.4;
        let at = if k < 10 {
            // Up from the hem, then round the edge.
            let (turn, down) = if k < 5 {
                (0., 1. - k as f32 / 5.)
            } else {
                ((k - 5) as f32 / 5. * FRAC_PI_2, 0.)
            };
            let (s, c) = turn.sin_cos();
            let out = (ROLL + over + 0.012 * fold * down) * c;
            [
                side * (half - ROLL + out),
                TOP - ROLL + (ROLL + over) * s - down * (hang + 0.012 * fold),
                z,
            ]
        } else {
            let u = (k - 10) as f32 / 12. - 1.;
            let x = -side * u * (half - ROLL);
            let puff = (1. - u.powi(4))
                * (0.028 + 0.012 * (5.3 * x + 3.1 * z).sin() * (4.7 * z - 1.9 * x).cos());
            [x, TOP + over + puff, z]
        };
        (at, 1.)
    });
}
#[cfg(test)]
fn nightstand(b: &mut Builder) {
    b.rounded(Plank, [0., 0.47, 0.], [0.46, 0.03, 0.44], 0.008, 0.);
    b.rounded(Plank, [0., 0.36, 0.01], [0.4, 0.19, 0.38], 0.008, 0.);
    b.rounded(Plank, [0., 0.36, -0.185], [0.36, 0.15, 0.02], 0.006, 0.);
    b.turned(
        Bronze,
        [0., 0.36, -0.213],
        &[[0.012, -0.012], [0.016, 0.], [0.012, 0.012], [0.001, 0.014]],
        12,
    );
    for x in [-1., 1.] {
        for z in [-1., 1.] {
            b.rounded(
                Plank,
                [x * 0.18, 0.14, z * 0.16],
                [0.04, 0.28, 0.04],
                0.006,
                0.,
            );
        }
    }
    let foot = [
        [0.075, 0.],
        [0.08, 0.008],
        [0.05, 0.02],
        [0.075, 0.07],
        [0.07, 0.12],
        [0.025, 0.17],
        [0.012, 0.19],
        [0.012, 0.24],
    ];
    b.turned(Clay, [0.07, 0.485, 0.05], &foot, 28);
    shade(b, [0.07, 0.7, 0.05], 0.12, 0.17);
    books(b, -0.06, 0.485, -0.02);
}
/// A lampshade that glows, bound at both ends.
#[cfg(test)]
fn shade(b: &mut Builder, [x, y, z]: Point, r: f32, h: f32) {
    b.turned(Led, [x, y, z], &[[r, 0.], [r * 0.82, h]], 32);
    for (r, y) in [(r, y), (r * 0.82, y + h - 0.006)] {
        b.turned(
            Bronze,
            [x, y, z],
            &[
                [r + 0.001, 0.],
                [r + 0.003, 0.],
                [r + 0.003, 0.006],
                [r + 0.001, 0.006],
            ],
            32,
        );
    }
}
#[cfg(test)]
fn dining(b: &mut Builder) {
    let top = [
        [0.02, 0.7],
        [0.38, 0.7],
        [0.412, 0.706],
        [0.42, 0.72],
        [0.416, 0.735],
        [0.405, 0.74],
        [0.405, 0.74],
        [0.001, 0.74],
    ];
    b.turned(Plank, [0.; 3], &top, 48);
    let leg = [
        [0.24, 0.],
        [0.24, 0.02],
        [0.1, 0.05],
        [0.05, 0.1],
        [0.045, 0.5],
        [0.07, 0.62],
        [0.13, 0.7],
    ];
    b.turned(Beam, [0.; 3], &leg, 28);
    vase(b, 0.05, 0.74, 0.14);
    for (x, z) in [(-0.2, -0.12), (0.22, -0.1)] {
        let plate = [
            [0.07, 0.],
            [0.1, 0.006],
            [0.128, 0.017],
            [0.129, 0.02],
            [0.123, 0.02],
            [0.09, 0.009],
            [0.001, 0.008],
        ];
        b.turned(Stone, [x, 0.74, z], &plate, 36);
    }
    mug(b, [0.12, 0.74, -0.24], Jade);
}
/// A round seat on three legs.
#[cfg(test)]
fn milking(b: &mut Builder) {
    let top = [
        [0.01, 0.42],
        [0.14, 0.42],
        [0.165, 0.428],
        [0.17, 0.442],
        [0.164, 0.455],
        [0.15, 0.46],
        [0.15, 0.46],
        [0.001, 0.456],
    ];
    b.turned(Plank, [0.; 3], &top, 32);
    for k in 0..3 {
        let (s, c) = (k as f32 * TAU / 3.).sin_cos();
        bar(
            b,
            Beam,
            [0.16 * s, 0., 0.16 * c],
            [0.09 * s, 0.425, 0.09 * c],
            [0.034, 0.034],
        );
        let turn = |k: f32| {
            let (s, c) = (k * TAU / 3.).sin_cos();
            [0.135 * s, 0.15, 0.135 * c]
        };
        bar(b, Beam, turn(k as f32), turn(k as f32 + 1.), [0.018, 0.022])
    }
}
/// Cupboards under a wooden counter, a sink, and shelves for what is in use.
#[cfg(test)]
fn kitchen(b: &mut Builder) {
    let (w, h, d) = (2.5, 0.86, 0.6);
    const HOLE: [f32; 2] = [0.235, 0.18];
    let [x, z] = [0.02, -0.01];
    b.block(Metal, [0., 0.05, 0.03], [w - 0.02, 0.1, d - 0.08]);
    for i in 0..4 {
        let x = (i as f32 - 1.5) * 0.625;
        // Below the sink it is only a front.
        if (1..=2).contains(&i) {
            b.block(Panel, [x, 0.46, 0.01 - d / 2.], [0.617, 0.72, 0.02]);
        } else {
            b.block(Panel, [x, 0.46, 0.], [0.617, 0.72, d]);
        }
        b.rounded(
            Panel,
            [x, 0.46, -d / 2. - 0.006],
            [0.5, 0.6, 0.014],
            0.004,
            0.,
        );
        pull(b, [x, 0.72, -d / 2. - 0.012], 0.14, 0.03, false);
    }
    let [dw, dd] = HOLE;
    let (l, r, f, k) = (-w / 2. - 0.01, w / 2. + 0.01, -d / 2. - 0.03, d / 2. + 0.02);
    for [x0, x1, z0, z1] in [
        [l, x - dw, f, k],
        [x + dw, r, f, k],
        [x - dw, x + dw, f, z - dd],
        [x - dw, x + dw, z + dd, k],
    ] {
        b.block(
            Plank,
            [(x0 + x1) / 2., h - 0.02, (z0 + z1) / 2.],
            [x1 - x0, 0.04, z1 - z0],
        );
    }
    basin(b, [x, h, z], HOLE);
    tap(b, [x, h, 0.24]);
    // A kettle and a board, and a shelf on either side of the window.
    let at = [-0.86, h, 0.02];
    let pot = [
        [0.085, 0.],
        [0.098, 0.008],
        [0.105, 0.05],
        [0.095, 0.1],
        [0.06, 0.135],
        [0.035, 0.14],
        [0.035, 0.146],
        [0.012, 0.15],
        [0.014, 0.168],
        [0.001, 0.172],
    ];
    b.turned(Metal, at, &pot, 32);
    let spout: Vec<_> = [
        (0.085, 0.07, 0.018),
        (0.12, 0.1, 0.014),
        (0.142, 0.135, 0.011),
    ]
    .map(|(x, y, r)| ([at[0] + x, at[1] + y, at[2]], r))
    .to_vec();
    b.tube(Metal, [0., 0., 1.], &spout, 10);
    let handle: Vec<_> = (0..=10)
        .map(|k| {
            let (s, c) = (k as f32 / 10. * PI).sin_cos();
            ([at[0] + 0.075 * c, at[1] + 0.12 + 0.11 * s, at[2]], 0.007)
        })
        .collect();
    b.tube(Beam, [0., 0., 1.], &handle, 8);
    b.rounded(Plank, [0.85, h + 0.16, 0.27], [0.26, 0.32, 0.02], 0.008, 0.);
    jar(b, 1.05, h, 0.05);
    let side = 0.93;
    for y in [1.32, 1.66] {
        for x in [-side, side] {
            b.rounded(Plank, [x, y, 0.19], [0.5, 0.028, 0.2], 0.005, 0.);
            for k in [-0.18, 0.18] {
                b.block(Metal, [x + k, y - 0.04, 0.27], [0.014, 0.08, 0.012]);
                b.block(Metal, [x + k, y - 0.02, 0.19], [0.014, 0.012, 0.17]);
            }
        }
    }
    for (x, y, m) in [
        (-1.07, 1.334, Stone),
        (-0.94, 1.334, Clay),
        (-0.81, 1.334, Jade),
    ] {
        mug(b, [x, y, 0.18], m)
    }
    let bowl = [
        [0.036, 0.],
        [0.04, 0.008],
        [0.068, 0.024],
        [0.084, 0.05],
        [0.087, 0.056],
        [0.082, 0.056],
        [0.064, 0.028],
        [0.001, 0.013],
    ];
    for (k, x) in [(0, 0.86), (1, 0.86), (2, 0.86)] {
        b.turned(Stone, [x, 1.334 + k as f32 * 0.018, 0.18], &bowl, 28);
    }
    jar(b, -0.98, 1.674, 0.18);
    put(b, [0.98, 1.674, 0.18], 0., |b| plant(b, 0.055, 0.3));
}
/// On a hearth of stone, with a fire behind its glass and a pipe through the
/// roof.
#[cfg(test)]
fn stove(b: &mut Builder) {
    b.rounded(Stone, [0., 0.025, 0.02], [1.2, 0.05, 1.12], 0.014, 0.);
    // Stones on the wall behind it, no two as wide.
    let back = SIDE - STOVE[0];
    for j in 0..9 {
        let y = 0.05 + 0.2 * j as f32;
        let mut x = -0.6;
        let mut k = j * 3;
        while x < 0.6 - 1e-3 {
            let wide = (0.3 + 0.1 * (k as f32 * 2.4 + 0.7).sin()).min(0.6 - x);
            let wide = if 0.6 - x - wide < 0.13 { 0.6 - x } else { wide };
            let out = 0.05 + 0.012 * (k as f32 * 1.9).sin();
            b.rounded(
                Stone,
                [x + wide / 2., y + 0.1, back - out / 2.],
                [wide - 0.008, 0.192, out],
                0.014,
                0.,
            );
            x += wide;
            k += 1
        }
    }
    let y = 0.05;
    for x in [-1., 1.] {
        for z in [-0.17, 0.17] {
            b.turned(
                Metal,
                [x * 0.25, y, z],
                &[[0.03, 0.], [0.02, 0.02], [0.026, 0.15]],
                12,
            );
        }
    }
    b.rounded(Metal, [0., y + 0.16, 0.], [0.64, 0.04, 0.5], 0.01, 0.);
    // Its box, open to the front.
    b.block(Metal, [0., y + 0.44, 0.2], [0.58, 0.54, 0.04]);
    for x in [-1., 1.] {
        b.rounded(
            Metal,
            [x * 0.27, y + 0.44, 0.],
            [0.05, 0.54, 0.44],
            0.01,
            0.,
        );
    }
    b.rounded(Metal, [0., y + 0.73, 0.], [0.66, 0.05, 0.52], 0.014, 0.);
    for (y, h) in [(y + 0.24, 0.12), (y + 0.66, 0.1)] {
        b.rounded(Metal, [0., y, -0.2], [0.5, h, 0.05], 0.008, 0.);
    }
    for x in [-1., 1.] {
        b.rounded(
            Metal,
            [x * 0.215, y + 0.45, -0.2],
            [0.06, 0.34, 0.05],
            0.008,
            0.,
        );
    }
    b.rounded(
        Bronze,
        [0.215, y + 0.45, -0.25],
        [0.016, 0.13, 0.016],
        0.006,
        0.,
    );
    for dy in [-0.045, 0.045] {
        b.block(Bronze, [0.215, y + 0.45 + dy, -0.235], [0.01, 0.01, 0.03]);
    }
    // Lined with what does not shine.
    b.block(Black, [0., y + 0.45, 0.17], [0.5, 0.46, 0.02]);
    for x in [-1., 1.] {
        b.block(Black, [x * 0.24, y + 0.45, -0.005], [0.012, 0.46, 0.33]);
    }
    // Logs on the embers. The flames are the lake's: they move.
    b.block(Flame, [0., y + 0.215, 0.], [0.44, 0.03, 0.3]);
    for (dx, dy, dz, turn) in [
        (-0.07, 0.27, -0.05, 1.45),
        (0.08, 0.27, -0.04, 1.7),
        (0.01, 0.345, -0.02, 1.2),
    ] {
        put(b, [dx, y + dy, dz], turn, |b| log(b, [0.; 3], 0.04, 0.3))
    }
    // The pipe, with a damper, up through the roof to a cap.
    let up = |h: f32| h - FLOOR;
    let hole = ceiling(STOVE[0]);
    b.turned(
        Metal,
        [0., 0., 0.08],
        &[
            [0.1, y + 0.755],
            [0.1, y + 0.78],
            [0.075, y + 0.79],
            [0.075, up(hole) + 0.06],
        ],
        28,
    );
    b.turned(
        Metal,
        [0., 1.45, 0.08],
        &[[0.076, 0.], [0.082, 0.004], [0.082, 0.03], [0.076, 0.034]],
        28,
    );
    b.turned(
        Metal,
        [0., up(hole) - 0.11, 0.08],
        &[[0.076, 0.], [0.17, 0.01], [0.17, 0.02]],
        28,
    );
    b.turned(
        Metal,
        [0., up(hole), 0.08],
        &[[0.13, 0.05], [0.12, 0.32], [0.09, 0.36], [0.09, 1.95]],
        24,
    );
    b.turned(
        Metal,
        [0., up(hole) + 2.02, 0.08],
        &[[0.05, 0.02], [0.17, 0.], [0.17, 0.012], [0.001, 0.09]],
        24,
    );
    for k in 0..4 {
        let (s, c) = (k as f32 * FRAC_PI_2 + 0.6).sin_cos();
        b.block(
            Metal,
            [0.085 * s, up(hole) + 1.98, 0.08 + 0.085 * c],
            [0.012, 0.1, 0.012],
        );
    }
}
/// A lamp on a cord from a beam at `y`.
#[cfg(test)]
fn pendant(b: &mut Builder, [x, y, z]: Point, long: f32, r: f32) {
    let low = y - long;
    b.block(
        Metal,
        [x, y - long / 2. + 0.09, z],
        [0.008, long - 0.18, 0.008],
    );
    let edges = [
        [r, 0.],
        [r + 0.003, 0.004],
        [r * 0.86, 0.06],
        [r * 0.55, 0.115],
        [r * 0.25, 0.145],
        [0.03, 0.155],
        [0.028, 0.19],
        [0.001, 0.195],
    ];
    b.turned(Metal, [x, low, z], &edges, 36);
    // Bright inside, which is all that shines.
    b.grid(Led, [36, 1], |i, j| {
        let (s, c) = (i as f32 * TAU / 36.).sin_cos();
        let r = if j == 0 { r - 0.008 } else { 0. };
        ([x + r * s, low + 0.012, z + r * c], [0., -1., 0.], 1.)
    });
}
#[cfg(test)]
fn floor_lamp(b: &mut Builder, [x, y, z]: Point) {
    b.turned(
        Metal,
        [x, y, z],
        &[
            [0.13, 0.],
            [0.132, 0.008],
            [0.12, 0.018],
            [0.02, 0.026],
            [0.011, 0.04],
            [0.011, 1.36],
        ],
        28,
    );
    shade(b, [x, y + 1.33, z], 0.17, 0.24);
}
/// Curtains drawn back from the windows, on rails.
#[cfg(test)]
fn drapes(b: &mut Builder) {
    let rail = |b: &mut Builder, from: Point, to: Point, side: Point| {
        b.tube(
            Metal,
            side,
            &[(from, 0.001), (from, 0.012), (to, 0.012), (to, 0.001)],
            10,
        )
    };
    let [a, c, _, high] = FRONTS;
    let z = FRONT + 0.115;
    for k in [-1., 1.] {
        rail(
            b,
            [k * (a - 0.2), high + 0.16, z],
            [k * (c + 0.22), high + 0.16, z],
            [0., 0., 1.],
        );
        for x in [a - 0.05, c + 0.1] {
            drape(
                b,
                [k * x, FLOOR + 0.03, z],
                0.26,
                high + 0.15 - FLOOR,
                false,
            )
        }
    }
    let [a, c, _, high] = REAR;
    let z = BACK - 0.1;
    rail(
        b,
        [a - 0.2, high + 0.13, z],
        [c + 0.24, high + 0.13, z],
        [0., 0., 1.],
    );
    for x in [a - 0.1, c + 0.13] {
        drape(b, [x, 0.42, z], 0.22, high + 0.12 - 0.42, true)
    }
}
#[cfg(test)]
fn drape(b: &mut Builder, [x, y, z]: Point, w: f32, h: f32, turned: bool) {
    let n = if turned { -1. } else { 1. };
    b.grid(Curtain, [48, 4], |i, j| {
        let (u, up) = (i as f32 / 48. - 0.5, j as f32 / 4.);
        // Gathered above, and a little wider below.
        let wide = w * (1.12 - 0.12 * up);
        let (s, c) = (u * TAU * 5. + 0.4 * up).sin_cos();
        let deep = 0.028 * (1.1 - 0.35 * up);
        let steep = deep * c * TAU * 5. / wide;
        let long = (1. + steep * steep).sqrt();
        (
            [x + u * wide, y + h * up, z + deep * s],
            [-steep * n / long, 0., n / long],
            1.,
        )
    });
}
/// Wood for tonight.
#[cfg(test)]
fn basket(b: &mut Builder, [x, y, z]: Point) {
    // Coils up its side, a rim, and the inside.
    let mut weave = vec![[0.16, 0.]];
    for k in 0..23 {
        let up = k as f32 / 22.;
        let bulge = if k % 2 == 0 { 0. } else { 0.007 };
        weave.push([0.178 + 0.036 * (up * 2.2).sin() + bulge, 0.008 + 0.236 * up])
    }
    weave.extend([
        [0.217, 0.25],
        [0.217, 0.264],
        [0.2, 0.264],
        [0.19, 0.2],
        [0.17, 0.04],
    ]);
    weave.push([0.001, 0.03]);
    b.turned(Pad, [x, y, z], &weave, 32);
    for (k, [dx, dz]) in [[-0.08, 0.02], [0.05, 0.07], [0.04, -0.07], [-0.03, -0.1]]
        .into_iter()
        .enumerate()
    {
        let lean = [0.05 - dx * 0.5, 0.36 + 0.03 * k as f32, -dz * 0.4];
        let from = [x + dx, y + 0.05, z + dz];
        let to: Point = std::array::from_fn(|i| from[i] + lean[i]);
        b.tube(Beam, [0., 0., 1.], &[(from, 0.045), (to, 0.045)], 9);
        b.tube(
            Plank,
            [0., 0., 1.],
            &[
                (to, 0.045),
                (std::array::from_fn(|i| to[i] + lean[i] * 0.004), 0.001),
            ],
            9,
        );
    }
}
/// Leaves that arch out of a pot this wide, and how high they get.
#[cfg(test)]
fn plant(b: &mut Builder, pot: f32, high: f32) {
    let k = pot / 0.15;
    let rim = 0.27 * k;
    let edges = [
        [0.1, 0.],
        [0.112, 0.01],
        [0.142, 0.21],
        [0.152, 0.215],
        [0.152, 0.27],
        [0.138, 0.27],
        [0.134, 0.22],
    ]
    .map(|[r, h]| [r * k, h * k]);
    b.turned(Clay, [0.; 3], &edges, 28);
    b.disc(Soil, [0., rim - 0.035 * k, 0.], 0.136 * k, 20);
    let many = 19;
    for i in 0..many {
        let a = i as f32 / many as f32;
        let (s, c) = (i as f32 * 2.4).sin_cos();
        let long = high * (0.55 + 0.45 * a);
        b.grid(Leaf, [2, 6], |i, j| {
            let u = j as f32 / 6.;
            let d = (i as f32 - 1.) * high * 0.075 * (u * PI).sin().max(0.04);
            let r = long * (0.75 - 0.35 * a) * u;
            let h = long * (u * (1.7 - 0.5 * a) - u * u * (0.95 - 0.1 * a));
            (
                [
                    r * c - d * s,
                    rim - 0.04 * k + h - d.abs() * 0.4,
                    r * s + d * c,
                ],
                [-c * 0.4, 0.8, -s * 0.4],
                1.,
            )
        });
    }
}
