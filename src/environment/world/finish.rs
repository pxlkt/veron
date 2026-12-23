//! What the rooms' things are made of, as room.vert and room.frag take it. A
//! mesh carries it along, so that no shader has a table of materials.
use super::*;

/// Meters from the seats beyond which there is only the city.
pub(super) const FAR: f32 = 45.;
/// The pictures in rooms/materials, which scripts/materials.py makes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize)]
#[repr(u8)]
pub(super) enum Layer {
    Velvet,
    Leather,
    Quilt,
    Carpet,
    Walnut,
    Parquet,
    Deck,
    Plaster,
    Linen,
    Teddy,
    Wool,
    Concrete,
    Marble,
    Metal,
    Leaf,
    /// What is printed for one world alone: print-N.jpg in its folder of rooms/,
    /// which scripts/prints.py makes. `file::PRINTS` and on.
    Print0 = file::PRINTS,
    Print1,
    Print2,
    Print3,
    Print4,
    Print5,
    Print6,
    Print7,
    Print8,
    Print9,
    Print10,
    Print11,
    Print12,
    Print13,
}
/// How room.frag draws a surface.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize)]
#[repr(u8)]
pub(super) enum Kind {
    /// Lit, with its picture and its relief.
    Solid,
    /// A lamp of the room, as bright as its house lights.
    Lamp,
    /// One that stays lit through the film.
    Guide,
    Sky,
    Tower,
    Streets,
    /// Lamps on the roofs of the city.
    Beacon,
    /// A framed landscape.
    Print,
    /// The cinema's ceiling, with stars let into it.
    Stars,
    /// A projector's eye.
    Lens,
    /// Solid, but nothing shows in it.
    Dull,
    /// Under a pool's waves, or where those run up. Its picture has to lie along the
    /// world: `Grain::Floor` or `Grain::Wall`.
    Sunk,
}
/// One surface.
#[derive(Clone, Copy, Debug)]
pub(super) struct Finish {
    pub kind: Kind,
    pub layer: Layer,
    /// Meters that one picture of the material covers.
    pub tile: f32,
    /// The share of light it gives back on average, or of a lamp, its color.
    pub tint: [f32; 3],
    pub metal: f32,
    /// Scales how rough the picture of the relief says it is, up to 2.
    pub rough: f32,
    /// How much its nap catches light from the side.
    pub sheen: f32,
    /// Whether the picture lies across the way the surface is longest.
    pub grain: Grain,
    /// The left, top, right and lower edge of a print, as shares of its picture.
    pub cut: Option<[f32; 4]>,
    /// How many times as much a lamp sheds as one does.
    pub sheds: f32,
    /// How stained it is, which is in the picture of its light.
    pub wear: f32,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize)]
