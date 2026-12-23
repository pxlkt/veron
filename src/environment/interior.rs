//! The rooms' light and materials, and the cabin's at Stillwater. How light
//! spreads in them was worked out beforehand, for each kind of light: see
//! world/bake.rs. Here the kinds are added up for the time of day and the house
//! lights, whenever those change.
use super::{FRAME, Room, Sky, World, hall::Standing, splash::Splash, world::PRINTS};
use crate::vulkan::{Geometry, Gpu, Image, Kernel, Texture, View};
use anyhow::{Context, Result};
use std::{sync::Arc, thread::JoinHandle, time::Instant};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

/// Pixels across a material's picture.
const TILE: u32 = 1024;
/// Across the pictures of the light, of where it comes from, and of each part
/// of the room all round.
const LIGHT: u32 = 2048;
const AROUND: u32 = 256;
const HEAVENS: [u32; 2] = [2048; 2];
/// Toward the setting sun over the city: SUNS in world/light.rs, level.
const WEST: [f32; 2] = [-0.584, -0.811];

macro_rules! room {
    ($name:literal, $light:tt, $film:tt, $way:tt) => {
        room!($name, $light, $film, $way, [])
    };
    ($name:literal, $light:tt, $film:tt, $way:tt, [$($print:literal),*]) => {
        Files {
            mesh: include_bytes!(concat!("../../rooms/", $name, "/mesh.gz")),
            prints: &[$([
                include_bytes!(concat!("../../rooms/", $name, "/print-", $print, ".jpg")),
                include_bytes!(concat!("../../rooms/", $name, "/print-", $print, "-relief.jpg")),
            ]),*],
            light: files!($name, "light", $light),
            film: files!($name, "light", $film),
            way: files!($name, "way", $way),
            around: files!($name, "around", $way),
        }
    };
}
macro_rules! files {
    ($name:literal, $kind:literal, [$($k:literal),*]) => {
        &[$(($k, include_bytes!(concat!("../../rooms/", $name, "/", $kind, "-", $k, ".jpg")))),*]
    };
}
type Bytes = &'static [u8];
/// What scripts/rooms.sh wrote, by kind of light.
struct Files {
    mesh: Bytes,
    /// What is printed for this world alone, as MATERIALS.
    prints: &'static [[Bytes; 2]],
    light: &'static [(usize, Bytes)],
    /// The film's, from the screen of each of its parts.
    film: &'static [(usize, Bytes)],
    way: &'static [(usize, Bytes)],
    around: &'static [(usize, Bytes)],
}
static CINEMA: Files = room!("cinema", [2, 3], [4], [2, 3]);
/// The cabin at Stillwater.
static CABIN: Files = room!("cabin", [0, 1, 2, 3], [4, 5], [0, 1, 2, 3]);
static PENTHOUSE: Files = room!("penthouse", [0, 1, 2, 3], [4, 5, 6], [0, 1, 2, 3]);
static WAVE_POOL: Files = room!(
    "wave-pool",
    [0, 1, 2, 3],
    [4],
    [0, 1, 2, 3],
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]
);
/// Kinds of light but for the film's.
const GROUPS: usize = 4;

macro_rules! material {
    ($($name:literal),*) => {
        [$([
            include_bytes!(concat!("../../rooms/materials/", $name, ".jpg")),
            include_bytes!(concat!("../../rooms/materials/", $name, "-relief.jpg")),
        ]),*]
    };
}
/// As Layer in world/finish.rs.
static MATERIALS: [[Bytes; 2]; 15] = material![
    "velvet", "leather", "quilt", "carpet", "walnut", "parquet", "deck", "plaster", "linen",
    "teddy", "wool", "concrete", "marble", "metal", "leaf"
];

