//! A world as it stands on the GPU: what is near as a mesh, and pictures of
//! its light and of what is far. Loading takes a moment, which no frame
//! waits for: until then nothing of it stands.
use super::{
    Film, Sky, World,
    interior::Interior,
    valley::Valley,
    world::{lakeside, splash::Splash},
};
use crate::vulkan::{Geometry, Gpu, Texture, View};
use anyhow::Result;
use std::sync::Arc;

pub struct Hall {
    kind: Kind,
}
enum Kind {
    /// With the cabin at the end of its jetty, which comes a little later.
    Lake(Arc<Geometry>, Box<Valley>, Box<Interior>),
    Room(Box<Interior>),
}
/// All there is to draw it with at one moment.
#[derive(Clone)]
pub struct Standing {
    pub geometry: Arc<Geometry>,
    pub views: Vec<View>,
    /// The water of its pool.
    pub water: Option<Arc<Geometry>>,
    /// How many drops of that are in the air.
    pub drops: u32,
    /// What stands in it that is lit as a room.
    pub house: Option<Box<Standing>>,
}
impl Hall {
    pub fn new(g: &Arc<Gpu>, world: World) -> Result<Self> {
        Self::made(g, world, false)
    }
    fn made(g: &Arc<Gpu>, world: World, small: bool) -> Result<Self> {
        let kind = if world == World::Lake {
            let cabin = Interior::new(g, world, small)?;
            let valley = Valley::new(g, small)?;
            Kind::Lake(Arc::new(lakeside(g)?), Box::new(valley), Box::new(cabin))
        } else {
            Kind::Room(Box::new(Interior::new(g, world, small)?))
        };
        Ok(Self { kind })
    }
    /// Draw what is due of its light and its surroundings.
    pub fn update(&mut self, sky: &Sky, film: &Film, screen: Option<&Texture>) -> Result<()> {
        match &mut self.kind {
            Kind::Lake(_, valley, cabin) => {
                cabin.update(sky)?;
                valley.update(sky, film, screen)
            }
            Kind::Room(room) => room.update(sky),
        }
    }
    /// Its water is stirred like this now.
    pub fn stir(&mut self, splash: &Splash) -> Result<()> {
        match &mut self.kind {
            Kind::Lake(..) => Ok(()),
            Kind::Room(room) => room.stir(splash),
        }
    }
    pub fn standing(&self) -> Option<Standing> {
        match &self.kind {
            Kind::Lake(geometry, valley, cabin) => Some(Standing {
                geometry: geometry.clone(),
                views: valley.views()?.into(),
                water: None,
                drops: 0,
                house: cabin.standing().map(Box::new),
            }),
            Kind::Room(room) => room.standing(),
        }
    }
    /// The same in as little detail as the browser's client has it.
    #[cfg(test)]
    pub fn small(g: &Arc<Gpu>, world: World) -> Result<Self> {
        Self::made(g, world, true)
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
            Kind::Lake(_, valley, cabin) => {
                cabin.whole(sky)?;
                if settled {
                    valley.finish(sky, film, screen)?
                } else {
                    valley.whole(sky, film, screen)?
                }
            }
            Kind::Room(room) => room.whole(sky)?,
        }
        Ok(self.standing().expect("all there"))
    }
}
