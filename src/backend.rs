//! Everything the compositor's thread does with the GPU each frame: the
//! windows' pictures, the shell's, the environment's light, and the scene
//! they all stand in, which the presenter draws for the headset.
use crate::{
    capture::{Crop, Image, Shot},
    environment::{Clock, Film, Hall, Lighting, Room, Sky, World},
    lobby,
    registry::{Id, Registry},
    scene::{self, Beam, Quad, Scene, cast},
    share::{Stream, Told},
    ui::{
        Backdrop, Renderer, Surface, isolate,
        shell::{self, share::What},
    },
    vr::headset::Headset,
    vulkan::{Gpu, Raster, Texture, Viewport},
};
use anyhow::Result;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, PoisonError},
    time::Instant,
};
/// The panorama that glass and drop zones blur. Nobody sees it sharp: the
/// scene draws the environment itself. A small one for headless tests.
const PANORAMA: [u32; 2] = [1024, 512];
const PANORAMA_HEADLESS: [u32; 2] = [256, 128];
/// Window textures that have content, for glass and the theater glow.
fn films(panels: &BTreeMap<Id, Panel>) -> BTreeMap<Id, &Texture> {
    panels
        .iter()
        .filter(|(_, p)| p.revision > 0)
        .map(|(&id, p)| (id, &p.surface.texture))
        .collect()
}
/// Read the 8-byte test tag from a window's first shm buffer, if it is one.
#[cfg(test)]
fn buffer_tag(w: &crate::registry::Window) -> Option<u64> {
    let layer = w.layers.first()?;
    let mut tag = None;
    let _ = smithay::wayland::shm::with_buffer_contents(&layer.buffer, |ptr, len, data| {
        let off = data.offset as usize;
        if off + 8 <= len {
            let mut bytes = [0u8; 8];
            // SAFETY: `ptr` is valid for `len` bytes and `off + 8 <= len`.
            unsafe { std::ptr::copy_nonoverlapping(ptr.add(off), bytes.as_mut_ptr(), 8) };
            tag = Some(u64::from_ne_bytes(bytes));
        }
    });
    tag
}
/// What the camera's window shows is drawn this large and at most this often a
/// second, and its photos this large.
const FINDER: [u32; 2] = [640, 360];
const FINDS: f32 = 30.;
const PHOTO: [u32; 2] = [2560, 1440];
struct Panel {
    surface: Surface,
    revision: u64,
    #[cfg(test)]
    tag: u64,
}
/// What was on theater's screen: this picture of a window, or none.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    /// It is not known yet.
    Nothing,
    Dark,
    Window(Id, u64),
}
pub struct Backend {
    panels: BTreeMap<Id, Panel>,
    ui: Renderer,
    /// Where the scene is drawn for the eyes. There is none in a headless
    /// run, and veron is often out of the one there is.
    pub headset: Option<Headset>,
    pub gpu: Arc<Gpu>,
    room: Option<(World, Hall)>,
    clock: Clock,
    lighting: Lighting,
    film: Film,
    panorama: Texture,
    /// The scene as last described, and the sky it was built with.
    scene: Option<Arc<Scene>>,
    last_sky: Option<Sky>,
    /// Screenshots that could not be started, to report like the rest.
    spoiled: Vec<anyhow::Error>,
    /// The windows other apps are shown, by the number of their request,
    /// and which picture of the window they had last.
    streams: BTreeMap<u32, (Arc<Mutex<Stream>>, u64)>,
    /// What the lobby is shown, and which picture of the screen it had last.
    lobby: Option<(lobby::film::Film, Arc<lobby::hall::Hall>, Shown)>,
    /// We ourselves, while a panel shows us.
    mirror: Option<Viewport>,
    /// What the camera sees, while it is out, and when that was drawn.
    finder: Option<(Viewport, f32)>,
    /// Its photos on their way, and what became of others.
    photos: Vec<Shot>,
    blurred: Vec<anyhow::Error>,
}
impl Backend {
    #[cfg(test)]
    pub fn texture(&mut self, id: Id) -> &mut Texture {
        &mut self.panels.get_mut(&id).unwrap().surface.texture
    }
    /// The scene as the last frame described it.
    #[cfg(test)]
    pub fn world(&self) -> Arc<Scene> {
        self.scene.clone().unwrap()
    }
    /// `headset` makes the way into VR, given the GPU to draw with.
    pub fn new(headset: Option<impl FnOnce(Arc<Gpu>) -> Headset>) -> Result<Self> {
        let gpu = Gpu::new()?;
        let panorama = if headset.is_none() {
            PANORAMA_HEADLESS
        } else {
            PANORAMA
        };
        Ok(Self {
            panels: Default::default(),
            ui: Default::default(),
            headset: headset.map(|make| make(gpu.clone())),
            room: None,
            clock: Clock::default(),
            lighting: Lighting::new(&gpu, panorama)?,
            film: Film::new(&gpu)?,
            panorama: Texture::new(&gpu, panorama)?,
            scene: None,
            last_sky: None,
            spoiled: vec![],
            streams: Default::default(),
            lobby: None,
            mirror: None,
            finder: None,
            photos: vec![],
            blurred: vec![],
            gpu,
        })
    }
    /// Whether the last frame's environment is the real world.
    pub fn wants_real(&self) -> bool {
        self.last_sky.is_some_and(|sky| sky.wants_real())
    }
    /// Light the panorama as the environment looks this frame.
    fn light(&mut self, sky: &Sky, screen: Option<Id>) -> Result<()> {
        let windows = films(&self.panels);
        if let (Some(_), Some(screen)) = (sky.glow, screen.and_then(|id| windows.get(&id))) {
            self.film.update(screen)?
        }
        self.lighting
            .update(sky, &mut self.panorama, &self.film.texture)?;
        let Some(Room { world, .. }) = sky.room else {
            self.room = None;
            return Ok(());
        };
        if self.room.as_ref().is_none_or(|(built, _)| *built != world) {
            self.room = Some((world, Hall::new(&self.gpu, world)?))
        }
        let screen = screen.and_then(|id| windows.get(&id)).copied();
        if let Some((_, hall)) = &mut self.room {
            hall.update(sky, &self.film, screen)?
        }
        Ok(())
    }
    pub fn render(&mut self, r: &Registry, imports: &crate::vulkan::Imports) -> Result<()> {
        self.panels.retain(|id, _| r.windows.contains_key(id));
        for (&id, w) in &r.windows {
            let mut render = || -> Result<()> {
                if !r.drawn(id) {
                    return Ok(());
                }
                let size = w.size();
                let panel = match self.panels.entry(id) {
                    std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::btree_map::Entry::Vacant(e) => e.insert(Panel {
                        surface: Surface::new(&self.gpu, size)?,
                        revision: 0,
                        #[cfg(test)]
                        tag: 0,
                    }),
                };
                let surface = &mut panel.surface;
                if panel.revision != w.revision {
                    if !surface.texture.ready()? {
                        return Ok(());
                    }
                    if surface.texture.size != size {
                        surface.texture = Texture::new(&self.gpu, size)?
                    }
                    surface.texture.compose(&w.layers, w.bounds.loc, imports)?;
                    panel.revision = w.revision;
                    #[cfg(test)]
                    if let Some(tag) = buffer_tag(w) {
                        panel.tag = tag;
                    }
                }
                Ok(())
            };
            isolate(render(), &format!("window {id}"))?
        }
        self.share(r);
        self.project(r);
        // The environment is lit by this frame's windows, and the UI's glass
        // blurs both.
        let screen = (r.desktop.shell.theater.screen)
            .filter(|id| self.panels.get(id).is_some_and(|p| p.revision > 0));
        let sky = self.clock.sky(&r.desktop, screen.is_some());
        isolate(self.light(&sky, screen), "environment")?;
        if let (Some((_, hall)), Some(splash)) = (&mut self.room, &r.desktop.shell.splash) {
            isolate(hall.stir(splash), "water")?
        }
        let backdrop = Backdrop {
            sky: &self.panorama,
            windows: films(&self.panels),
            generation: self.lighting.generation,
        };
        self.ui.render(r, &self.gpu, &backdrop)?;
        self.last_sky = Some(sky);
        let scene = Arc::new(self.scene(r, sky)?);
        if let Some(h) = &self.headset {
            h.show(scene.clone())
        }
        self.scene = Some(scene);
        Ok(())
    }
    /// Compose only a late theater-screen update and publish a new scene
    /// before the headset's beat arrives.
    pub fn catch_up(&mut self, r: &Registry, imports: &crate::vulkan::Imports) -> Result<bool> {
        let Some(id) = r.desktop.shell.theater.screen else {
            return Ok(false);
        };
        let (Some(w), Some(sky)) = (r.windows.get(&id), self.last_sky) else {
            return Ok(false);
        };
        if !r.drawn(id) {
            return Ok(false);
        }
        let Some(panel) = self.panels.get_mut(&id) else {
            return Ok(false);
        };
        if panel.revision == w.revision {
            return Ok(false);
        }
        let texture = &mut panel.surface.texture;
        let mut compose = || -> Result<()> {
            if !texture.ready()? {
                return Ok(());
            }
            let size = w.size();
            if texture.size != size {
                *texture = Texture::new(&self.gpu, size)?
            }
            texture.compose(&w.layers, w.bounds.loc, imports)?;
            panel.revision = w.revision;
            Ok(())
        };
        // As in `render`: what a client gets wrong ends nothing but its picture.
        isolate(compose(), &format!("window {id}"))?;
        if panel.revision != w.revision {
            return Ok(false);
        }
        #[cfg(test)]
        if let Some(tag) = buffer_tag(w) {
            panel.tag = tag;
        }
        let scene = Arc::new(self.scene(r, sky)?);
        if let Some(h) = &self.headset {
            h.show(scene.clone())
        }
        self.scene = Some(scene);
        Ok(true)
    }
    /// Pass the windows' new pictures on to the apps that are shown them. The
    /// whole view is the headset's to pass on.
    fn share(&mut self, r: &Registry) {
        let shares = &r.desktop.shell.share.shares;
        self.streams
            .retain(|id, _| shares.iter().any(|s| s.id == *id));
        let stream = |size| (Arc::new(Mutex::new(Stream::new(size))), 0);
        let mut audience = vec![];
        for share in shares {
            let What::Window(id) = share.what else {
                let (stream, _) =
                    (self.streams.entry(share.id)).or_insert_with(|| stream(cast::SIZE));
                audience.push(stream.clone());
                continue;
            };
            let (Some(w), Some(panel)) = (r.windows.get(&id), self.panels.get(&id)) else {
                continue;
            };
            let texture = &panel.surface.texture;
            let Some(part) = w.part(texture.size).filter(|_| panel.revision > 0) else {
                continue;
            };
            let size = [part[2] - part[0], part[3] - part[1]].map(|v| v as u32);
            let (stream, revision) = (self.streams.entry(share.id)).or_insert_with(|| stream(size));
            let changed = std::mem::replace(revision, panel.revision) != panel.revision;
            let mut stream = stream.lock().unwrap_or_else(PoisonError::into_inner);
            if let Err(e) = stream.feed(&self.gpu, texture, part, changed) {
                eprintln!("sharing a window: {e:#}")
            }
        }
        if let Some(h) = &self.headset {
            h.cast(&audience)
        }
    }
    /// Show the lobby what is on theater's screen.
    fn project(&mut self, r: &Registry) {
        let s = &r.desktop.shell;
        let Some((hall, quality)) = s.lobby.link.film() else {
            self.lobby = None;
            return;
        };
        let film = match self.lobby.take() {
            Some(film) if film.0.quality == quality && Arc::ptr_eq(&film.1, hall) => film,
            before => {
                drop(before);
                (
                    lobby::film::Film::new(hall.clone(), quality),
                    hall.clone(),
                    Shown::Nothing,
                )
            }
        };
        let (film, _, shown) = self.lobby.insert(film);
        let Some(id) = s.theater.screen.filter(|_| s.theater.active()) else {
            if std::mem::replace(shown, Shown::Dark) != Shown::Dark {
                film.darken()
            }
            return;
        };
        let (Some(w), Some(panel)) = (r.windows.get(&id), self.panels.get(&id)) else {
            return;
        };
        let texture = &panel.surface.texture;
        if let Some(part) = w.part(texture.size).filter(|_| panel.revision > 0) {
            let now = Shown::Window(id, panel.revision);
            let changed = std::mem::replace(shown, now) != now;
            if let Err(e) = film.feed(&self.gpu, texture, part, changed) {
                eprintln!("lobby: {e:#}")
            }
        }
    }
    /// Who we are ourselves, to be looked at on the panels that show it.
    fn mirror(&mut self, r: &Registry) -> Result<Vec<Quad>> {
        let places = shell::dressing::mirrors(&r.desktop);
        let subject = shell::dressing::subject(&r.desktop);
        let Some((view, person)) = subject.filter(|_| !places.is_empty()) else {
            self.mirror = None;
            return Ok(vec![]);
        };
        let mut mirror = match self.mirror.take() {
            Some(mirror) => mirror,
            None => Viewport::new(&Raster::new(&self.gpu, shell::dressing::MIRROR)?)?,
        };
        // While the last one is still being drawn, it is shown once more.
        if mirror.texture.ready()? {
            scene::portrait(&mut mirror, &view, &person)?
        }
        let image = self.mirror.insert(mirror).texture.image();
        let quad = |(place, alpha)| {
            Some(Quad {
                image: image.clone()?,
                place,
                alpha,
                order: crate::geom::ZOrder::Shell,
            })
        };
        Ok(places.into_iter().filter_map(quad).collect())
    }
    /// The world as our camera sees it: the room, the film, and everyone in it.
    /// Nothing else of the desktop is there, nor any camera.
    fn filmed(&self, r: &Registry, mut sky: Sky) -> Result<Scene> {
        let d = &r.desktop;
        // It is as bright as without a panel open.
        sky.shade /= d.shell.dimmed();
        let film = d.shell.theater.screen.and_then(|id| {
            let (w, panel) = (r.windows.get(&id)?, self.panels.get(&id)?);
            Some(Quad {
                image: panel
                    .surface
                    .texture
                    .image()
                    .filter(|_| panel.revision > 0)?,
                place: w.placement(),
                alpha: w.opacity,
                order: w.order,
            })
        });
        let blank = self.ui.quad(r, shell::theater::BLANK);
        Ok(Scene {
            room: self.room.as_ref().and_then(|(_, hall)| hall.standing()),
            sky,
            film: self.film.image(),
            quads: blank.into_iter().chain(film).collect(),
            people: shell::camera::people(r),
            worn: shell::lobby::worn(&r.desktop),
            own: None,
            controllers: false,
            porthole: None,
            beams: [None; 2],
            aims: [None; 2],
            at: Instant::now(),
            #[cfg(test)]
            screen_tag: 0,
        })
    }
    /// The scene of a photo taken now.
    #[cfg(test)]
    pub fn sees(&self, r: &Registry) -> Result<Scene> {
        self.filmed(r, self.last_sky.unwrap())
    }
    /// What the camera sees, on its window.
    fn finder(&mut self, r: &Registry, sky: Sky) -> Result<Option<Quad>> {
        let d = &r.desktop;
        let Some(view) = shell::camera::view(d) else {
            self.finder = None;
            return Ok(None);
        };
        let (mut finder, mut at) = match self.finder.take() {
            Some(finder) => finder,
            None => {
                let raster = Raster::new(&self.gpu, FINDER)?;
                (Viewport::new(&raster)?, f32::NEG_INFINITY)
            }
        };
        // While the last one is still being drawn, it is shown once more. A
        // frame that comes a little early is not left out for that.
        if d.now - at > 0.8 / FINDS && finder.texture.ready()? {
            at = d.now;
            let scene = self.filmed(r, sky)?;
            scene::photograph(&mut finder, &view, &scene, &[], &[])?
        }
        let (finder, _) = self.finder.insert((finder, at));
        let (place, alpha) = shell::camera::finder(d);
        Ok(finder.texture.image().map(|image| Quad {
            image,
            place,
            alpha,
            order: crate::geom::ZOrder::Shell,
        }))
    }
    /// Take a photo of what the camera sees in this frame.
    pub fn photograph(&mut self, r: &Registry) {
        let (Some(view), Some(sky)) = (shell::camera::view(&r.desktop), self.last_sky) else {
            return;
        };
        let whole = Crop {
            tangents: view.fov,
            size: PHOTO,
        };
        let shot = (self.filmed(r, sky)).and_then(|s| Shot::take(&self.gpu, &s, &view, &whole));
        match shot {
            Ok(shot) => self.photos.push(shot),
            Err(e) => self.blurred.push(e),
        }
    }
    /// A photo, once it is ready.
    pub fn photo(&mut self) -> Option<Result<Image>> {
        if let Some(e) = self.blurred.pop() {
            return Some(Err(e));
        }
        let mut done = None;
        self.photos.retain_mut(|shot| {
            if done.is_none() {
                done = shot.developed().transpose()
            } else {
                return true;
            }
            done.is_none()
        });
        done
    }
    /// What the streams have told of themselves since last time.
    pub fn told(&mut self) -> Vec<(u32, [u32; 2], Told)> {
        (self.streams.iter())
            .flat_map(|(&id, (stream, _))| {
                let stream = stream.lock().unwrap_or_else(PoisonError::into_inner);
                std::iter::from_fn(move || Some((id, stream.size, stream.told()?)))
            })
            .collect()
    }
    /// The world as this frame leaves it.
    fn scene(&mut self, r: &Registry, sky: Sky) -> Result<Scene> {
        let d = &r.desktop;
        let windows = r.windows.iter().filter(|(_, w)| w.visible());
        let mut quads: Vec<_> = windows
            .filter_map(|(id, w)| {
                let panel = self.panels.get(id).filter(|p| p.revision > 0)?;
                Some(Quad {
                    image: panel.surface.texture.image()?,
                    place: w.placement(),
                    alpha: w.opacity * d.shell.veil(),
                    order: w.order,
                })
            })
            .collect();
        quads.extend(self.ui.quads(r));
        // The windows to pick from stand on the panel that offers them.
        quads.extend(
            (crate::ui::shell::share::previews(r).into_iter()).filter_map(|(id, place, alpha)| {
                let panel = self.panels.get(&id).filter(|p| p.revision > 0)?;
                Some(Quad {
                    image: panel.surface.texture.image()?,
                    place,
                    alpha,
                    order: crate::geom::ZOrder::Shell,
                })
            }),
        );
        quads.extend(self.mirror(r)?);
        quads.extend(self.finder(r, sky)?);
        Ok(Scene {
            room: self.room.as_ref().and_then(|(_, hall)| hall.standing()),
            sky,
            film: self.film.image(),
            quads,
            people: shell::lobby::people(r),
            worn: shell::lobby::worn(d),
            own: shell::me::person(d),
            controllers: d.shell.theater.menu || !d.shell.me.handed(),
            porthole: d.shell.porthole.seen(d.now),
            beams: d.beams.map(|b| b.map(|(ray, length)| Beam { ray, length })),
            aims: d.aims,
            at: Instant::now(),
            #[cfg(test)]
            screen_tag: d
                .shell
                .theater
                .screen
                .and_then(|id| self.panels.get(&id))
                .map_or(0, |p| p.tag),
        })
    }
    /// Start a screenshot of the scene this frame described, as the left
    /// eye sees it, cropped to the frame with these corners.
    pub fn capture(&mut self, corners: [[f32; 3]; 4]) {
        let shot = (self.headset.as_ref().zip(self.scene.as_ref()))
            .is_some_and(|(h, scene)| h.shoot(scene.clone(), corners));
        if !shot {
            self.spoiled
                .push(anyhow::anyhow!("the headset is not tracking"))
        }
    }
    /// A screenshot, once it is ready.
    pub fn developed(&mut self) -> Option<Result<Image>> {
        (self.spoiled.pop().map(Err)).or_else(|| self.headset.as_mut()?.developed())
    }
}