/// A square picture as RGBA.
struct Square {
    size: u32,
    rgba: Vec<u8>,
}
impl Square {
    /// Repeats, or stops, beyond its edges.
    fn fit(self, size: u32) -> Self {
        let mut now = self;
        while now.size > size {
            now = now.halved()
        }
        while now.size < size {
            now = now.doubled()
        }
        now
    }
    fn halved(&self) -> Self {
        let (n, half) = (self.size as usize, self.size as usize / 2);
        let mut rgba = Vec::with_capacity(half * half * 4);
        for y in 0..half {
            for x in 0..half {
                for c in 0..4 {
                    let at = |i: usize, j: usize| {
                        u32::from(self.rgba[((2 * y + j) * n + 2 * x + i) * 4 + c])
                    };
                    rgba.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8)
                }
            }
        }
        Self {
            size: half as u32,
            rgba,
        }
    }
    /// Smoothly, as a picture that repeats.
    fn doubled(&self) -> Self {
        let n = self.size as usize;
        let mut rgba = Vec::with_capacity(n * n * 16);
        for y in 0..2 * n {
            // A pixel is three parts what it is in and one part the next.
            let (j, k) = (y / 2, (y / 2 + if y % 2 == 0 { n - 1 } else { 1 }) % n);
            for x in 0..2 * n {
                let (i, h) = (x / 2, (x / 2 + if x % 2 == 0 { n - 1 } else { 1 }) % n);
                for c in 0..4 {
                    let at = |x: usize, y: usize| u32::from(self.rgba[(y * n + x) * 4 + c]);
                    rgba.push(
                        ((9 * at(i, j) + 3 * (at(h, j) + at(i, k)) + at(h, k) + 8) / 16) as u8,
                    )
                }
            }
        }
        Self {
            size: self.size * 2,
            rgba,
        }
    }
}
fn decode(jpeg: &[u8]) -> Result<([u32; 2], Vec<u8>)> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    let rgba = decoder.decode().map_err(|e| anyhow::anyhow!("{e:?}"))?;
    let size = decoder.dimensions().context("no size")?;
    Ok(([size.0 as u32, size.1 as u32], rgba))
}
fn square(jpeg: &[u8]) -> Result<Square> {
    let ([size, high], rgba) = decode(jpeg)?;
    anyhow::ensure!(size == high && size.is_power_of_two(), "not square");
    Ok(Square { size, rgba })
}

/// The colors and the reliefs of these materials, each a stack of pictures to
/// be repeated. `small` has them as the browser does. It waits, for a thread of
/// its own.
pub fn stacks(
    g: &Arc<Gpu>,
    layers: &[u8],
    prints: &[[Bytes; 2]],
    small: bool,
) -> Result<[Arc<Image>; 2]> {
    let size = TILE >> u32::from(small);
    let unpacked = std::thread::scope(|scope| {
        let one = |kind: usize, layer: u8| {
            let picture = match layer.checked_sub(PRINTS) {
                Some(own) => prints[own as usize][kind],
                None => MATERIALS[layer as usize][kind],
            };
            scope.spawn(move || Ok(square(picture)?.fit(size).rgba))
        };
        let all = [0, 1].map(|kind| {
            let threads: Vec<_> = layers.iter().map(|&l| one(kind, l)).collect();
            threads.into_iter()
        });
        all.map(|threads| threads.map(join).collect::<Result<Vec<_>>>())
    });
    let [colors, reliefs] = unpacked;
    Ok([
        Image::pictures(g, [size; 2], &colors?, true)?,
        Image::pictures(g, [size; 2], &reliefs?, true)?,
    ])
}
fn join<T>(t: std::thread::ScopedJoinHandle<Result<T>>) -> Result<T> {
    t.join()
        .map_err(|_| anyhow::anyhow!("a picture was lost"))?
}