pub(super) enum Grain {
    /// Along the longer side, from somewhere else in the picture each time.
    Long,
    /// Along x and z, so that everything on the floor agrees.
    Floor,
    /// Along a wall and up it, or up the slope of a roof, so that the boards of
    /// what was cut round a window agree.
    Wall,
    /// From the middle of the surface, for a pattern sewn to fit.
    Middle,
    /// Once over all of it.
    Whole,
}
/// How one patch lies in the room.
pub(super) struct Lie {
    pub min: Point,
    pub max: Point,
    pub cols: usize,
    pub rows: usize,
}
impl Finish {
    pub fn of(world: World, m: u16, lie: &Lie) -> Self {
        use Layer::*;
        if let (Some(own), Some(file)) = (m.checked_sub(file::OWN), world.file()) {
            return Self::stated(
                file.materials
                    .values()
                    .nth(own as usize)
                    .expect("of the file"),
            );
        }
        let is = |other: Material| m == other as u16;
        let Lie { min, max, .. } = *lie;
        let mid: Point = std::array::from_fn(|a| (min[a] + max[a]) / 2.);
        let size: Point = std::array::from_fn(|a| max[a] - min[a]);
        let inside = world == World::Cinema || mid[2] > 4.02;
        let solid = |layer, tile, tint| Self {
            kind: Kind::Solid,
            layer,
            tile,
            tint,
            metal: 0.,
            rough: 1.,
            sheen: 0.,
            grain: Grain::Long,
            cut: None,
            sheds: 1.,
            wear: 0.,
        };
        let dull = |layer, tile, tint| Self {
            kind: Kind::Dull,
            ..solid(layer, tile, tint)
        };
        let cloth = |layer, tile, tint, sheen| Self {
            sheen,
            ..dull(layer, tile, tint)
        };
        let metal = |tint, rough| Self {
            metal: 1.,
            rough,
            ..solid(Metal, 0.42, tint)
        };
        let glow = |kind, tint| Self {
            kind,
            ..solid(Plaster, 2., tint)
        };
        let floor = |layer, tile, tint| Self {
            grain: Grain::Floor,
            ..solid(layer, tile, tint)
        };
        let far = mid[0].hypot(mid[2]) > FAR;
        let guide = mid[1] < 1.6 && (mid[0].abs() < 2.8 && size[1] < 0.03 || mid[2] < -3.);
        let kind = if guide { Kind::Guide } else { Kind::Lamp };
        // A block has flat faces, a cushion has many.
        let flat = lie.cols == 1 && lie.rows == 1;
        let boards = |tint| Self {
            grain: Grain::Wall,
            ..dull(Deck, 2.6, tint)
        };
        // The cabin at Stillwater is of other wood and other cloth.
        let own = match m {
            _ if world != World::Lake => None,
            _ if is(Chalk) => Some(boards([0.66, 0.385, 0.195])),
            _ if is(Oak) => Some(boards([0.58, 0.33, 0.165])),
            _ if is(Slats) => Some(boards([0.24, 0.116, 0.058])),
            _ if is(Teak) => Some(floor(Deck, 3.2, [0.42, 0.215, 0.105])),
            _ if is(Beam) => Some(solid(Walnut, 0.9, [0.30, 0.147, 0.072])),
            _ if is(Plank) => Some(solid(Walnut, 1.2, [0.49, 0.27, 0.135])),
            _ if is(Bent) => Some(solid(Metal, 0.8, [0.050, 0.062, 0.060])),
            // Plates, bowls and jars.
            _ if is(Stone) && lie.cols >= 24 => Some(Self {
                rough: 0.55,
                ..solid(Layer::Plaster, 0.5, [0.56, 0.51, 0.43])
            }),
            _ if is(Stone) => Some(solid(Concrete, 1.6, [0.40, 0.355, 0.30])),
            _ if is(Material::Panel) => Some(solid(Layer::Plaster, 1.3, [0.10, 0.17, 0.165])),
            _ if is(Mist) => Some(cloth(Teddy, 0.40, [0.40, 0.36, 0.30], 0.35)),
            _ if is(Material::Curtain) => Some(cloth(Layer::Linen, 0.5, [0.62, 0.57, 0.48], 0.3)),
            // Cushions, of which each side is so fine.
            _ if is(Clay) && lie.cols == 16 => {
                Some(cloth(Layer::Linen, 0.3, [0.43, 0.135, 0.075], 0.3))
            }
            // The basket.
            _ if is(Pad) => Some(cloth(Layer::Wool, 0.24, [0.40, 0.255, 0.12], 0.)),
            // It burns on when the lamps are down.
            _ if is(Flame) => Some(glow(Kind::Guide, [1., 0.42, 0.12])),
            _ => None,
        };
        if let Some(own) = own {
            return own;
        }
        match m {
            _ if is(Material::Velvet) => cloth(Layer::Velvet, 0.42, [0.250, 0.021, 0.027], 0.9),
            _ if is(Material::Leather) => solid(Layer::Leather, 0.42, [0.062, 0.0125, 0.0155]),
            _ if is(Material::Carpet) => Self {
                kind: Kind::Dull,
                ..floor(Layer::Carpet, 1.5, [0.100, 0.030, 0.020])
            },
            _ if is(Material::Panel) => solid(Walnut, 1.6, [0.165, 0.063, 0.032]),
            _ if is(Material::Fluting) => solid(Walnut, 1.1, [0.225, 0.098, 0.047]),
            _ if is(Material::Brass) => metal([0.83, 0.53, 0.23], 0.85),
            _ if is(Material::Piping) => Self {
                metal: 0.7,
                ..solid(Metal, 0.42, [0.62, 0.36, 0.13])
            },
            _ if is(Material::Lamp) => glow(kind, [1., 0.70, 0.38]),
            _ if is(Material::Cove) => glow(kind, [1., 0.60, 0.27]),
            _ if is(Material::Curtain) => cloth(Layer::Velvet, 0.6, [0.310, 0.019, 0.025], 0.8),
            _ if is(Material::Plaster) => Self {
                kind: Kind::Stars,
                ..solid(Layer::Plaster, 2., [0.030, 0.026, 0.046])
            },
            _ if is(Material::Black) => dull(Layer::Velvet, 0.6, [0.0035, 0.0035, 0.0045]),
            _ if is(Material::Quilt) => Self {
                sheen: 0.9,
                grain: Grain::Middle,
                ..dull(Layer::Quilt, 0.135, [0.250, 0.021, 0.027])
            },
            _ if is(Material::Lens) => glow(Kind::Lens, [0.6, 0.75, 1.]),
            _ if is(SkyDome) => glow(Kind::Sky, [1.; 3]),
            _ if is(Tower) => glow(Kind::Tower, [1.; 3]),
            _ if is(Streets) => glow(Kind::Streets, [1.; 3]),
            _ if is(Beacon) => glow(Kind::Beacon, [1., 0.45, 0.18]),
            _ if is(Teak) && max[1] < -0.98 && size[0] > 4. => {
                floor(Deck, 2.3, [0.520, 0.270, 0.135])
            }
            _ if is(Teak) => solid(Walnut, 0.9, [0.33, 0.175, 0.088]),
            _ if is(Slats) => solid(Walnut, 1.4, [0.235, 0.122, 0.064]),
            // Masts on the roofs of the city.
            _ if is(Material::Metal) && far => glow(Kind::Beacon, [0.03; 3]),
            _ if is(Material::Metal) => metal([0.115, 0.115, 0.12], 1.25),
            _ if is(Bronze) => metal([0.70, 0.45, 0.24], 0.9),
            _ if is(Stone) && inside => Self {
                rough: 0.9,
                // What a slab lies in pieces round has no seams.
                grain: if flat && size[1] < 1e-3 {
                    Grain::Floor
                } else {
                    Grain::Long
                },
                ..solid(Marble, 1.9, [0.80, 0.785, 0.755])
            },
            _ if is(Stone) => solid(Concrete, 2.2, [0.43, 0.41, 0.375]),
            _ if is(Material::Linen) && flat => dull(Layer::Plaster, 1., [0.72, 0.68, 0.60]),
            _ if is(Material::Linen) => cloth(Layer::Linen, 0.36, [0.68, 0.625, 0.535], 0.25),
            _ if is(Soil) => dull(Concrete, 0.35, [0.050, 0.032, 0.021]),
            _ if is(Jade) => cloth(Layer::Wool, 0.36, [0.022, 0.125, 0.118], 0.4),
            _ if is(Material::Leaf) => Self {
                rough: 0.9,
                grain: Grain::Whole,
                ..solid(Layer::Leaf, 1., [0.080, 0.185, 0.050])
            },
            _ if is(Led) => glow(Kind::Lamp, [1., 0.72, 0.43]),
            _ if is(Oak) && max[1] < -0.98 && size[0] > 4. => Self {
                rough: 0.75,
                ..floor(Parquet, 2.4, [0.290, 0.178, 0.105])
            },
            _ if is(Oak) => solid(Walnut, 1.5, [0.170, 0.088, 0.048]),
            // Glass: all of it is one spot of the marble, which is polished, so
            // that nothing shows in it but the room.
            _ if is(Bezel) => Self {
                grain: Grain::Middle,
                ..solid(Marble, 1e4, [0.006, 0.006, 0.007])
            },
            _ if is(Chalk) => dull(Layer::Plaster, 2., [0.74, 0.70, 0.635]),
            _ if is(Clay) => Self {
                rough: 0.45,
                ..solid(Layer::Plaster, 0.5, [0.43, 0.135, 0.075])
            },
            _ if is(Material::Wool) => cloth(Teddy, 0.42, [0.60, 0.535, 0.445], 0.3),
            _ if is(Print) => Self {
                kind: Kind::Print,
                grain: Grain::Whole,
                ..solid(Layer::Linen, 1., [0.5; 3])
            },
            // Drapes, then lacquered fronts, then the sofa.
            _ if is(Mist) && lie.cols == 48 => cloth(Layer::Linen, 0.5, [0.66, 0.62, 0.55], 0.3),
            _ if is(Mist) && flat => Self {
                rough: 0.55,
                ..solid(Layer::Plaster, 1.3, [0.235, 0.275, 0.262])
            },
            _ if is(Mist) => cloth(Teddy, 0.40, [0.63, 0.585, 0.515], 0.35),
            _ if is(Pad) => Self {
                sheen: 0.6,
                grain: Grain::Middle,
                ..dull(Layer::Quilt, 0.19, [0.060, 0.125, 0.135])
            },
            _ if is(Throw) => cloth(Layer::Wool, 0.30, [0.030, 0.150, 0.148], 0.4),
            _ if is(Cuff) => cloth(Layer::Linen, 0.30, [0.58, 0.56, 0.50], 0.25),
            _ if is(Pillow) => cloth(Layer::Linen, 0.30, [0.77, 0.735, 0.67], 0.25),
            _ => unreachable!("Stillwater has its own"),
        }
    }
    /// As a world that is a file says it.
    fn stated(stuff: &file::Stuff) -> Self {
        fn named<T: serde::de::DeserializeOwned>(name: &str) -> T {
            serde_json::from_value(name.into()).unwrap_or_else(|e| panic!("{name}: {e}"))
        }
        let kind = named(&stuff.kind);
        Self {
            kind,
            layer: named(&stuff.layer),
            tile: stuff.tile,
            tint: stuff.tint,
            metal: stuff.metal,
            rough: stuff.rough,
            // How large its picture is, for what water does to it: `dive` in
            // surface.glsl.
            sheen: match kind {
                Kind::Sunk => 0.5 / stuff.tile,
                _ => stuff.sheen,
            },
            grain: named(&stuff.grain),
            cut: stuff.cut,
            sheds: stuff.sheds,
            wear: stuff.wear,
        }
    }
    /// Whether its picture is so large that all of the surface is one spot of it.
    pub fn plain(&self) -> bool {
        self.tile > 1e3
    }
    /// What a lamp sheds, for the bake.
    pub fn shed(&self, world: World) -> [f32; 3] {
        let much = match self.kind {
            Kind::Lamp if world == World::Cinema => 27.,
            Kind::Lamp => 9.,
            Kind::Guide => 40.,
            _ => 0.,
        };
        self.tint.map(|c| c * much * self.sheds)
    }
}
