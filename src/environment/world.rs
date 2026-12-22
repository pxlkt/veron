//! A world stands in the layout's world frame, as the environment does:
//! snap turns and Face me carry it round and lean it. Its static geometry is
//! built once on the compositor, shared by both eyes and by screenshot
//! cameras.
use crate::avatar::figure::Rest;
use crate::vulkan::{Geometry, Gpu, Vertex};
use anyhow::Result;
use std::{
    ops::Range,
    sync::{Arc, LazyLock},
};
mod cinema;
#[cfg(test)]
mod export;
mod penthouse;
#[cfg(test)]
mod penthouse_tests;
use crate::geom::{Matrix, Pose};

/// A flat picture in model coordinates. Radians, in the order used by
/// Pose::aimed, followed by a roll about the picture normal.
#[derive(Clone, Copy)]
pub struct Screen {
    pub center: Point,
    pub half: [f32; 2],
    pub angles: Point,
}
impl Screen {
    pub fn pose(self) -> Matrix {
        let [yaw, pitch, roll] = self.angles;
        let pose = Pose(Pose::aimed(self.center, yaw, pitch));
        let normal = pose.axis(2);
        pose.about(self.center, normal, roll)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum World {
    Cinema,
    Deck,
    Living,
    Bedroom,
}
impl World {
    pub const ALL: [Self; 4] = [Self::Cinema, Self::Deck, Self::Living, Self::Bedroom];
    pub fn name(self) -> &'static str {
        match self {
            Self::Cinema => "The Marquee",
            Self::Deck => "Penthouse Deck",
            Self::Living => "Living Room",
            Self::Bedroom => "Bedroom",
        }
    }
    pub fn plan(self) -> &'static Plan {
        static CINEMA: LazyLock<Plan> = LazyLock::new(cinema::plan);
        static LIVING: LazyLock<Plan> = LazyLock::new(penthouse::living);
        static BEDROOM: LazyLock<Plan> = LazyLock::new(penthouse::bedroom);
        static DECK: LazyLock<Plan> = LazyLock::new(penthouse::plan);
        match self {
            Self::Deck => &DECK,
            Self::Living => &LIVING,
            Self::Bedroom => &BEDROOM,
            Self::Cinema => &CINEMA,
        }
    }
    pub fn in_penthouse(self) -> bool {
        matches!(self, Self::Deck | Self::Living | Self::Bedroom)
    }
    pub fn screen(self) -> Screen {
        match self {
            Self::Cinema => Screen {
                // Just before the masking, inside the brass and the curtains.
                center: [0., 0.38, -4.1],
                half: [3.35, 3.35 * 9. / 16.],
                angles: [0.; 3],
            },
            Self::Deck => penthouse::SCREEN,
            Self::Living => penthouse::TV,
            Self::Bedroom => penthouse::canopy(),
        }
    }
    /// The viewer in this seat, level and facing the way it does, in model
    /// coordinates.
    pub fn seat_frame(self, seat: usize) -> Matrix {
        let yaw = self.screen().angles[0];
        Pose::aimed(self.plan().seats[seat].eye, yaw, 0.)
    }
    /// Whether the room stays level when the desktop leans back. In bed the
    /// screen is overhead, and it is the viewer who looks up.
    pub fn level(self) -> bool {
        self == Self::Bedroom
    }
    pub fn thumbnail(self) -> &'static [u8] {
        match self {
            Self::Living => include_bytes!("../../thumbnails/Living.png"),
            Self::Bedroom => include_bytes!("../../thumbnails/Bedroom.png"),
            Self::Deck => include_bytes!("../../thumbnails/Deck.png"),
            Self::Cinema => include_bytes!("../../thumbnails/Marquee.png"),
        }
    }
    pub fn build(self, gpu: &Arc<Gpu>) -> Result<Hall> {
        let mesh = self.mesh();
        Ok(Hall {
            geometry: Arc::new(Geometry::new(gpu, &mesh.vertices, &mesh.indices)?),
        })
    }
    fn mesh(self) -> Builder {
        let mut mesh = Builder::default();
        match self {
            Self::Deck | Self::Living | Self::Bedroom => penthouse::build(&mut mesh, self),
            Self::Cinema => cinema::build(&mut mesh, self.plan()),
        }
        mesh
    }
}
/// A world from above. Everything is in meters in the world's own frame,
/// shared by all rooms in the same model.
pub struct Plan {
    /// The perimeter, as a closed line of x and z.
    pub outline: Vec<[f32; 2]>,
    /// What stands under the screen.
    pub stage: Vec<[f32; 2]>,
    /// The floor from the front back: how high it is from each z on.
    pub floors: Vec<[f32; 2]>,
    pub seats: Vec<Seat>,
    /// The seat the world is built round, which is taken at first.
    pub home: usize,
}
/// Whoever walks stays this far from the walls and what stands under the
/// screen.
const CLEAR: f32 = 0.25;
impl Plan {
    /// How high the floor is here. Before the first of it, it goes on.
    pub fn floor(&self, [_, z]: [f32; 2]) -> f32 {
        let here = self.floors.iter().rev().find(|f| f[0] <= z);
        here.unwrap_or(&self.floors[0])[1]
    }
    /// Whether someone can stand here.
    pub fn open(&self, [x, z]: [f32; 2]) -> bool {
        [[CLEAR, 0.], [-CLEAR, 0.], [0., CLEAR], [0., -CLEAR]]
            .map(|[a, b]| [x + a, z + b])
            .iter()
            .all(|&p| within(&self.outline, p) && !within(&self.stage, p))
    }
}
/// Whether a closed line goes round a point.
fn within(line: &[[f32; 2]], [x, z]: [f32; 2]) -> bool {
    let next = line.iter().cycle().skip(1);
    let crossed = |([ax, az], [bx, bz]): (&[f32; 2], &[f32; 2])| {
        (*az > z) != (*bz > z) && x < ax + (z - az) / (bz - az) * (bx - ax)
    };
    line.iter().zip(next).filter(|&v| crossed(v)).count() % 2 == 1
}
pub struct Seat {
    pub row: char,
    /// What it is called along with its row, by tests and who writes them.
    #[cfg_attr(not(test), allow(dead_code))]
    pub number: u8,
    /// Where the eyes of someone in it are.
    pub eye: Point,
    /// What holds the rest of them.
    pub rest: Rest,
    /// The chair from above, in x and z.
    pub shape: Vec<[f32; 2]>,
}
impl Seat {
    /// The middle of the chair and its size, in x and z.
    pub fn middle(&self) -> ([f32; 2], [f32; 2]) {
        let end = |i: usize, pick: fn(f32, f32) -> f32| {
            let all = self.shape.iter().map(|p| p[i]);
            all.reduce(pick).unwrap_or_default()
        };
        let (low, high) = (
            [0, 1].map(|i| end(i, f32::min)),
            [0, 1].map(|i| end(i, f32::max)),
        );
        (
            [0, 1].map(|i| (low[i] + high[i]) / 2.),
            [0, 1].map(|i| high[i] - low[i]),
        )
    }
}
/// A world's geometry on the GPU.
pub struct Hall {
    geometry: Arc<Geometry>,
}
impl Hall {
    pub fn geometry(&self) -> &Arc<Geometry> {
        &self.geometry
    }
}