/// What never changes.
struct Parts {
    geometry: Arc<Geometry>,
    water: Option<Arc<Geometry>>,
    /// Colors and reliefs, a layer for each material of the room.
    materials: [Arc<Image>; 2],
    light: [Arc<Image>; GROUPS],
    films: Vec<Arc<Image>>,
    way: [Arc<Image>; GROUPS],
    around: [Arc<Image>; GROUPS],
    /// How the water of its pool moves: src/ripples.glsl.
    ripples: Arc<Image>,
}
/// The moments in rooms/ripples.jpg, in rows of 8, as scripts/water.py made them.
fn ripples(g: &Arc<Gpu>, small: bool) -> Result<Arc<Image>> {
    const MANY: usize = 64;
    let all = square(include_bytes!("../../rooms/ripples.jpg"))?;
    let (wide, one) = (all.size as usize, all.size as usize / 8);
    let moments = (0..MANY).map(|k| {
        let rows = (0..one).flat_map(|y| {
            let at = ((k / 8 * one + y) * wide + k % 8 * one) * 4;
            &all.rgba[at..at + one * 4]
        });
        let moment = Square {
            size: one as u32,
            rgba: rows.copied().collect(),
        };
        moment.fit(one as u32 >> u32::from(small)).rgba
    });
    let moments: Vec<_> = moments.collect();
    Image::pictures(g, [one as u32 >> u32::from(small); 2], &moments, true)
}
impl Parts {
    fn load(g: &Arc<Gpu>, world: World, small: bool) -> Result<Self> {
        let files = match world {
            World::Cinema => &CINEMA,
            World::Penthouse => &PENTHOUSE,
            World::Lake => &CABIN,
            World::WavePool => &WAVE_POOL,
        };
        let (geometry, layers) = Geometry::room(g, files.mesh)?;
        let water = world.plan().ground.pool.as_ref().map(|pool| {
            let (vertices, indices) = pool.net();
            Geometry::new(g, &vertices, &indices).map(Arc::new)
        });
        let water = water.transpose()?;
        let shrink = u32::from(small);
        let blank = Image::pictures(g, [1, 1], &[vec![0; 4]], false)?;
        std::thread::scope(|scope| {
            // Pictures take longest to unpack, so each has a thread.
            let one = |jpeg: Bytes, size: Option<u32>| {
                scope.spawn(move || -> Result<Arc<Image>> {
                    let (size, rgba) = match size {
                        Some(size) => {
                            let s = square(jpeg)?.fit(size);
                            ([s.size; 2], s.rgba)
                        }
                        None => decode(jpeg)?,
                    };
                    Image::pictures(g, size, &[rgba], false)
                })
            };
            let kinds = |files: &[(usize, Bytes)], size: Option<u32>| {
                let mut all: [_; GROUPS] = std::array::from_fn(|_| None);
                for &(k, jpeg) in files {
                    all[k] = Some(one(jpeg, size))
                }
                all
            };
            let light = kinds(files.light, Some(LIGHT >> shrink));
            let way = kinds(files.way, Some(LIGHT >> (1 + shrink)));
            let around = kinds(files.around, None);
            let films: Vec<_> = (files.film.iter())
                .map(|&(_, jpeg)| one(jpeg, Some(LIGHT >> shrink)))
                .collect();
            let materials = scope.spawn(|| stacks(g, &layers, files.prints, small));
            let ripples = water.is_some().then(|| scope.spawn(|| ripples(g, small)));
            let wait = |all: [Option<_>; GROUPS]| -> Result<[Arc<Image>; GROUPS]> {
                let mut out = [(); GROUPS].map(|_| blank.clone());
                for (out, t) in out.iter_mut().zip(all) {
                    if let Some(t) = t {
                        *out = join(t)?
                    }
                }
                Ok(out)
            };
            Ok(Self {
                geometry: Arc::new(geometry),
                water,
                materials: join(materials)?,
                light: wait(light)?,
                films: films.into_iter().map(join).collect::<Result<_>>()?,
                way: wait(way)?,
                around: wait(around)?,
                ripples: ripples.map_or(Ok(blank.clone()), join)?,
            })
        })
    }
}
/// What its light is worked out for.
fn moment(sky: &Sky, room: &Room) -> [f32; 3] {
    [room.time, sky.shade, room.part as f32]
}
/// Unpacking the pictures takes a moment, on a thread of its own.
enum Ready {
    Loading(Option<JoinHandle<Result<Parts>>>),
    Here(Box<Parts>),
}
pub struct Interior {
    world: World,
    ready: Ready,
    /// The light there is now, where it comes from, and what is all round.
    light: Texture,
    way: Texture,
    around: Texture,
    heavens: Texture,
    /// What stirs its pool, of which revision that is, and how many drops it has.
    splash: Texture,
    stirred: Option<u64>,
    drops: u32,
    /// The time, the house lights and the part with the film that they were
    /// drawn for, and when.
    last: Option<([f32; 3], Instant)>,
}
macro_rules! kernel {
    ($name:literal, $words:literal, $inputs:literal) => {
        Kernel::new::<$words>(
            include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".spv")),
            $inputs,
        )
    };
}
impl Interior {
    /// `small` has all pictures at half their size, as the browser does.
    pub fn new(g: &Arc<Gpu>, world: World, small: bool) -> Result<Self> {
        let size = LIGHT >> u32::from(small);
        // The cabin stands under the lake's own sky.
        let above = world != World::Lake && world.has_daylight();
        // As `tiles` in room.glsl has them.
        let parts = match world {
            World::Cinema => 1,
            World::Penthouse => 3,
            World::Lake => 2,
            _ => world.file().expect("it is a file").light.hearts.len() as u32,
        };
        let mut heavens = Texture::new(g, if above { HEAVENS } else { [1; 2] })?;
        if above {
            heavens.run(kernel!("heavens", 2, 0), &[], &WEST.map(f32::to_bits))?
        } else {
            heavens.clear()?
        }
        // One pixel of still water.
        let mut splash = Texture::new(g, [1; 2])?;
        splash.upload(&[128, 128, 128, 0])?;
        let loading = {
            let g = g.clone();
            std::thread::Builder::new()
                .name("room".into())
                .spawn(move || Parts::load(&g, world, small))?
        };
        Ok(Self {
            world,
            ready: Ready::Loading(Some(loading)),
            light: Texture::new(g, [size; 2])?,
            way: Texture::new(g, [size / 2; 2])?,
            around: Texture::shrinking(g, [AROUND * parts, AROUND])?,
            heavens,
            splash,
            stirred: None,
            drops: 0,
            last: None,
        })
    }
    pub fn update(&mut self, sky: &Sky) -> Result<()> {
        if let Ready::Loading(thread) = &mut self.ready {
            let Some(done) = thread.take_if(|t| t.is_finished()) else {
                return Ok(());
            };
            let parts = done.join().map_err(|_| anyhow::anyhow!("no room"))??;
            self.ready = Ready::Here(Box::new(parts))
        }
        let Ready::Here(parts) = &self.ready else {
            return Ok(());
        };
        let Some(room) = sky.room else {
            return Ok(());
        };
        let now = moment(sky, &room);
        if let Some((was, at)) = self.last {
            let same = was.iter().zip(&now).all(|(a, b)| (a - b).abs() < 1e-3);
            if same || at.elapsed() < FRAME {
                return Ok(());
            }
        }
        let all = [&mut self.light, &mut self.way, &mut self.around];
        for t in all {
            if !t.ready()? {
                return Ok(());
            }
        }
        let params = [self.world as u32, now[0].to_bits(), now[1].to_bits()];
        let light: Vec<_> = parts
            .light
            .iter()
            // A file has all of its screens in one.
            .chain([parts.films.get(room.part).unwrap_or(&parts.films[0])])
            .collect();
        (self.light).draw(kernel!("room-light", 3, 5), &light, &params)?;
        let way: Vec<_> = parts.light.iter().chain(&parts.way).collect();
        (self.way).draw(kernel!("room-way", 3, 8), &way, &params)?;
        let around: Vec<_> = parts.around.iter().collect();
        (self.around).draw(kernel!("room-round", 3, 4), &around, &params)?;
        self.last = Some((now, Instant::now()));
        Ok(())
    }
    /// Its water is stirred like this now.
    pub fn stir(&mut self, splash: &Splash) -> Result<()> {
        if self.stirred == Some(splash.revision) {
            return Ok(());
        }
        let size = splash.picture_size();
        if self.splash.size != size {
            self.splash = self.light.another(size)?
        } else if !self.splash.ready()? {
            return Ok(());
        }
        self.splash.upload(&splash.picture())?;
        self.stirred = Some(splash.revision);
        self.drops = splash.drops();
        Ok(())
    }
    pub fn standing(&self) -> Option<Standing> {
        let (Ready::Here(parts), Some(_)) = (&self.ready, self.last) else {
            return None;
        };
        let view = |t: &Texture| View::new(t.image().expect("drawn just now"));
        let [colors, reliefs] = parts.materials.clone();
        Some(Standing {
            geometry: parts.geometry.clone(),
            water: parts.water.clone(),
            drops: self.drops,
            views: vec![
                view(&self.light),
                view(&self.way),
                view(&self.around),
                View::repeated(colors),
                View::repeated(reliefs),
                view(&self.heavens),
                View::repeated(parts.ripples.clone()),
                view(&self.splash),
            ],
            house: None,
        })
    }
    #[cfg(test)]
    pub fn whole(&mut self, sky: &Sky) -> Result<()> {
        loop {
            self.update(sky)?;
            let room = sky.room.context("no room")?;
            if self.last.is_some_and(|l| l.0 == moment(sky, &room)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2))
        }
        for t in [
            &mut self.light,
            &mut self.way,
            &mut self.around,
            &mut self.heavens,
            &mut self.splash,
        ] {
            t.wait()?
        }
        Ok(())
    }
}
