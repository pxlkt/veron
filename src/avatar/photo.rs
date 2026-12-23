//! Pictures of avatars: how one is framed, and the small ones the Dressing
//! Room has of everything there is to choose. Nobody makes those: each is
//! taken here once, of the avatar with that on, and kept as a file.
use super::{
    Avatar,
    dressed::{Dressed, Skins},
    figure::{Figure, Now, RELAXED, Stance},
    folder::Sort,
};
use crate::{
    geom::{Matrix, Pose},
    scene::{Person, View, portrait},
    vulkan::{Gpu, Raster, Viewport},
};
use anyhow::{Context, Result};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{Arc, mpsc},
};

/// What a picture shows of someone who stands there to be looked at: the
/// middle of it, and how far it reaches to the sides and up and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub middle: [f32; 3],
    pub half: [f32; 2],
}
/// The tangent of half of what the camera sees from top to bottom. From far
/// away, a face is not all nose.
const LENS: f32 = 0.16;
/// Room round what is shown.
const ROOM: f32 = 1.06;
/// As much as a circle leaves of the corners of a head, and some room.
const AIR: f32 = 1.5;
/// No picture shows less than this, in meters.
const LEAST: f32 = 0.09;
impl Frame {
    fn round(low: [f32; 3], high: [f32; 3]) -> Self {
        let half = |i: usize| ((high[i] - low[i]) / 2. * ROOM).max(LEAST);
        Self {
            middle: std::array::from_fn(|i| (low[i] + high[i]) / 2.),
            half: [half(0), half(1)],
        }
    }
    /// All of them, whichever way they turn.
    pub fn whole(f: &Figure) -> Self {
        let [mut low, mut high] = f.bounds(0..f.rig.models.len());
        let wide = low[0].abs().max(high[0].abs());
        (low[0], high[0]) = (-wide, wide);
        // They turn round where they stand.
        (low[2], high[2]) = (0., 0.);
        Self::round(low, high)
    }
    /// Their face.
    pub fn face(f: &Figure) -> Self {
        let [_, high] = f.bounds(0..1);
        let at = Pose(f.eyes()).origin();
        // As much below the eyes as there is over them, but no ears.
        let half = ((high[1] - at[1]) * 0.75).clamp(LEAST, 0.4);
        Self {
            middle: [at[0], at[1] - half * 0.1, at[2]],
            half: [half; 2],
        }
    }
    /// Their head down to the shoulders, to go in a circle.
    fn portrait(f: &Figure) -> Self {
        let [low, high] = f.head();
        let at = Pose(f.eyes()).origin();
        let up = (high[1] - at[1]).clamp(LEAST, 0.6);
        // Hair may go on for long below it, and behind.
        let down = (at[1] - low[1]).clamp(LEAST, up);
        let back = ((low[2] + high[2]) / 2. - at[2]).clamp(0., up);
        let half = (up + down) / 2. * AIR;
        Self {
            // They turn round the middle of their head, which is behind the
            // eyes. There is some more below, where their shoulders are.
            middle: [at[0], at[1] + (up - down) / 2. - half * 0.22, at[2] + back],
            half: [half; 2],
        }
    }
    /// One of the models they have on, with their face if it is near.
    fn item(f: &Figure, model: usize) -> Self {
        let [mut low, mut high] = f.bounds(model..model + 1);
        let face = Self::face(f);
        let near = high[1] > face.middle[1] - face.half[1];
        if near {
            for i in 0..2 {
                low[i] = low[i].min(face.middle[i] - face.half[i]);
                high[i] = high[i].max(face.middle[i] + face.half[i])
            }
        }
        Self::round(low, high)
    }
    /// From where a picture this wide for its height shows it, of someone
    /// turned this far round.
    pub fn view(&self, wide: f32, turned: f32) -> View {
        let high = self.half[1].max(self.half[0] / wide);
        let (y, x) = (LENS, LENS * wide);
        let front = Pose::aimed(self.middle, std::f32::consts::PI + turned, 0.);
        View {
            pose: Pose(front).translate_local(0., 0., high / LENS),
            fov: [-x, x, y, -y],
        }
    }
}
/// Someone who stands there to be looked at.
pub fn shown(expression: Option<&str>) -> Now<'_> {
    Now {
        head: HERE,
        hands: [None; 2],
        curls: [RELAXED; 2],
        holds: false,
        stance: Stance::Shown,
        ring: false,
        mouth: [0.; 3],
        expression,
    }
}
pub const HERE: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];

