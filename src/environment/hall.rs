//! A world as it stands on the GPU: what is near as a mesh, and pictures of
//! its light and of what is far. Loading takes a moment, which no frame
//! waits for: until then nothing of it stands.
use super::{Film, Sky, World, interior::Interior, valley::Valley, world::lakeside};
use crate::vulkan::{Geometry, Gpu, Texture, View};
use anyhow::Result;
use std::sync::Arc;

pub struct Hall {
    kind: Kind,
}
enum Kind {
    Lake(Arc<Geometry>, Box<Valley>),
    Room(Box<Interior>),
}
/// All there is to draw it with at one moment.
#[derive(Clone)]
pub struct Standing {
    pub geometry: Arc<Geometry>,
    pub views: Vec<View>,
}
impl Hall {
    pub fn new(g: &Arc<Gpu>, world: World) -> Result<Self> {
        let kind = if world == World::Lake {
            Kind::Lake(Arc::new(lakeside(g)?), Box::new(Valley::new(g)?))
        } else {
            Kind::Room(Box::new(Interior::new(g, world, false)?))
        };
        Ok(Self { kind })
    }
    /// Draw what is due of its light and its surroundings.
    pub fn update(&mut self, sky: &Sky, film: &Film, screen: Option<&Texture>) -> Result<()> {
        match &mut self.kind {
            Kind::Lake(_, valley) => valley.update(sky, film, screen),
            Kind::Room(room) => room.update(sky),
        }
    }
    pub fn standing(&self) -> Option<Standing> {
        match &self.kind {
            Kind::Lake(geometry, valley) => Some(Standing {
                geometry: geometry.clone(),
                views: valley.views().into(),
            }),
            Kind::Room(room) => room.standing(),
        }
    }
    /// The same in as little detail as the browser's client has it.
    #[cfg(test)]
    pub fn small(g: &Arc<Gpu>, world: World) -> Result<Self> {
        if world == World::Lake {
            return Self::new(g, world);
        }
        Ok(Self {
            kind: Kind::Room(Box::new(Interior::new(g, world, true)?)),
        })
    }
    /// All of it as it is at this moment, for a picture. `settled` is after a
    /// while of it, for what follows the film slowly.
    #[cfg(test)]
    pub fn whole(
        &mut self,
        sky: &Sky,
        film: &Film,
        screen: Option<&Texture>,
        settled: bool,
    ) -> Result<Standing> {
        match &mut self.kind {
            Kind::Lake(_, valley) if settled => valley.finish(sky, film, screen)?,
            Kind::Lake(_, valley) => valley.whole(sky, film, screen)?,
            Kind::Room(room) => room.whole(sky)?,
        }
        Ok(self.standing().expect("all there"))
    }
}
