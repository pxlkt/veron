//! A world that is a file: worlds/<name>.json says what is in it, of what, how
//! it is lit and how it sounds. docs/WORLDS.md is about writing one. Nothing
//! here knows any one of them.
use super::{waves::Pool, *};
use crate::{lobby::voice::acoustics::Acoustics, vulkan::Mesh};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    pub name: String,
    /// Whether the time of day can be seen from it, and the sky with it.
    pub sky: bool,
    /// What things are made of. The baker reads it: world/finish.rs.
    pub materials: BTreeMap<String, Stuff>,
    /// What there is more than one of, each standing at 0.
    things: BTreeMap<String, Vec<Shape>>,
    #[cfg_attr(not(test), expect(dead_code, reason = "the baker builds it"))]
    shapes: Vec<Shape>,
    chairs: BTreeMap<String, Chair>,
    seats: Vec<Row>,
    /// The seat taken at first.
    home: usize,
    outline: Vec<[f32; 2]>,
    /// The walls inside it, for its plan: from one end to the other.
    #[serde(default)]
    inside: Vec<[[f32; 2]; 2]>,
    parts: Vec<Place>,
    floors: Vec<Floor>,
    walls: Vec<Area>,
    #[serde(default)]
    pool: Option<Pool>,
    /// What can be taken along from where it lies.
    #[serde(default)]
    pub items: Vec<Item>,
    pub light: Light,
    /// How each part of it sounds.
    pub sounds: Vec<Acoustics>,
}
/// As `Finish` in world/finish.rs, by the names there.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(not(test), expect(dead_code, reason = "the baker reads most of it"))]
pub struct Stuff {
    #[serde(default = "solid")]
    pub kind: String,
    #[serde(default = "plaster")]
    pub layer: String,
    #[serde(default = "tile")]
    pub tile: f32,
    pub tint: [f32; 3],
    #[serde(default)]
    pub metal: f32,
    #[serde(default = "one")]
    pub rough: f32,
    #[serde(default)]
    pub sheen: f32,
    #[serde(default = "long")]
    pub grain: String,
    /// The edges of what is cut out of its layer: see `Finish`.
    #[serde(default)]
    pub cut: Option<[f32; 4]>,
    #[serde(default = "one")]
    pub sheds: f32,
    /// How stained it is, from 0 to 1: `worn` in world/bake.rs.
    #[serde(default)]
    pub wear: f32,
}
fn solid() -> String {
    "Solid".into()
}
fn plaster() -> String {
    "Plaster".into()
}
fn long() -> String {
    "Long".into()
}
fn tile() -> f32 {
    2.
}
fn one() -> f32 {
    1.
}
/// Everything is in meters, and `of` is a material.
#[derive(Deserialize)]
#[serde(tag = "shape", rename_all = "lowercase", deny_unknown_fields)]
enum Shape {
    /// A box about its middle, with edges as round as that, raked back by so
    /// much for each meter it is high.
    Block {
        of: String,
        at: Point,
        size: Point,
        #[serde(default)]
        round: f32,
        #[serde(default)]
        rake: f32,
    },
    /// A flat surface with three of its corners: where it begins, the end of its
    /// first side and that of its second. It is seen from where the second
    /// turns to the first clockwise.
    Sheet { of: String, corners: [Point; 3] },
    /// The radius and height of each edge of something round, from its foot.
    Lathe {
        of: String,
        at: Point,
        edges: Vec<[f32; 2]>,
        #[serde(default = "round")]
        cols: usize,
    },
    /// A pipe through these places, bent softly at each unless it is `straight`.
    Pipe {
        of: String,
        path: Vec<Point>,
        r: f32,
        #[serde(default)]
        straight: bool,
        #[serde(default = "round")]
        cols: usize,
        /// Collars round it: how far apart, how long and how far they stand out.
        #[serde(default)]
        collars: Option<[f32; 3]>,
    },
    /// A ring that lies flat: how far its middle runs from its center, and how
    /// thick it is to either side of that.
    Ring {
        of: String,
        at: Point,
        r: f32,
        thick: f32,
    },
    /// One of the things, or a row of it, turned about its foot. Radians.
    Thing {
        name: String,
        at: Point,
        #[serde(default)]
        turn: f32,
        #[serde(default)]
        tilt: f32,
        #[serde(default = "once")]
        times: usize,
        #[serde(default)]
        step: Point,
    },
}
fn round() -> usize {
    24
}
fn once() -> usize {
    1
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Chair {
    #[cfg_attr(not(test), expect(dead_code, reason = "the baker builds it"))]
    thing: String,
    /// How high the eyes are above the floor of whoever is in it, over its 0.
    eyes: f32,
    rest: Rest,
    /// From above.
    shape: Vec<[f32; 2]>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    chair: String,
    row: char,
    #[serde(default)]
    part: usize,
    /// Each one's place, and how it is turned.
    at: Vec<[f32; 2]>,
    #[serde(default)]
    turn: f32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    #[serde(default)]
    label: Option<(String, [f32; 2])>,
    /// The film is on this one and on all others in the world at once. The one of
    /// the place where someone is, is the one they can point at.
    screen: Screen,
    /// More of them, as sharp but smaller.
    #[serde(default)]
    tvs: Vec<Screen>,
    stage: Vec<[f32; 2]>,
    #[serde(default)]
    area: Option<Area>,
}
/// Something to take along, which is worn round the waist.
#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
#[serde(deny_unknown_fields)]
pub struct Item {
    #[cfg_attr(not(test), expect(dead_code, reason = "a browser knows it by this"))]
    pub name: String,
    /// What the button says to take it, and to put it back.
    pub take: String,
    pub leave: String,
    /// What it looks like, of `things`.
    pub thing: String,
    /// The middle of each pile of them and how wide it is to either side, and
    /// how high they are.
    pub piles: Vec<[f32; 3]>,
    pub high: f32,
    /// How far above the water the eyes of whoever wears it stay.
    #[serde(default)]
    pub floats: Option<f32>,
}
/// See src/room.glsl and world/bake.rs.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(not(test), expect(dead_code, reason = "the shaders have it"))]
pub struct Light {
    /// Two corners of each part, for what shiny things show, and where that is
    /// seen from.
    pub walls: Vec<[Point; 2]>,
    pub hearts: Vec<Point>,
    /// How much of the sun its windows let through, where some of it is
    /// scattered.
    #[serde(default = "one")]
    pub sun: f32,
    /// How much brighter day, dusk, night and lamps are kept than they are.
    pub kept: [f32; 4],
    /// How much of each there is at its time.
    pub much: [f32; 3],
    /// The lamps with the house lights down and up, and how much of that there
    /// is by day, at dusk and by night.
    pub lamps: [f32; 2],
    pub lit: [f32; 3],
    /// How strong the film is then.
    pub film: [f32; 3],
}
/// Files in the order of `World::ALL`, after the worlds that are not one.
static WAVE_POOL: LazyLock<File> = LazyLock::new(|| {
    read(
        include_str!("../../../worlds/wave-pool.json"),
        include_str!("../../../rooms/wave-pool/prints.json"),
    )
});
/// The first of a world's own pictures, among the layers of all materials.
pub const PRINTS: u8 = 64;
/// Where a print is, in pixels of its layer: its corner and its size, or all of
/// it.
#[derive(Deserialize)]
struct Print {
    layer: u8,
    cut: Option<[f32; 4]>,
}
/// Its prints are materials by their names after an @.
fn read(file: &'static str, prints: &'static str) -> File {
    fn parsed<T: serde::de::DeserializeOwned>(file: &'static str) -> T {
        serde_json::from_str(file).unwrap_or_else(|e| panic!("a world cannot be read: {e}"))
    }
    let mut file: File = parsed(file);
    let prints: BTreeMap<String, Print> = parsed(prints);
    file.materials
        .extend(prints.into_iter().map(|(name, print)| {
            let stuff = Stuff {
                kind: solid(),
                layer: format!("Print{}", print.layer),
                tile: 1.,
                // As light as the picture is.
                tint: [0.125; 3],
                metal: 0.,
                rough: 1.,
                sheen: 0.,
                grain: "Whole".into(),
                cut: Some(print.cut.map_or([0., 0., 1., 1.], |[x, y, w, h]| {
                    [x, y, x + w, y + h].map(|v| v / 1024.)
                })),
                sheds: 1.,
                wear: 0.,
            };
            (format!("@{name}"), stuff)
        }));
    file
}
impl World {
    pub fn file(self) -> Option<&'static File> {
        match self {
            Self::WavePool => Some(&WAVE_POOL),
            _ => None,
        }
    }
    pub fn items(self) -> &'static [Item] {
        self.file().map_or(&[], |f| &f.items)
    }
    /// What one of them looks like to whoever has it. Its materials are the
    /// pixels of its picture.
    pub fn item(self, gpu: &Arc<Gpu>, item: &Item) -> Result<Arc<Mesh>> {
        let file = self.own();
        let (corners, indices) = file.mesh(&item.thing);
        let mut skin: Vec<[u8; 4]> = vec![];
        let place: Vec<usize> = (corners.iter())
            .map(|&(_, _, tint)| {
                let [r, g, b] = color(tint);
                let pixel = [r, g, b, 255];
                skin.iter().position(|p| *p == pixel).unwrap_or_else(|| {
                    skin.push(pixel);
                    skin.len() - 1
                })
            })
            .collect();
        let many = skin.len();
        let vertices: Vec<Vertex> = (corners.iter().zip(place))
            .map(|(&([x, y, z], [a, b, c], _), i)| {
                [x, y, z, a, b, c, (i as f32 + 0.5) / many as f32, 0.5]
            })
            .collect();
        let indices: Vec<u16> = indices.into_iter().map(|i| i as u16).collect();
        Mesh::new(
            gpu,
            &vertices,
            &indices,
            skin.as_flattened(),
            [many as u32, 1],
        )
    }
}
/// What something of this tint looks like on whoever has it. It is not lit as
/// the room is, so this is brighter than it.
pub(super) fn color(tint: [f32; 3]) -> [u8; 3] {
    tint.map(|v| (v.powf(1. / 1.8) * 1.25 * 255.).round() as u8)
}
/// Material numbers from here on are places in a file's own list.
pub(super) const OWN: u16 = 96;
impl File {
    pub(super) fn plan(&'static self) -> Plan {
        let mut ground = Ground {
            floors: self.floors.clone(),
            // Nobody walks through chairs, nor what lies in a pile.
            walls: (self.walls.iter().copied())
                .chain(
                    (self.items.iter().flat_map(|i| &i.piles))
                        .flat_map(|&[x, z, r]| strips(&super::round([x, z], r))),
                )
                .collect(),
            water: None,
            pool: self.pool.clone(),
        };
        let seats: Vec<_> = (self.seats.iter())
            .flat_map(|row| row.at.iter().enumerate().map(move |(i, at)| (row, i, *at)))
            .map(|(row, i, [x, z])| {
                let chair = &self.chairs[&row.chair];
                let (s, c) = row.turn.sin_cos();
                Seat {
                    part: row.part,
                    row: row.row,
                    number: i as u8 + 1,
                    eye: [x, ground.floor([x, z]) + chair.eyes, z],
                    yaw: row.turn,
                    rest: chair.rest,
                    shape: (chair.shape.iter())
                        .map(|[a, b]| [x + a * c - b * s, z + a * s + b * c])
                        .collect(),
                }
            })
            .collect();
        ground
            .walls
            .extend(seats.iter().flat_map(|s: &Seat| strips(&s.shape)));
        // The film is on all of them.
        let every: Vec<Screen> = (self.parts.iter())
            .flat_map(|p| std::iter::once(&p.screen).chain(&p.tvs))
            .copied()
            .collect();
        let parts = self.parts.iter().map(|p| Part {
            copies: (every.iter().copied()).filter(|s| *s != p.screen).collect(),
            label: p.label.as_ref().map(|(name, at)| (name.as_str(), *at)),
            screen: p.screen,
            stage: p.stage.clone(),
            across: p.screen.across(),
            area: p.area.unwrap_or(ALL),
            chart: None,
        });
        Plan {
            outline: self.outline.clone(),
            inside: self.inside.clone(),
            parts: parts.collect(),
            seats,
            home: self.home,
            ground,
        }
    }
    /// All that stands in it.
    #[cfg(test)]
    pub(super) fn build(&self, b: &mut Builder, plan: &Plan) {
        for shape in &self.shapes {
            self.shape(b, shape)
        }
        let rows = self.seats.iter().flat_map(|r| r.at.iter().map(move |_| r));
        for (row, seat) in rows.zip(&plan.seats) {
            let chair = &self.chairs[&row.chair];
            let start = b.indices.len() as u32;
            let [x, y, z] = seat.eye;
            self.thing(b, &chair.thing, [x, y - chair.eyes, z], row.turn, 0.);
            b.chairs.push(start..b.indices.len() as u32)
        }
        if self.sky {
            b.block(SkyDome, [0.; 3], [2000.; 3])
        }
    }
    /// One of its things, with the color of each corner beside where it is and
    /// which way that faces.
    pub fn mesh(&self, name: &str) -> (Vec<(Point, Point, [f32; 3])>, Vec<u32>) {
        let mut b = Builder::default();
        self.thing(&mut b, name, [0.; 3], 0., 0.);
        let tints: Vec<_> = self.materials.values().map(|m| m.tint).collect();
        let corner = |v: &Vertex| {
            let &[x, y, z, a, b, c, m, _] = v;
            ([x, y, z], [a, b, c], tints[(m as u16 - OWN) as usize])
        };
        (b.vertices.iter().map(corner).collect(), b.indices)
    }
    fn thing(&self, b: &mut Builder, name: &str, at: Point, turn: f32, tilt: f32) {
        let first = b.vertices.len();
        let Some(shapes) = self.things.get(name) else {
            panic!("{}: there is no thing called {name}", self.name)
        };
        for shape in shapes {
            self.shape(b, shape)
        }
        let ((s, c), (up, level)) = (turn.sin_cos(), tilt.sin_cos());
        let turned = |[x, y, z]: Point| {
            let [y, z] = [y * level - z * up, y * up + z * level];
            [x * c - z * s, y, x * s + z * c]
        };
        for v in &mut b.vertices[first..] {
            let &mut [x, y, z, a, e, f, ..] = v;
            let p = turned([x, y, z]);
            v[..3].copy_from_slice(&[p[0] + at[0], p[1] + at[1], p[2] + at[2]]);
            v[3..6].copy_from_slice(&turned([a, e, f]))
        }
    }
    fn shape(&self, b: &mut Builder, shape: &Shape) {
        let of = |name: &str| {
            let place = self.materials.keys().position(|m| m == name);
            let place = place.unwrap_or_else(|| panic!("{}: nothing is made of {name}", self.name));
            Some(OWN + place as u16)
        };
        // What the builder is told it draws with then does not count.
        const ANY: Material = Material::Plaster;
        match shape {
            Shape::Block {
                of: m,
                at,
                size,
                round,
                rake,
            } => {
                b.own = of(m);
                if *round > 0.03 {
                    b.rounded_mesh::<2>(ANY, *at, *size, *round, *rake)
                } else {
                    b.rounded(ANY, *at, *size, *round, *rake)
                }
            }
            Shape::Sheet { of: m, corners } => {
                b.own = of(m);
                let [from, u, v] = corners;
                let less = |a: &Point| -> Point { std::array::from_fn(|i| a[i] - from[i]) };
                let (u, v) = (less(u), less(v));
                b.surface(ANY, [1, 1], false, |i, j| {
                    let at = |k: usize| from[k] + u[k] * i as f32 + v[k] * j as f32;
                    ([at(0), at(1), at(2)], 1.)
                })
            }
            Shape::Lathe {
                of: m,
                at,
                edges,
                cols,
            } => {
                b.own = of(m);
                b.turned(ANY, *at, edges, *cols)
            }
            Shape::Pipe {
                of: m,
                path,
                r,
                straight,
                cols,
                collars,
            } => {
                b.own = of(m);
                let path = if *straight { path.clone() } else { soft(path) };
                b.pipe(ANY, &path, *r, *cols);
                if let Some([apart, long, out]) = *collars {
                    for (at, way) in along(&path, apart) {
                        let end = |by: f32| std::array::from_fn(|i| at[i] + way[i] * by);
                        b.pipe(ANY, &[end(-long / 2.), end(long / 2.)], r + out, *cols);
                        // Its two rims.
                        for side in [-1., 1.] {
                            b.rim(
                                ANY,
                                end(side * long / 2.),
                                way.map(|v| v * side),
                                [*r, r + out],
                                *cols,
                            )
                        }
                    }
                }
            }
            Shape::Ring {
                of: m,
                at,
                r,
                thick,
            } => {
                b.own = of(m);
                // Down its inside first, where nobody sees the seam.
                let edges: Vec<[f32; 2]> = (0..=20)
                    .map(|i| {
                        let turn = (0.5 + (i % 20) as f32 / 20.) * std::f32::consts::TAU;
                        [r + thick * turn.cos(), thick * turn.sin()]
                    })
                    .collect();
                b.turned(ANY, *at, &edges, 64)
            }
            Shape::Thing {
                name,
                at,
                turn,
                tilt,
                times,
                step,
            } => {
                for i in 0..*times {
                    let at = std::array::from_fn(|k| at[k] + step[k] * i as f32);
                    self.thing(b, name, at, *turn, *tilt)
                }
            }
        }
        b.own = None
    }
}
/// A line that goes through all of these places without a corner (Catmull and Rom).
fn soft(path: &[Point]) -> Vec<Point> {
    const STEPS: usize = 8;
    let last = path.len() - 1;
    let mut out = vec![path[0]];
    for i in 0..last {
        let [a, b, c, d] = [i.saturating_sub(1), i, i + 1, (i + 2).min(last)].map(|k| path[k]);
        out.extend((1..=STEPS).map(|k| {
            let t = k as f32 / STEPS as f32;
            std::array::from_fn(|k| {
                let (p, q) = (c[k] - a[k], d[k] - b[k]);
                let (e, f) = (b[k], c[k]);
                e + t
                    * (p / 2. + t * (3. * (f - e) - p - q / 2. + t * (2. * (e - f) + (p + q) / 2.)))
            })
        }))
    }
    out
}
/// Places on a line that are so far from each other, and which way it goes there.
fn along(path: &[Point], apart: f32) -> Vec<(Point, Point)> {
    let mut out = vec![];
    let mut left = apart / 2.;
    for pair in path.windows(2) {
        let way: Point = std::array::from_fn(|i| pair[1][i] - pair[0][i]);
        let long = crate::geom::dot(way, way).sqrt();
        while left < long {
            let at = std::array::from_fn(|i| pair[0][i] + way[i] * left / long);
            out.push((at, way.map(|v| v / long)));
            left += apart
        }
        left -= long
    }
    out
}

