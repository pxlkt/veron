//! What is too far from the deck of Stillwater to be built: the mountains and
//! the stars, drawn by direction once, and the aurora and the film's mirror
//! image, drawn as they change. See valley.glsl.
use super::{FRAME, Film, Sky, interior::stacks};
use crate::vulkan::{Gpu, Image, Kernel, Texture, View};
use anyhow::Result;
use std::{sync::Arc, thread::JoinHandle, time::Instant};

/// All the way round, and from under the shore to over the highest peak.
const LAND: [u32; 2] = [8192, 704];
const HEAVENS: [u32; 2] = [2048; 2];
const AURORA: [u32; 2] = [640; 2];
/// Toward the setting sun: SUN in valley.glsl, level.
const WEST: [f32; 2] = [-0.9659, -0.2588];
const MIRROR: [u32; 2] = [512, 288];
/// The land is drawn a tile at a time, so that no frame waits long for the
/// GPU, and then again to smooth its edges.
const TILE: [u32; 2] = [512, 176];
const PASSES: u32 = 4;
/// Seconds in which the aurora mostly takes up a change of the film.
const FOLLOW: f32 = 0.7;

macro_rules! kernel {
    ($name:literal, $words:literal, $inputs:literal) => {
        Kernel::new::<$words>(
            include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".spv")),
            $inputs,
        )
    };
}
/// The materials of the deck: DECK and what follows it in lake.glsl. They are
/// deck, walnut, linen, wool, concrete and metal of Layer in world/finish.rs.
const MADE: [u8; 6] = [6, 4, 8, 10, 11, 13];
/// The pictures lake.frag looks things up in, in the order of its bindings.
type Views = [View; 6];
pub struct Valley {
    mirror: Texture,
    /// The one shown, and the one the next is drawn in.
    aurora: [Texture; 2],
    heavens: Texture,
    land: Texture,
    /// Colors and reliefs. Unpacking them takes a moment.
    materials: Option<[Arc<Image>; 2]>,
    unpacks: Option<JoinHandle<Result<[Arc<Image>; 2]>>>,
    /// How many tiles of the land are drawn, over all passes.
    tiles: u32,
    at: Option<Instant>,
}
impl Valley {
    /// `small` is with materials as the browser has them.
    pub fn new(g: &Arc<Gpu>, small: bool) -> Result<Self> {
        let mut heavens = Texture::new(g, HEAVENS)?;
        heavens.run(kernel!("heavens", 2, 0), &[], &WEST.map(f32::to_bits))?;
        let blank = |size: [u32; 2]| -> Result<Texture> {
            let mut texture = Texture::new(g, size)?;
            texture.clear()?;
            Ok(texture)
        };
        Ok(Self {
            mirror: blank(MIRROR)?,
            aurora: [blank(AURORA)?, blank(AURORA)?],
            heavens,
            land: blank(LAND)?,
            materials: None,
            unpacks: Some({
                let g = g.clone();
                std::thread::Builder::new()
                    .name("deck".into())
                    .spawn(move || stacks(&g, &MADE, &[], small))?
            }),
            tiles: 0,
            at: None,
        })
    }
    /// How many tiles make up the land.
    const TILES: u32 = (LAND[0] / TILE[0]) * (LAND[1] / TILE[1]);
    /// Draw what is due: another tile of land, the sky's lights for this
    /// moment, and the film as the lake shows it.
    pub fn update(&mut self, sky: &Sky, film: &Film, screen: Option<&Texture>) -> Result<()> {
        if let Some(thread) = self.unpacks.take_if(|t| t.is_finished()) {
            self.unpacked(thread)?
        }
        if self.tiles < Self::TILES * PASSES && self.land.ready()? {
            self.draw_land()?
        }
        let since = self.at.map(|at| at.elapsed());
        if since.is_some_and(|t| t < FRAME) || !self.aurora[1].ready()? {
            return Ok(());
        }
        let fresh = since.map_or(1., |t| 1. - (-t.as_secs_f32() / FOLLOW).exp());
        self.lights(sky, film, screen, fresh)?;
        self.at = Some(Instant::now());
        Ok(())
    }
    fn unpacked(&mut self, thread: JoinHandle<Result<[Arc<Image>; 2]>>) -> Result<()> {
        let all = thread.join().map_err(|_| anyhow::anyhow!("no deck"))??;
        self.materials = Some(all);
        Ok(())
    }
    /// The next tile of the land.
    fn draw_land(&mut self) -> Result<()> {
        let [cols, rows] = [LAND[0] / TILE[0], LAND[1] / TILE[1]];
        let (pass, k) = (self.tiles / Self::TILES, self.tiles % Self::TILES);
        // From straight ahead to either side, so that what is looked at is
        // there first.
        let (col, row) = (k / rows, k % rows);
        let side = col.div_ceil(2);
        let col = (cols / 2 + if col % 2 == 1 { cols - side } else { side }) % cols;
        let at = [col * TILE[0], row * TILE[1]];
        (self.land).fill(kernel!("land", 3, 0), &[at[0], at[1], pass], TILE)?;
        self.tiles += 1;
        Ok(())
    }
    /// The sky's lights for this moment, `fresh` of them new, and the film.
    fn lights(
        &mut self,
        sky: &Sky,
        film: &Film,
        screen: Option<&Texture>,
        fresh: f32,
    ) -> Result<()> {
        let glow = sky.glow.map_or(0., |g| g.amount);
        if sky.room.is_some_and(|r| r.time > 0.) {
            let [shown, next] = &mut self.aurora;
            next.run(
                kernel!("aurora", 3, 2),
                &[shown, &film.texture],
                &[sky.seconds, fresh, (glow / 0.55).min(1.)].map(f32::to_bits),
            )?;
            self.aurora.swap(0, 1)
        }
        // The lake shows the picture whether or not that is let light it.
        if self.mirror.ready()? {
            match screen {
                Some(screen) => (self.mirror).run(kernel!("mirror", 0, 1), &[screen], &[])?,
                None => self.mirror.clear()?,
            }
        }
        Ok(())
    }
    /// Nothing until the deck has its materials.
    pub fn views(&self) -> Option<Views> {
        let [colors, reliefs] = self.materials.clone()?;
        let [mirror, aurora, heavens, land] =
            [&self.mirror, &self.aurora[0], &self.heavens, &self.land]
                .map(|t| View::new(t.image().expect("drawn when made")));
        let [colors, reliefs] = [colors, reliefs].map(View::repeated);
        Some([mirror, aurora, heavens, land, colors, reliefs])
    }
    /// Everything there is to draw, drawn at once, for a picture.
    #[cfg(test)]
    pub fn whole(&mut self, sky: &Sky, film: &Film, screen: Option<&Texture>) -> Result<()> {
        if let Some(thread) = self.unpacks.take() {
            self.unpacked(thread)?
        }
        while self.tiles < Self::TILES * PASSES {
            self.land.wait()?;
            self.update(sky, film, screen)?
        }
        for t in (self.aurora.iter_mut()).chain([&mut self.land, &mut self.mirror]) {
            t.wait()?
        }
        self.lights(sky, film, screen, 1.)?;
        for t in (self.aurora.iter_mut()).chain([&mut self.mirror]) {
            t.wait()?
        }
        Ok(())
    }
    /// The same after a while, once the aurora has settled.
    #[cfg(test)]
    pub fn finish(&mut self, sky: &Sky, film: &Film, screen: Option<&Texture>) -> Result<()> {
        self.whole(sky, film, screen)?;
        // As it is after a while: a frame of new to 23 of old.
        for i in 0..120 {
            let sky = Sky {
                seconds: sky.seconds + (i as f32 - 119.) * 0.03,
                ..*sky
            };
            self.aurora[1].wait()?;
            self.mirror.wait()?;
            self.lights(&sky, film, screen, if i == 0 { 1. } else { 0.045 })?
        }
        for t in (self.aurora.iter_mut()).chain([&mut self.mirror]) {
            t.wait()?
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The land as a browser gets it: a phone would be at it for a minute.
    /// Its four channels are four gray pictures, one below the other, since
    /// they have edges in different places. See web/scripts/land.ts.
    #[test]
    #[ignore = "draws the land for the browser client"]
    fn web_land() -> Result<()> {
        use std::io::Write;
        let Some(path) = std::env::var_os("VERON_LAND_OUT") else {
            return Ok(());
        };
        let gpu = Gpu::new()?;
        let mut valley = Valley::new(&gpu, true)?;
        while valley.tiles < Valley::TILES * PASSES {
            valley.land.wait()?;
            valley.draw_land()?
        }
        let pixels = valley.land.pixels()?;
        let mut out = std::fs::File::create(path)?;
        write!(out, "P5\n{} {}\n255\n", LAND[0], LAND[1] * 4)?;
        for channel in 0..4 {
            let plane: Vec<u8> = pixels
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[channel])
                .collect();
            out.write_all(&plane)?
        }
        Ok(())
    }
}