/// What there is a small picture of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shot {
    Avatar,
    /// Who they are to others, with these things on.
    Portrait(Vec<String>),
    /// By its place in the wardrobe.
    Item(usize),
    /// All clothes of one, by its place among them.
    Outfit(usize),
    Expression(usize),
}
/// Large enough for the headset, in the shape the Dressing Room has them.
pub const SIZE: [u32; 2] = [280, 280];
/// Another number takes all of them again.
const TAKE: u32 = 4;
/// Long enough for hair to hang, and before they blink.
const POSE: [f32; 2] = [1.4, 1. / 60.];
/// Hair is seen from behind and a little to the side: most of it is there.
const BEHIND: f32 = 2.4;
/// In a portrait they look a little to the left, as others see it.
const ASIDE: f32 = -0.35;

type Order = (Arc<Avatar>, Shot, String);
#[derive(Default)]
pub struct Album {
    /// Where they are kept.
    pub dir: Option<PathBuf>,
    asked: BTreeSet<String>,
    there: BTreeSet<String>,
    studio: Option<(mpsc::Sender<Order>, mpsc::Receiver<String>)>,
}
impl Album {
    fn path(&self, avatar: &Avatar, shot: &Shot) -> Option<String> {
        let what = match shot {
            Shot::Avatar => "avatar".into(),
            Shot::Portrait(worn) => {
                let worn = super::sum(worn.join("\n").as_bytes());
                format!("portrait-{}", &worn[..16])
            }
            Shot::Item(i) => format!("item-{i}"),
            Shot::Outfit(i) => format!("outfit-{i}"),
            Shot::Expression(i) => format!("expression-{i}"),
        };
        let name = format!("{}-{what}-{TAKE}.png", &avatar.id[..16]);
        Some(self.dir.as_ref()?.join(name).to_string_lossy().into_owned())
    }
    /// The picture's file, once there is one.
    pub fn of(&self, avatar: &Avatar, shot: &Shot) -> Option<String> {
        self.path(avatar, shot).filter(|p| self.there.contains(p))
    }
    /// Have all pictures of these avatars, and those of everything this one
    /// can have on.
    pub fn stock(&mut self, gpu: Option<&Arc<Gpu>>, avatars: &[Arc<Avatar>], chosen: &Arc<Avatar>) {
        let folder = &chosen.folder;
        let own = (0..folder.outfits().len()).map(Shot::Outfit);
        // Colors have swatches.
        let items = (0..folder.wardrobe.len()).filter(|i| folder.wardrobe[*i].kind != Sort::Color);
        let own = own.chain(items.map(Shot::Item));
        let own = own.chain((0..folder.face.expressions.len()).map(Shot::Expression));
        let all = avatars.iter().map(|a| (a, Shot::Avatar));
        for (avatar, shot) in all.chain(own.map(|s| (chosen, s))) {
            self.want(gpu, avatar, &shot)
        }
    }
    /// Have this picture, soon.
    pub fn want(&mut self, gpu: Option<&Arc<Gpu>>, avatar: &Arc<Avatar>, shot: &Shot) {
        while let Some(path) = self.studio.as_ref().and_then(|s| s.1.try_recv().ok()) {
            self.there.insert(path);
        }
        let Some(gpu) = gpu else { return };
        let Some(path) = self.path(avatar, shot) else {
            return;
        };
        if !self.asked.insert(path.clone()) {
            return;
        }
        if std::path::Path::new(&path).exists() {
            self.there.insert(path);
            return;
        }
        let (studio, _) = self.studio.get_or_insert_with(|| open(gpu.clone()));
        let _ = studio.send((avatar.clone(), shot.clone(), path));
    }
}
fn open(gpu: Arc<Gpu>) -> (mpsc::Sender<Order>, mpsc::Receiver<String>) {
    let (order, orders) = mpsc::channel::<Order>();
    let (tell, done) = mpsc::channel();
    std::thread::spawn(move || {
        // Made for the first of them, and gone with the last.
        let mut viewport = None;
        let mut skins = Skins::new();
        for (avatar, shot, path) in orders {
            let mut take = || -> Result<()> {
                let viewport = match &mut viewport {
                    Some(viewport) => viewport,
                    None => viewport.insert(Viewport::new(&Raster::new(&gpu, SIZE)?)?),
                };
                let rgba = photograph(&gpu, viewport, &avatar, &shot, &mut skins)?;
                keep(&path, SIZE, &rgba)
            };
            match take() {
                Ok(()) if tell.send(path).is_err() => return,
                Ok(()) => {}
                Err(e) => eprintln!("a picture of {}: {e:#}", avatar.folder.name),
            }
        }
    });
    (order, done)
}
/// Take one, as RGBA. `skins` are those of the picture before, and then of
/// this one.
pub fn photograph(
    gpu: &Arc<Gpu>,
    viewport: &mut Viewport,
    avatar: &Avatar,
    shot: &Shot,
    skins: &mut Skins,
) -> Result<Vec<u8>> {
    let folder = &avatar.folder;
    let mut worn = folder.outfit();
    let mut expression = None;
    match shot {
        Shot::Avatar => {}
        Shot::Portrait(on) => worn = folder.settle(on.clone()),
        Shot::Item(i) => {
            let item = folder.wardrobe.get(*i).context("it is not there")?;
            // Clothes are seen alone, and what changes an outfit on that.
            let whole = (item.kind == Sort::Toggle).then_some(item.outfit.as_deref());
            worn = folder.change(&worn, whole.flatten());
            worn.retain(|w| *w != item.id);
            worn = folder.toggle(&worn, &item.id)
        }
        Shot::Outfit(i) => {
            let outfit = *folder.outfits().get(*i).context("it is not there")?;
            worn = folder.change(&worn, Some(outfit))
        }
        Shot::Expression(i) => {
            let found = folder.face.expressions.get(*i).context("it is not there")?;
            expression = Some(&*found.id)
        }
    }
    let mut someone = Dressed::new(gpu, avatar, &worn, 1, skins)?;
    *skins = someone.skins.clone();
    let [long, step] = POSE;
    for _ in 0..(long / step) as usize {
        someone.figure.step(&shown(expression), step)
    }
    let f = &someone.figure;
    let frame = match shot {
        Shot::Expression(_) => Frame::face(f),
        Shot::Portrait(_) => Frame::portrait(f),
        // Its model comes right after the body's, and those of what is worn
        // and earlier in the wardrobe.
        Shot::Item(i) if folder.wardrobe[*i].model.is_some() => {
            let seen = folder.seen(&worn).into_iter();
            let mut models = seen.filter(|i| i.model.is_some());
            let at = models.position(|o| o.id == folder.wardrobe[*i].id);
            Frame::item(f, at.context("something covers it")? + 1)
        }
        _ => Frame::whole(f),
    };
    let wide = SIZE[0] as f32 / SIZE[1] as f32;
    let person = Person {
        worn: someone.frame()?,
        pose: HERE,
    };
    let turned = match shot {
        Shot::Item(i) if folder.wardrobe[*i].kind == Sort::Hair => BEHIND,
        Shot::Portrait(_) => ASIDE,
        _ => 0.,
    };
    portrait(viewport, &frame.view(wide, turned), &person)?;
    viewport.texture.pixels()
}
/// Write a picture with light already taken by what is see-through as a PNG.
fn keep(path: &str, [w, h]: [u32; 2], rgba: &[u8]) -> Result<()> {
    use gdk_pixbuf::{Colorspace, Pixbuf, glib::Bytes};
    let mut plain = rgba.to_vec();
    for p in plain.as_chunks_mut::<4>().0 {
        let a = u32::from(p[3]).max(1);
        for v in &mut p[..3] {
            *v = (u32::from(*v) * 255 / a).min(255) as u8
        }
    }
    let path = std::path::Path::new(path);
    std::fs::create_dir_all(path.parent().context("it has no folder")?)?;
    let (w, h) = (w as i32, h as i32);
    let picture = Pixbuf::from_bytes(
        &Bytes::from_owned(plain),
        Colorspace::Rgb,
        true,
        8,
        w,
        h,
        w * 4,
    );
    // Whoever looks for it finds it whole.
    let aside = path.with_extension("new");
    picture.savev(&aside, "png", &[])?;
    Ok(std::fs::rename(aside, path)?)
}