/// What the shaders know of these worlds: src/worlds.glsl.
#[cfg(test)]
fn shaders() -> String {
    let vec = |v: &[f32]| {
        let all: Vec<_> = v.iter().map(|x| format!("{x:?}")).collect();
        format!("vec{}({})", v.len(), all.join(","))
    };
    let mut out = String::from(
        "// Made from worlds/*.json by the tests of world/file.rs, see docs/WORLDS.md.\n\
         // What room.glsl, surface.glsl and waves.glsl ask of a world that is a file.\n",
    );
    let files: Vec<_> = (World::ALL.iter().enumerate())
        .filter_map(|(i, w)| Some((i, w.file()?)))
        .collect();
    let mut each = |what: &str, of: &dyn Fn(&File) -> String, other: &str| {
        out += &format!("{what}{{\n");
        for (i, file) in &files {
            out += &format!("    if(ROOM=={i})return {};\n", of(file))
        }
        out += &format!("    return {other};\n}}\n")
    };
    let part = |all: Vec<Point>| {
        let last = vec(all.last().expect("a part"));
        let but = all.iter().enumerate().take(all.len() - 1);
        but.map(|(i, p)| format!("i=={i}?{}:", vec(p)))
            .collect::<String>()
            + &last
    };
    each(
        "int own_tiles()",
        &|f| f.light.hearts.len().to_string(),
        "1",
    );
    each("bool own_sky()", &|f| f.sky.to_string(), "false");
    each(
        "vec3 own_floor(int i)",
        &|f| part(f.light.walls.iter().map(|w| w[0]).collect()),
        "vec3(0.)",
    );
    each(
        "vec3 own_roof(int i)",
        &|f| part(f.light.walls.iter().map(|w| w[1]).collect()),
        "vec3(0.)",
    );
    each(
        "vec3 own_heart(int i)",
        &|f| part(f.light.hearts.clone()),
        "vec3(0.)",
    );
    // The middle of each part's screen and half its width, and how it is turned
    // and half its height.
    let screen = |of: &dyn Fn(&Screen) -> [f32; 4], f: &File| {
        let all: Vec<_> = f.parts.iter().map(|p| vec(&of(&p.screen))).collect();
        let (last, but) = all.split_last().expect("a part");
        let but = but.iter().enumerate().map(|(i, v)| format!("i=={i}?{v}:"));
        but.collect::<String>() + last
    };
    each(
        "vec4 own_screen(int i)",
        &|f| {
            screen(
                &|s| {
                    let [x, y, z] = s.center;
                    [x, y, z, s.half[0]]
                },
                f,
            )
        },
        "vec4(0.)",
    );
    each(
        "vec4 own_turn(int i)",
        &|f| {
            screen(
                &|s| {
                    let [x, y, z] = s.angles;
                    [x, y, z, s.half[1]]
                },
                f,
            )
        },
        "vec4(0.)",
    );
    // Of day, dusk and night, and of the lamps then.
    let much = |f: &File| {
        let l = &f.light;
        let sky: Point = std::array::from_fn(|i| l.much[i] / l.kept[i]);
        let lamps = l.lit.map(|lit| lit / l.kept[3]);
        format!(
            "vec4(times*{},({:?}+{:?}*house*house)*dot(times,{}))",
            vec(&sky),
            l.lamps[0],
            l.lamps[1] - l.lamps[0],
            vec(&lamps)
        )
    };
    each(
        "vec4 own_amounts(vec3 times,float house)",
        &much,
        "vec4(0.)",
    );
    each("vec3 own_film()", &|f| vec(&f.light.film), "vec3(0.)");
    // Two corners from above. Then its shore, slope and depth, and how high its
    // waves are. Then how long they and their sets take.
    let pool = |of: &dyn Fn(&Pool) -> Vec<f32>, f: &File| {
        f.pool.as_ref().map_or("vec4(0.)".into(), |p| vec(&of(p)))
    };
    each(
        "vec4 pool_area()",
        &|f| pool(&|p| p.area.concat(), f),
        "vec4(0.)",
    );
    each(
        "vec4 pool_floor()",
        &|f| pool(&|p| vec![p.shore, p.slope, p.deep, p.high], f),
        "vec4(0.)",
    );
    each(
        "vec4 pool_waves()",
        &|f| pool(&|p| vec![p.every, p.sets, 0., 0.], f),
        "vec4(0.)",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// VERON_WRITE_WORLDS=1 writes them down again.
    #[test]
    fn the_shaders_know_what_the_files_say() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/worlds.glsl");
        if std::env::var_os("VERON_WRITE_WORLDS").is_some() {
            std::fs::write(path, shaders()).unwrap()
        }
        assert!(
            std::fs::read_to_string(path).unwrap() == shaders(),
            "worlds/ has changed: VERON_WRITE_WORLDS=1 cargo test the_shaders_know"
        )
    }
    #[test]
    fn everything_in_a_file_is_of_something_and_can_be_taken() {
        for world in World::ALL {
            let Some(file) = world.file() else { continue };
            assert_eq!(file.light.walls.len(), file.light.hearts.len());
            assert_eq!(file.sounds.len(), world.plan().parts.len());
            for item in &file.items {
                let (vertices, indices) = file.mesh(&item.thing);
                assert!(!indices.is_empty());
                let wide = vertices.iter().map(|v| v.0[0].hypot(v.0[2]));
                assert!(wide.clone().fold(f32::MAX, f32::min) > 0.2, "no waist fits");
                assert!(wide.fold(0., f32::max) < 0.8)
            }
        }
    }

    /// Pictures of it from its seats and hearts, and from places given as
    /// VERON_LOOK="x y z yaw pitch;...", in VERON_SCENE_DIR.
    #[test]
    #[ignore = "requires Vulkan"]
    fn file_views() -> anyhow::Result<()> {
        use crate::{
            avatar::figure::WAIST,
            environment::{Clock, Film, Hall, Room, world::tests::frame},
            geom::{Placement, ZOrder},
            scene::{Prop, Quad, View, draw, tests::*},
            ui::{Desktop, shell::theater::Glow},
            vulkan::{Raster, Texture, Viewport},
        };
        let gpu = Gpu::new()?;
        let size = [1600, 1000];
        let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
        let mut screen = Texture::new(&gpu, [1600, 900])?;
        screen.upload(&frame()?)?;
        let mut film = Film::new(&gpu)?;
        film.texture.wait()?;
        film.update(&screen)?;
        for place in World::ALL {
            let Some(file) = place.file() else { continue };
            let plan = place.plan();
            let [x, y, z] = plan.seats[plan.home].eye;
            let mut looks = vec![[x, y, z, 0., 0.05], [x, y, z, std::f32::consts::PI, 0.]];
            looks.extend((file.light.hearts.iter()).map(|&[x, y, z]| [x, y, z, 0., 0.]));
            if let Ok(all) = std::env::var("VERON_LOOK") {
                looks = (all.split(';'))
                    .map(|l| {
                        let l: Vec<_> = l.split_whitespace().map(|v| v.parse().unwrap()).collect();
                        l.try_into().unwrap()
                    })
                    .collect()
            }
            let mut hall = Hall::new(&gpu, place)?;
            for (time, name) in [(0., "day"), (1., "sunset"), (2., "night")] {
                if !file.sky && time > 0. {
                    continue;
                }
                let mut sky = Clock::default().sky(&Desktop::default(), false);
                sky.shade = std::env::var("VERON_SHADE").map_or(0.36, |v| v.parse().unwrap());
                sky.glow = Some(Glow {
                    amount: 0.55,
                    ..Default::default()
                });
                sky.room = Some(Room {
                    world: place,
                    part: 0,
                    time,
                    amount: 1.,
                    frame: sky.frame,
                    blink: 0.,
                    drained: 0.,
                    tide: 0.,
                });
                let picture = plan.parts[0].screen;
                let mut scene = world(
                    sky,
                    &film.image(),
                    vec![Quad {
                        image: screen.image().unwrap(),
                        place: Placement::flat(
                            Pose(sky.frame).then(picture.pose()),
                            picture.half.map(|v| 2. * v),
                        ),
                        alpha: 1.,
                        order: ZOrder::Room,
                    }],
                );
                scene.room = Some(hall.whole(&sky, &film, None, false)?);
                for (i, &[x, y, z, yaw, pitch]) in looks.iter().enumerate() {
                    let view = View {
                        pose: Pose(sky.frame).then(eye([x, y, z], yaw, pitch)),
                        fov: [-1.1, 1.1, 0.6875, -0.6875],
                    };
                    let seconds = std::env::var("VERON_TIDE").map_or(1., |v| v.parse().unwrap());
                    // What can be taken along, on someone out in the water and on us.
                    let on = |at: Point, item| Prop {
                        mesh: place.item(&gpu, item).unwrap(),
                        pose: Pose(sky.frame).then(plan.ground.worn(at, WAIST, seconds)),
                    };
                    let out = |[x, z]: [f32; 2]| {
                        let sea = plan.ground.sea([x, z], seconds).map_or(0., |s| s.height);
                        [x, sea + 0.62, z]
                    };
                    let there = [out([2.4, -6.]), out([-3., -3.]), [x, y, z]];
                    let all = file.items.iter().flat_map(|i| there.map(|at| on(at, i)));
                    scene.worn = all.collect();
                    draw(&mut viewport, &view, &scene, seconds, &[], &[])?;
                    png(
                        &format!("{}-{name}-{i}", file.name),
                        size,
                        &viewport.texture.pixels()?,
                    )?
                }
            }
        }
        Ok(())
    }
}