/// Surface palette in world.vert and penthouse.glsl. The second attribute is the amount of
/// light reaching a vertex, for shadows at seams and under cushions.
#[derive(Clone, Copy)]
#[repr(u8)]
enum Material {
    Velvet,
    Leather,
    Carpet,
    Panel,
    Brass,
    Lamp,
    Curtain,
    Plaster,
    Black,
    Cove,
    Piping,
    Quilt,
    Lens,
    Fluting,
    SkyDome,
    Tower,
    Beacon,
    Teak,
    Metal,
    Stone,
    Linen,
    Jade,
    Leaf,
    Led,
    Oak,
    Slats,
    Bezel,
    Streets,
    Chalk,
    Clay,
    Wool,
    Bronze,
    Print,
    Mist,
    Pad,
    Throw,
    Cuff,
    Pillow,
}
use Material::*;
pub type Point = [f32; 3];
#[derive(Default)]
struct Builder {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    /// Where each seat's chair is among the indices.
    chairs: Vec<Range<u32>>,
    #[cfg(test)]
    patches: Vec<export::Patch>,
}
impl Builder {
    fn grid(
        &mut self,
        material: Material,
        [cols, rows]: [usize; 2],
        point: impl Fn(usize, usize) -> (Point, Point, f32),
    ) {
        let base = self.vertices.len() as u32;
        #[cfg(test)]
        self.patches.push(export::Patch {
            material: material as u8,
            cols,
            rows,
            base_vertex: base,
        });
        let stride = cols as u32 + 1;
        for j in 0..=rows {
            for i in 0..=cols {
                let ([x, y, z], [a, b, c], ao) = point(i, j);
                self.vertices
                    .push([x, y, z, a, b, c, material as u8 as f32, ao]);
                if i < cols && j < rows {
                    let k = base + j as u32 * stride + i as u32;
                    self.indices
                        .extend([k, k + 1, k + stride, k + stride, k + 1, k + stride + 1]);
                }
            }
        }
    }
    fn block(&mut self, m: Material, center: Point, size: Point) {
        self.rounded(m, center, size, 0., 0.);
    }
    /// A padded box, optionally raked back. Project a subdivided box onto
    /// the rounded edges of its core, keeping smooth normals at the seams.
    fn rounded(&mut self, m: Material, center: Point, size: Point, r: f32, rake: f32) {
        self.rounded_mesh::<1>(m, center, size, r, rake);
    }
    fn rounded_mesh<const ARC: usize>(
        &mut self,
        m: Material,
        center: Point,
        size: Point,
        r: f32,
        rake: f32,
    ) {
        let half = size.map(|v| v * 0.5);
        let core = half.map(|h| h - r);
        let steps = if r > 0. { 2 * ARC + 1 } else { 1 };
        for axis in 0..3 {
            for sign in [-1., 1.] {
                self.grid(m, [steps; 2], |i, j| {
                    let mut p = [0.; 3];
                    p[axis] = sign * half[axis];
                    for (a, k) in [((axis + 1) % 3, i), ((axis + 2) % 3, j)] {
                        // Each face supplies half of the quarter-circle.
                        // Mirror the samples so adjoining faces share endpoints.
                        let edge = k.min(steps - k);
                        let offset = if edge == 0 {
                            half[a]
                        } else {
                            core[a]
                                + r * ((ARC - edge) as f32 / ARC as f32
                                    * std::f32::consts::FRAC_PI_4)
                                    .tan()
                        };
                        p[a] = if k <= steps / 2 { -offset } else { offset };
                    }
                    let mut n = [0.; 3];
                    n[axis] = sign;
                    if r > 0. {
                        n = std::array::from_fn(|a| p[a] - p[a].clamp(-core[a], core[a]));
                        let len = crate::geom::dot(n, n).sqrt();
                        n = n.map(|v| v / len);
                        p = std::array::from_fn(|a| p[a].clamp(-core[a], core[a]) + r * n[a]);
                    }
                    let ao = if r > 0. {
                        0.77 + 0.23 * p[1] / half[1]
                    } else {
                        1.
                    };
                    p[2] += p[1] * rake;
                    n[1] -= n[2] * rake;
                    (std::array::from_fn(|a| p[a] + center[a]), n, ao)
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        environment::{Clock, Film, Room},
        geom::{CENTER, Placement, Pose, ZOrder},
        scene::{
            Quad, View, draw,
            tests::{eye, png, world},
        },
        ui::{Desktop, shell::theater::Glow},
        vulkan::{Raster, Texture, Viewport},
    };
    /// The least and the most of `points` along x and z.
    fn bounds(points: impl Iterator<Item = [f32; 2]>) -> [[f32; 2]; 2] {
        points.fold([[f32::INFINITY; 2], [f32::NEG_INFINITY; 2]], |[a, b], p| {
            [
                [a[0].min(p[0]), a[1].min(p[1])],
                [b[0].max(p[0]), b[1].max(p[1])],
            ]
        })
    }
    #[test]
    fn a_plan_is_the_room_it_shows() {
        for world in World::ALL {
            let (plan, mesh) = (world.plan(), world.mesh());
            assert_eq!(mesh.chairs.len(), plan.seats.len());
            assert!(plan.home < plan.seats.len());
            let corner = |i: &u32| -> Point {
                let v = mesh.vertices[*i as usize];
                [v[0], v[1], v[2]]
            };
            let [low, high] = bounds(plan.outline.iter().copied());
            let mut taken = std::collections::BTreeSet::new();
            for (seat, chair) in plan.seats.iter().zip(&mesh.chairs) {
                let chair = &mesh.indices[chair.start as usize..chair.end as usize];
                let points: Vec<_> = chair.iter().map(corner).collect();
                // The chair stands where its seat is drawn, as large.
                let built = bounds(points.iter().map(|p| [p[0], p[2]]));
                let drawn = bounds(seat.shape.iter().copied());
                for (a, b) in built.iter().flatten().zip(drawn.iter().flatten()) {
                    assert!((a - b).abs() < 0.02, "{built:?} {drawn:?}")
                }
                // Whoever sits in it has their eyes over it, in the room.
                let top = points.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
                let [x, y, z] = seat.eye;
                assert!((y - top).abs() < 0.35, "{y} {top}");
                assert!(drawn[0][0] < x && x < drawn[1][0]);
                assert!(drawn[0][1] < z && z < drawn[1][1]);
                for i in 0..2 {
                    assert!(low[i] < drawn[0][i] && drawn[1][i] < high[i])
                }
                // They see all of the screen from the front of it.
                assert!(Pose(Pose(world.screen().pose()).inverse()).apply(seat.eye)[2] > 0.);
                assert!(taken.insert((seat.row, seat.number)))
            }
        }
    }
    // Optional local film still for exporting shots. The default is a
    // warm/cool split to exercise both sides of the light field.
    pub(super) fn frame() -> Result<Vec<u8>> {
        if let Some(path) = std::env::var_os("VERON_FILM") {
            let image = gdk_pixbuf::Pixbuf::from_file_at_scale(path, 1600, 900, false)?
                .add_alpha(false, 0, 0, 0)?;
            return Ok(image.read_pixel_bytes().as_ref().to_vec());
        }
        Ok((0..1600 * 900)
            .flat_map(|i| {
                if i % 1600 < 800 {
                    [255, 120, 20, 255]
                } else {
                    [25, 160, 255, 255]
                }
            })
            .collect())
    }
    #[test]
    #[ignore = "requires Vulkan"]
    fn theater_light_and_parallax() -> Result<()> {
        let gpu = Gpu::new()?;
        let original = frame()?;
        let mut deck_light = vec![];
        for (room, time, label) in [
            (World::Cinema, 0., "bright"),
            (World::Deck, 0., "day"),
            (World::Deck, 1., "sunset"),
            (World::Deck, 2., "night"),
        ] {
            let hall = Arc::new(room.build(&gpu)?);
            let size = [1600, 1000];
            let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
            let mut sky = Clock::default().sky(&Desktop::default(), false);
            sky.shade = 0.36;
            sky.room = Some(Room {
                world: room,
                time,
                amount: 1.,
                frame: sky.frame,
                blink: 0.,
            });
            sky.glow = Some(Glow {
                amount: 0.55,
                ..Default::default()
            });

            let mut levels = vec![];
            for (name, divisor) in [
                (label, 1),
                (
                    if room == World::Cinema {
                        "dark"
                    } else if time == 0. {
                        "day-dark"
                    } else {
                        "night-dark"
                    },
                    18,
                ),
            ] {
                if divisor > 1 && room == World::Deck && time == 1. {
                    continue;
                }
                let mut screen = Texture::new(&gpu, [1600, 900])?;
                let mut pixels = original.clone();
                for p in pixels.as_chunks_mut::<4>().0 {
                    for c in &mut p[..3] {
                        *c /= divisor;
                    }
                }
                screen.upload(&pixels)?;
                let mut film = Film::new(&gpu)?;
                film.texture.wait()?;
                film.update(&screen)?;
                if std::env::var_os("VERON_FILM").is_none() {
                    let swatch = film.texture.pixels()?;
                    let row = &swatch[9 * 32 * 4..];
                    assert!(
                        row[0] > row[2] && row[31 * 4 + 2] > row[31 * 4],
                        "light keeps the film's left and right colours"
                    );
                }
                let picture = room.screen();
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
                scene.room = Some(hall.clone());
                let mut left = None;
                for (angle, yaw, pitch, offset) in [
                    ("seat", 0., -0.045, -0.032),
                    ("reclined", 0., 0.32, -0.032),
                    ("right", 0., -0.045, 0.032),
                    ("aisle", 1.02, -0.28, -0.032),
                    ("back", std::f32::consts::PI, -0.045, -0.032),
                    ("side", 1.92, 0.06, -0.032),
                    ("ceiling", 0., 1.37, -0.032),
                    ("balcony", -0.26, -0.16, -0.032),
                    ("lounge", 1.18, -0.15, -0.032),
                    ("preview", 0.78, -0.17, -0.032),
                ] {
                    let mut at = CENTER;
                    let preview = angle == "preview";
                    if preview
                        && (name != "sunset" || std::env::var_os("VERON_SCENE_DIR").is_none())
                    {
                        continue;
                    }
                    if preview {
                        at[0] = -3.65;
                        at[1] += 0.39;
                        at[2] = 2.6;

                        scene.sky.glow = None;
                    }
                    if angle == "lounge" {
                        if room == World::Cinema {
                            continue;
                        }
                        at[0] = -4.85;
                        at[1] += 0.54;
                        at[2] = 1.85;
                    }
                    if angle == "balcony" {
                        at[0] = 2.02;
                        at[1] += 0.91;
                        at[2] = 3.45;
                    }
                    let view = View {
                        pose: Pose(eye(at, yaw, pitch)).translate_local(offset, 0., 0.),
                        fov: [-1.36, 1.36, 0.85, -0.85],
                    };
                    let picture = if preview { scene.quads.pop() } else { None };
                    draw(&mut viewport, &view, &scene, 0., &[], &[])?;
                    if let Some(quad) = picture {
                        scene.quads.push(quad);
                    }
                    scene.sky = sky;
                    let rgba = viewport.texture.pixels()?;
                    png(&format!("{name}-{angle}"), size, &rgba)?;
                    // Measure reflected light only. The bottom third of the
                    // seated deck view contains the chaise and floor.
                    if (room == World::Cinema && angle == "back")
                        || (room == World::Deck && angle == "seat")
                    {
                        let start = if room == World::Deck {
                            size[0] as usize * 4 * (size[1] * 2 / 3) as usize
                        } else {
                            0
                        };
                        levels.push(
                            rgba[start..]
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .map(|p| p[0] as u64 + p[1] as u64 + p[2] as u64)
                                .sum::<u64>(),
                        );
                    }
                    if angle == "seat" {
                        left = Some(rgba);
                    } else if angle == "right" {
                        assert!(left.as_ref() != Some(&rgba));
                    }
                }
                if divisor == 1 && std::env::var_os("VERON_SCENE_DIR").is_some() {
                    film.texture.wait()?;
                    let start = std::time::Instant::now();
                    for _ in 0..30 {
                        film.at = None;
                        film.update(&screen)?;
                        film.texture.wait()?;
                    }
                    eprintln!(
                        "Swatch including submit and fence: {:.3} ms",
                        start.elapsed().as_secs_f64() * 1000. / 30.
                    );
                    let mut big = Viewport::new(&Raster::new(&gpu, [2900, 3104])?)?;
                    for glow in [None, sky.glow] {
                        scene.sky.glow = glow;
                        let view = crate::scene::tests::view(eye(CENTER, 0., 0.));
                        for frame in 0..2 {
                            let start = std::time::Instant::now();
                            for _ in 0..20 {
                                draw(&mut big, &view, &scene, 0., &[], &[])?;
                                big.texture.wait()?;
                            }
                            if frame == 1 {
                                eprintln!(
                                    "{label} 2900x3104 eye, glow {}: {:.3} ms",
                                    glow.is_some(),
                                    start.elapsed().as_secs_f64() * 50.
                                );
                            }
                        }
                    }
                }
            }
            if room == World::Deck && time != 1. {
                deck_light.push(levels[0].saturating_sub(levels[1]));
            }
            if room == World::Cinema || time == 2. {
                assert!(
                    levels[0] > levels[1] + levels[1] / 10,
                    "seats pick up the screen: {levels:?}"
                );
            }
        }
        assert!(
            deck_light[1] > 5 * deck_light[0],
            "daylight washes out the glow: {deck_light:?}"
        );
        Ok(())
    }
}
