//! Someone in their avatar as the graphics card has them, and how they get
//! there: reading and uploading an avatar takes a moment, which nobody waits
//! for. What they had on before stays until then.
use super::{
    Avatar, Fetch,
    figure::{Figure, Now, Stance},
    folder::{Item, Look},
    model::Model,
    photo::Frame,
    rig::Rig,
};
use crate::vulkan::{Gpu, Shape, Skin, Wear, Worn};
use anyhow::{Context, Result, ensure};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, mpsc},
    time::Duration,
};

/// Pictures larger than this are made smaller.
const PICTURE: i32 = 2048;
/// What is not there yet, because someone is still sending it, is asked for
/// again: this long apart, and longer each time, this many times.
const AGAIN: Duration = Duration::from_millis(700);
const TRIES: u32 = 9;

/// Pictures on the graphics card, by what is in them. Those that stay on
/// through a change are not read again, which is most of what one takes.
pub type Skins = HashMap<String, Arc<Skin>>;
pub struct Dressed {
    pub figure: Figure,
    wears: Vec<Wear>,
    pub controllers: Wear,
    /// All that this has on.
    pub skins: Skins,
}
impl Dressed {
    /// Reads and uploads all that is worn, except for the pictures of
    /// `before`.
    pub fn new(
        gpu: &Arc<Gpu>,
        avatar: &Avatar,
        worn: &[String],
        seed: u32,
        before: &Skins,
    ) -> Result<Self> {
        let rig = Rig::new(&avatar.folder, &avatar.models(worn)?, worn)?;
        let mut skins = Skins::new();
        let mut skin = |look: &Look| -> Result<(Arc<Skin>, Look)> {
            // Where there is no picture, it is a plain one.
            let sum = match &look.picture {
                Some(name) => avatar.parts.get(name).with_context(|| name.clone())?,
                None => "",
            };
            let made = match skins.get(sum).or_else(|| before.get(sum)) {
                Some(made) => made.clone(),
                None => match &look.picture {
                    Some(name) => picture(&avatar.get(name)?)
                        .and_then(|(rgba, size)| Skin::new(gpu, rgba, size))
                        .with_context(|| name.clone())?,
                    None => Skin::plain(gpu)?,
                },
            };
            skins.insert(sum.into(), made.clone());
            Ok((made, look.clone()))
        };
        let items = avatar.folder.seen(worn);
        let wears = rig.models.iter().enumerate().map(|(i, m)| {
            let looks = m.looks.iter().map(&mut skin).collect::<Result<_>>()?;
            // Clothes hide what they cover of the body, and of nothing else.
            let left = if i == 0 {
                left(avatar, &m.model, &items)?
            } else {
                m.model.parts.iter().map(|_| None).collect()
            };
            let near: Vec<_> = m.bones.iter().map(|&b| rig.near[b]).collect();
            let shape = Shape::new(gpu, &m.model, &left, &near)?;
            Ok(Wear::new(m.model.clone(), shape, looks))
        });
        Ok(Self {
            wears: wears.collect::<Result<_>>()?,
            controllers: controllers(gpu)?,
            figure: Figure::new(rig, seed),
            skins,
        })
    }
    /// As they are after the figure's last step, for others or for their own
    /// eyes. Those have the real controllers before them.
    pub fn frame(&mut self) -> Result<Vec<Arc<Worn>>> {
        let f = &self.figure;
        // Whatever else is in a hand that has a controller is put away.
        let away = |i: usize| (0..2).any(|h| f.rig.models[i].held[h] && f.held[h].is_some());
        let mut all: Vec<_> = (self.wears.iter_mut().enumerate())
            .filter(|(i, _)| !away(*i))
            .map(|(i, w)| w.frame(&f.bones(i), &f.morphs[i]))
            .collect::<Result<_>>()?;
        if !f.own && f.held.iter().any(Option::is_some) {
            all.push(self.controllers.frame(&f.controllers(), &[])?)
        }
        Ok(all)
    }
}
/// What is in their hands while they use the taskbar.
fn controllers(gpu: &Arc<Gpu>) -> Result<Wear> {
    static MODEL: LazyLock<Arc<Model>> = LazyLock::new(|| {
        let file = include_bytes!("../../assets/controllers.glb");
        Arc::new(super::model::read(file).expect("the controllers' model"))
    });
    let plain = Skin::plain(gpu)?;
    let looks = MODEL.parts.iter().map(|part| {
        let grey = match part.material.as_str() {
            "Shell" => 0.86,
            "Plate" => 0.13,
            _ => 0.24,
        };
        let look = Look {
            picture: None,
            color: [grey; 3],
            look: Default::default(),
            solid: 1.,
            holes: false,
            thin: false,
        };
        (plain.clone(), look)
    });
    let whole: Vec<_> = MODEL.parts.iter().map(|_| None).collect();
    let shape = Shape::new(gpu, &MODEL, &whole, &[true; 2])?;
    Ok(Wear::new(MODEL.clone(), shape, looks.collect()))
}
/// By the body's parts, the indices of the triangles these items leave of it,
/// where they hide any. A triangle goes if its middle is on black.
fn left(avatar: &Avatar, body: &Model, items: &[&Item]) -> Result<Vec<Option<Vec<u32>>>> {
    let mut left: Vec<Option<Vec<u32>>> = body.parts.iter().map(|_| None).collect();
    for (material, file) in items.iter().flat_map(|i| &i.hides) {
        let (rgba, [w, h]) = picture(&avatar.get(file)?).with_context(|| file.clone())?;
        let dark = |uv: [f32; 2]| {
            let at = |v: f32, n: u32| ((v * n as f32).max(0.) as usize).min(n as usize - 1);
            rgba[(at(uv[1], h) * w as usize + at(uv[0], w)) * 4] < 128
        };
        for (part, left) in body.parts.iter().zip(&mut left) {
            if part.material != *material {
                continue;
            }
            let all = left.as_ref().unwrap_or(&part.indices);
            let stays = all.as_chunks::<3>().0.iter().filter(|corners| {
                let uv = corners.map(|i| part.rest[i as usize].uv);
                !dark([0, 1].map(|k| (uv[0][k] + uv[1][k] + uv[2][k]) / 3.))
            });
            *left = Some(stays.flatten().copied().collect())
        }
    }
    Ok(left)
}
/// What to put on.
#[derive(Clone)]
pub enum Which {
    /// One that is here.
    Known(Arc<Avatar>),
    /// Someone else's.
    Of(Arc<super::Parts>, Fetch),
}
impl Which {
    /// Whoever looks like this, whose files are got like that.
    pub fn of(look: &super::Look, fetch: impl FnOnce() -> Fetch) -> Self {
        if look.parts.is_empty() {
            Self::Known(Avatar::tworpian())
        } else {
            Self::Of(look.parts.clone(), fetch())
        }
    }
    fn parts(&self) -> &Arc<super::Parts> {
        match self {
            Self::Known(avatar) => &avatar.parts,
            Self::Of(parts, _) => parts,
        }
    }
}
/// Someone who has something on, or is about to.
#[derive(Default)]
pub struct Dressing {
    wanted: Option<(Arc<super::Parts>, Vec<String>)>,
    /// The avatar they have, whose files need not be read again.
    avatar: Option<Arc<Avatar>>,
    coming: Option<mpsc::Receiver<Coming>>,
    /// Whoever dresses them gives up once this is gone.
    patience: Arc<()>,
    dressed: Option<Dressed>,
    /// What a picture of all of them shows, if they are shown off.
    pub whole: Option<Frame>,
    /// As they were at the last step.
    pub seen: Vec<Arc<Worn>>,
    /// Whether that is for their own eyes.
    pub own: bool,
    /// Why they are not dressed as they want to be.
    pub trouble: Option<String>,
}
enum Coming {
    Dressed(Arc<Avatar>, Box<Dressed>),
    Failed(String),
}
impl Dressing {
    fn wants(&self, parts: &Arc<super::Parts>, worn: &[String]) -> bool {
        (self.wanted.as_ref()).is_some_and(|(p, w)| p == parts && w == worn)
    }
    /// Whether they wear what someone who looks like this does, or will soon.
    pub fn has(&self, look: &super::Look) -> bool {
        self.wants(&look.parts, &look.worn)
    }
    /// Have them wear this from now on. Without a GPU, as in most tests,
    /// nobody is seen.
    pub fn wear(&mut self, gpu: Option<&Arc<Gpu>>, which: &Which, worn: &[String], seed: u32) {
        let Some(gpu) = gpu.cloned() else { return };
        let parts = which.parts();
        if self.wants(parts, worn) {
            return;
        }
        self.wanted = Some((parts.clone(), worn.to_vec()));
        self.patience = Arc::default();
        self.trouble = None;
        let which = match &self.avatar {
            Some(known) if known.parts == *parts => Which::Known(known.clone()),
            _ => which.clone(),
        };
        let (tell, coming) = mpsc::channel();
        self.coming = Some(coming);
        let bare = self.dressed.is_none();
        let (worn, patience) = (worn.to_vec(), Arc::downgrade(&self.patience));
        let before = (self.dressed.as_ref()).map_or_else(Skins::new, |d| d.skins.clone());
        std::thread::spawn(move || {
            let put_on = |avatar: &Arc<Avatar>, worn: &[String]| {
                let worn = avatar.folder.settle(worn.to_vec());
                let dressed = Dressed::new(&gpu, avatar, &worn, seed, &before)?;
                Ok::<_, anyhow::Error>(Coming::Dressed(avatar.clone(), Box::new(dressed)))
            };
            // Nobody is invisible while their avatar is on its way.
            if bare
                && let Which::Of(..) = which
                && let Ok(first) = put_on(&Avatar::tworpian(), &[])
            {
                drop(tell.send(first))
            }
            let dress = || {
                let avatar = match &which {
                    Which::Known(avatar) => avatar.clone(),
                    Which::Of(parts, fetch) => Arc::new(Avatar::of(parts, fetch.clone())?),
                };
                put_on(&avatar, &worn)
            };
            let mut tries = 0;
            while patience.strong_count() > 0 {
                tries += 1;
                match dress() {
                    Ok(done) => return drop(tell.send(done)),
                    Err(e) if tries == TRIES || matches!(which, Which::Known(_)) => {
                        return drop(tell.send(Coming::Failed(format!("{e:#}"))));
                    }
                    Err(_) => std::thread::sleep(AGAIN * tries),
                }
            }
        });
    }
    /// Go on to how they are now.
    pub fn step(&mut self, now: &Now, since: f32) {
        match self.coming.as_ref().map(|c| c.try_recv()) {
            Some(Ok(Coming::Dressed(avatar, dressed))) => {
                self.avatar = Some(avatar);
                self.dressed = Some(*dressed);
                self.whole = None
            }
            Some(Ok(Coming::Failed(why))) => {
                eprintln!("avatar: {why}");
                self.trouble = Some(why)
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => self.coming = None,
            _ => {}
        }
        let Some(dressed) = &mut self.dressed else {
            return;
        };
        dressed.figure.own = self.own;
        dressed.figure.step(now, since);
        if now.stance == Stance::Shown && self.whole.is_none() {
            self.whole = Some(Frame::whole(&dressed.figure))
        }
        match dressed.frame() {
            Ok(seen) => self.seen = seen,
            Err(e) => eprintln!("avatar: {e:#}"),
        }
    }
    /// Their avatar and what they have on of it, once it has come.
    pub fn on(&self) -> Option<(&Arc<Avatar>, &[String])> {
        let (parts, worn) = self.wanted.as_ref()?;
        let avatar = self.avatar.as_ref().filter(|a| a.parts == *parts)?;
        Some((avatar, worn))
    }
    pub fn figure(&self) -> Option<&Figure> {
        self.dressed.as_ref().map(|d| &d.figure)
    }
}
/// A PNG or JPEG as RGBA.
pub fn picture(bytes: &[u8]) -> Result<(Vec<u8>, [u32; 2])> {
    use gdk_pixbuf::{InterpType, PixbufLoader, prelude::*};
    let loader = PixbufLoader::new();
    // Told its size before it takes that much room.
    loader.connect_size_prepared(|loader, w, h| {
        let most = w.max(h);
        if most > PICTURE {
            let to = |v: i32| (i64::from(v) * i64::from(PICTURE) / i64::from(most)).max(1) as i32;
            loader.set_size(to(w), to(h))
        }
    });
    let read = loader.write(bytes);
    loader.close().and(read).context("it is no picture")?;
    let mut image = loader.pixbuf().context("it is no picture")?;
    if image.width().max(image.height()) > PICTURE {
        image = image
            .scale_simple(PICTURE, PICTURE, InterpType::Bilinear)
            .context("too large")?
    }
    let image = image.add_alpha(false, 0, 0, 0)?;
    let (w, h) = (image.width() as usize, image.height() as usize);
    let (stride, all) = (image.rowstride() as usize, image.read_pixel_bytes());
    ensure!(all.len() >= stride * (h - 1) + w * 4, "it is no picture");
    let rows = (0..h).flat_map(|y| &all[y * stride..y * stride + w * 4]);
    Ok((rows.copied().collect(), [w as u32, h as u32]))
}
