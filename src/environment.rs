mod hall;
mod interior;
mod valley;
mod world;
use crate::vulkan::{Kernel, Texture};
use anyhow::Result;
pub use hall::{Hall, Standing};
pub use world::{Item, Screen, Seat, World, splash, tide, walk};
impl Texture {
    pub fn environment(
        &mut self,
        scene: crate::environment::Environment,
        time: f32,
        thumbnail: bool,
    ) -> Result<()> {
        self.run(
            Kernel::new::<3>(
                include_bytes!(concat!(env!("OUT_DIR"), "/environment.spv")),
                0,
            ),
            &[],
            &[time.to_bits(), scene as u32, thumbnail as u32],
        )
    }
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[repr(u32)]
pub enum Environment {
    #[default]
    Sclimmer,
    Undertow,
    Orrery,
    Lanterns,
    Black,
    /// The real world, as the headset's cameras see it.
    Passthrough,
}

impl Environment {
    pub const ALL: [Self; 6] = [
        Self::Sclimmer,
        Self::Undertow,
        Self::Orrery,
        Self::Lanterns,
        Self::Black,
        Self::Passthrough,
    ];
    pub fn animated(self) -> bool {
        !matches!(self, Self::Black | Self::Passthrough)
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Sclimmer => "Sclimmer",
            Self::Undertow => "Undertow",
            Self::Orrery => "Orrery",
            Self::Lanterns => "Lanterns",
            Self::Black => "Black",
            Self::Passthrough => "Passthrough",
        }
    }
    /// There is no picture of the real world to be had.
    pub fn thumbnail(self) -> Option<&'static [u8]> {
        Some(match self {
            Self::Sclimmer => include_bytes!("../thumbnails/Sclimmer.png"),
            Self::Undertow => include_bytes!("../thumbnails/Undertow.png"),
            Self::Orrery => include_bytes!("../thumbnails/Orrery.png"),
            Self::Lanterns => include_bytes!("../thumbnails/Lanterns.png"),
            Self::Black => include_bytes!("../thumbnails/Black.png"),
            Self::Passthrough => return None,
        })
    }
}
use crate::{
    geom::{Matrix, Placement, Pose},
    ui::{Desktop, shell::theater::Glow},
    vulkan::{Gpu, Image},
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
/// Environments cross-fade when switched.
const SWITCH: f32 = 0.9;
/// The panorama and the film are redrawn at most this often. Glass only
/// ever shows them blurred.
const FRAME: Duration = Duration::from_millis(32);
/// The theater screen's picture as the light it casts.
pub const FILM: [u32; 2] = [32, 18];

/// A world in place of the ambient sky.
#[derive(Clone, Copy, Debug, PartialEq)]
#[cfg_attr(test, derive(serde::Serialize))]
pub struct Room {
    pub world: World,
    /// Which of its parts the film is on in.
    pub part: usize,
    /// Day, sunset and night at 0, 1 and 2.
    pub time: f32,
    /// How much of the sky it has replaced.
    pub amount: f32,
    /// Where it stands.
    pub frame: Matrix,
    /// How dark it has gone while the seat is changed.
    pub blink: f32,
    /// How much of all color has gone, once they fell out of it.
    pub drained: f32,
    /// The time that waves go by: world/waves.rs.
    pub tide: f32,
}
impl Room {
    pub fn screen(&self) -> Screen {
        self.world.plan().parts[self.part].screen
    }
    /// Where else something on that screen is shown, on other screens.
    pub fn copies(&self, place: Placement) -> impl Iterator<Item = Placement> {
        let (Self { frame, amount, .. }, screen) = (*self, self.screen());
        let on = Pose(place.pose).within(Pose(frame).then(screen.pose()));
        // They are of the room, and none are there before it is.
        let copies = &self.world.plan().parts[self.part].copies;
        copies.iter().filter(move |_| amount > 0.5).map(move |to| {
            let k = (to.half[0] / screen.half[0]).min(to.half[1] / screen.half[1]);
            let mut on = on;
            for row in &mut on {
                row[3] *= k
            }
            Placement {
                pose: Pose(Pose(Pose(frame).then(to.pose())).then(on)).squared(),
                size: place.size.map(|v| v * k),
                curve: place.curve,
            }
        })
    }
}
/// How the environment looks at one moment: which one, how lit, and where
/// it stands. Worked out once a frame; the panorama behind glass and the
/// scene drawn for each eye both follow it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sky {
    pub room: Option<Room>,
    pub environment: Environment,
    /// What it is fading from, while `fade` is below 1.
    pub previous: Environment,
    pub fade: f32,
    /// Brightness, for dimming and the house lights.
    pub shade: f32,
    pub glow: Option<Glow>,
    /// Whether the headset shows the real world where veron has it. Without,
    /// `Passthrough` is black.
    pub real: bool,
    /// The environment's clock.
    pub seconds: f32,
    /// The ground's frame (`Layout::ground`), which the environment is fixed in. The desktop
    /// is carried about inside it.
    pub frame: Matrix,
}
impl Sky {
    pub fn immersion(&self) -> f32 {
        self.room.map_or(0., |r| r.amount)
    }
    /// How much of the way round the real world is seen, from straight ahead.
    /// Behind it the environment before it or after it fades as any does.
    fn open(&self) -> f32 {
        let share = |e, by: f32| {
            if e == Environment::Passthrough {
                by
            } else {
                0.
            }
        };
        let (now, before) = (self.fade, 1. - self.fade);
        (share(self.environment, now) + share(self.previous, before)) * (1. - self.immersion())
    }
    /// Whether the headset's cameras are wanted, seen yet or not.
    pub fn wants_real(&self) -> bool {
        self.environment == Environment::Passthrough && self.immersion() < 1. || self.open() > 0.
    }
    /// Whether a picture of `old` would differ from one of this, were the
    /// environments still.
    pub fn differs(&self, old: &Self) -> bool {
        let still = |sky: &Self| Self {
            seconds: 0.,
            ..*sky
        };
        still(self) != still(old)
    }
    /// Nothing but black, which needs no drawing.
    pub fn dark(&self) -> bool {
        let black = |e: Environment| !e.animated();
        black(self.environment) && (self.fade >= 1. || black(self.previous)) && self.glow.is_none()
    }
    fn lighting(&self) -> [f32; 9] {
        let Glow {
            center,
            extent,
            amount,
        } = self.glow.unwrap_or_default();
        [
            self.shade,
            self.fade,
            amount,
            self.immersion(),
            center[0],
            center[1],
            extent[0],
            extent[1],
            self.room
                .filter(|r| r.world.has_daylight())
                .map_or(-1., |r| r.time),
        ]
    }
    /// The push constants of eye.frag for an eye at `pose`, seen from the
    /// desktop's frame, looking through `tangents`.
    pub fn eye(&self, pose: Matrix, tangents: [f32; 4], seconds: f32) -> [u32; 26] {
        let Glow {
            center,
            extent,
            amount,
        } = self.glow.unwrap_or_default();
        let mut words = looking(pose, tangents, self.immersion()).to_vec();
        words.push(seconds.to_bits());
        words.extend([self.environment as u32, self.previous as u32]);
        words.extend(
            [
                self.fade, self.shade, amount, center[0], center[1], extent[0], extent[1],
            ]
            .map(f32::to_bits),
        );
        words.try_into().expect("the layout of eye.frag")
    }
    /// The push constants of iris.frag for the same eye, while any of the real
    /// world is to be seen.
    pub fn iris(&self, pose: Matrix, tangents: [f32; 4]) -> Option<[u32; 17]> {
        let open = self.open();
        (self.real && open > 0.).then(|| {
            let mut words = [open.to_bits(); 17];
            words[..16].copy_from_slice(&looking(pose, tangents, 0.));
            words
        })
    }
}
/// An eye at `pose` looking through `tangents`, as the shaders of what is
/// behind everything have it, with `w` beside its first axis.
fn looking(pose: Matrix, tangents: [f32; 4], w: f32) -> [u32; 16] {
    let axis = |i: usize, sign: f32, w: f32| {
        let [x, y, z] = pose.map(|row| row[i] * sign);
        [x, y, z, w]
    };
    let rows = [axis(0, 1., w), axis(1, 1., 0.), axis(2, -1., 0.), tangents];
    std::array::from_fn(|i| rows[i / 4][i % 4].to_bits())
}
/// Follows the desktop's environment: what it is, what it is fading from,
/// and the time it runs on.
pub struct Clock {
    start: Instant,
    shown: Option<Environment>,
    previous: Environment,
    switch: f32,
}
impl Default for Clock {
    fn default() -> Self {
        Self {
            start: Instant::now(),
            shown: None,
            previous: Environment::default(),
            switch: -SWITCH,
        }
    }
}
impl Clock {
    /// `lit` says whether the theater screen has a picture to glow with.
    pub fn sky(&mut self, d: &Desktop, lit: bool) -> Sky {
        let s = &d.shell;
        let seconds = self.start.elapsed().as_secs_f32();
        let environment = s.environment;
        if let Some(old) = self.shown.replace(environment)
            && old != environment
        {
            (self.previous, self.switch) = (old, seconds)
        }
        let fade = ((seconds - self.switch) / SWITCH).clamp(0., 1.);
        Sky {
            room: s.theater.world(d.now, d.layout.stands()),
            environment,
            previous: self.previous,
            fade: fade * fade * (3. - 2. * fade),
            shade: s.shade,
            glow: s.theater.glowing.filter(|_| lit),
            real: s.porthole.live,
            seconds,
            frame: d.layout.ground(),
        }
    }
}
/// The theater screen's picture shrunk to a few soft pixels: the light it
/// casts on the panorama and on the scene.
pub struct Film {
    pub texture: Texture,
    at: Option<Instant>,
}
impl Film {
    pub fn new(g: &Arc<Gpu>) -> Result<Self> {
        let mut texture = Texture::new(g, FILM)?;
        texture.upload(&vec![0; (FILM[0] * FILM[1] * 4) as usize])?;
        Ok(Self { texture, at: None })
    }
    /// Shrink the screen's picture.
    pub fn update(&mut self, screen: &Texture) -> Result<()> {
        if self.at.is_some_and(|at| at.elapsed() < FRAME) || !self.texture.ready()? {
            return Ok(());
        }
        self.texture.run(
            Kernel::new::<0>(include_bytes!(concat!(env!("OUT_DIR"), "/swatch.spv")), 1),
            &[screen],
            &[],
        )?;
        self.at = Some(Instant::now());
        Ok(())
    }
    pub fn image(&self) -> Arc<Image> {
        self.texture.image().expect("drawn when made")
    }
}
/// Lights the panorama that glass blurs: shade for dimming and house lights,
/// a cross-fade between environments, and the theater screen's glow. It
/// keeps the previous panorama while switching, and a static scene sleeps
/// once the fade and any lighting changes have settled.
pub struct Lighting {
    current: Texture,
    previous: Texture,
    /// What `current` holds, and when it was drawn.
    last: Option<(Sky, Instant)>,
    pub generation: u64,
}
impl Lighting {
    pub fn new(g: &Arc<Gpu>, size: [u32; 2]) -> Result<Self> {
        Ok(Self {
            current: Texture::new(g, size)?,
            previous: Texture::new(g, size)?,
            last: None,
            generation: 0,
        })
    }
    /// Redraw `target` for `sky`. `film` is the glowing screen's picture.
    pub fn update(&mut self, sky: &Sky, target: &mut Texture, film: &Texture) -> Result<bool> {
        // Glass needs only a soft tint from the room. Stop evaluating the
        // hidden animated sky while completely inside it.
        let e = if sky.immersion() >= 1. {
            Environment::Black
        } else {
            sky.environment
        };
        let changed = self.last.is_some_and(|(old, _)| {
            old.environment != sky.environment || (old.immersion() >= 1.) != (sky.immersion() >= 1.)
        });
        if !changed && self.last.is_some_and(|(_, at)| at.elapsed() < FRAME) {
            return Ok(false);
        }
        if !target.ready()? || !self.current.ready()? || !self.previous.ready()? {
            return Ok(false);
        }
        // A glowing screen is a moving picture, so it never sleeps.
        let still = !e.animated() && sky.glow.is_none();
        if still && self.last.is_some_and(|(old, _)| !sky.differs(&old)) {
            return Ok(false);
        }
        if changed {
            std::mem::swap(&mut self.previous, &mut self.current)
        }
        if changed || self.last.is_none() || e.animated() {
            self.current.environment(e, sky.seconds, false)?
        }
        let previous = if sky.fade < 1. {
            &self.previous
        } else {
            &self.current
        };
        target.run(
            Kernel::new::<9>(include_bytes!(concat!(env!("OUT_DIR"), "/lighting.spv")), 3),
            &[&self.current, previous, film],
            &sky.lighting().map(f32::to_bits),
        )?;
        self.last = Some((*sky, Instant::now()));
        self.generation += 1;
        Ok(true)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::vulkan::{Gpu, Texture};
    #[test]
    #[ignore = "requires Vulkan"]
    fn animated_scenes() -> anyhow::Result<()> {
        let gpu = Gpu::new()?;
        let mut tex = Texture::new(&gpu, [192, 192])?;
        let mut frames = vec![];
        let mut sky = Texture::new(&gpu, [1024, 512])?;
        for scene in Environment::ALL {
            sky.environment(scene, 0., false)?;
            let panorama = sky.pixels()?;
            // Adjacent samples across the wrap should be as close as other neighbours.
            let seam: f32 = panorama
                .chunks(4096)
                .map(|row| {
                    (0..3)
                        .map(|i| row[i].abs_diff(row[4092 + i]) as f32)
                        .sum::<f32>()
                })
                .sum::<f32>()
                / 1536.;
            assert!(seam < 5., "{} seam {seam}", scene.name());
            tex.environment(scene, 0., true)?;
            let first = tex.pixels()?;
            assert!(first.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            assert!(!scene.animated() || !frames.contains(&first));
            if let Ok(dir) = std::env::var("VERON_THUMBNAIL_DIR") {
                std::fs::write(
                    std::path::Path::new(&dir).join(format!("{}-sky.rgba", scene.name())),
                    &panorama,
                )?;
                std::fs::write(
                    std::path::Path::new(&dir).join(format!("{}.rgba", scene.name())),
                    &first,
                )?;
            }
            tex.environment(scene, 15., true)?;
            if scene.animated() {
                assert_ne!(tex.pixels()?, first);
            } else {
                assert_eq!(tex.pixels()?, first);
                assert!(
                    panorama
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .chain(first.as_chunks::<4>().0.iter())
                        .all(|p| *p == [0, 0, 0, 255])
                );
            }
            frames.push(first);
        }
        Ok(())
    }
}
