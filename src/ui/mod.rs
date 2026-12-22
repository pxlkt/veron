//! A frame describes both drawing and interaction. The renderer retains the
//! expensive resources by stable key across redraws and hidden frames.
pub mod anim;
mod glass;
pub mod highlight;
pub mod shell;
mod stage;
use crate::{
    chrome,
    geom::*,
    input::Sample,
    layout::Layout,
    registry::{Id, Registry},
    scene::Quad,
    vulkan::{Gpu, Texture},
};
use anyhow::Result;
pub use glass::Backdrop;
pub use highlight::{Highlight, Highlights, Lit};
use std::{collections::BTreeMap, sync::Arc};
#[derive(Default)]
pub struct Desktop {
    /// Seconds on the frame clock. Every animation reads this.
    pub now: f32,
    pub shell: shell::Shell,
    pub layout: Layout,
    pub stage: stage::Stage,
    /// Sounds and haptics to play this frame: what, which hand, where.
    pub cues: Vec<(shell::Cue, usize, Matrix)>,
    /// How hard the game's rumble runs on each hand this frame, 0 to 1.
    pub rumble: [f32; 2],
    /// Each hand's laser this frame: the ray and how far it reaches.
    pub beams: [Option<(Matrix, f32)>; 2],
    /// Where each hand was when this frame's input was read. The beams
    /// are steadied; drawn, each keeps its turn from its hand.
    pub aims: [Option<Matrix>; 2],
    /// How far each hand's fingers are curled, where that is known.
    pub curls: [Option<[f32; 5]>; 2],
    pub feels: [bool; 2],
    /// Hover and press lighting for shell buttons and window controls.
    pub highlights: Highlights,
    pub environment: crate::environment::Environment,
    pub frame: Vec<Spec>,
}
#[derive(Clone, Copy)]
pub enum Action {
    Shell(shell::Btn),
    Chrome(chrome::Part, chrome::Control),
}
pub struct Region {
    /// Left, top, width and height in surface UV.
    pub rect: [f32; 4],
    /// Corner radius as a fraction of the surface's height. Picking and
    /// lighting both follow the rounded shape.
    pub radius: f32,
    pub action: Action,
}
impl Region {
    /// Whether `uv` lies inside the rounded rectangle of a surface whose
    /// size is `size`.
    fn contains(&self, uv: [f32; 2], size: [f32; 2]) -> bool {
        let [l, t, w, h] = self.rect;
        if !(uv[0] >= l && uv[1] >= t && uv[0] < l + w && uv[1] < t + h) {
            return false;
        }
        // Measure in meters so the corners stay round on wide surfaces.
        let r = (self.radius * size[1])
            .min(w * size[0] / 2.)
            .min(h * size[1] / 2.);
        let corner = |v: f32, lo: f32, extent: f32, scale: f32| {
            let (p, half) = ((v - lo - extent / 2.) * scale, extent * scale / 2.);
            (p.abs() - half + r).max(0.)
        };
        let dx = corner(uv[0], l, w, size[0]);
        let dy = corner(uv[1], t, h, size[1]);
        dx.hypot(dy) <= r
    }
}
pub struct Hit {
    pub distance: f32,
    pub action: Action,
}
pub type Draw = Box<dyn Fn(&mut Texture, &Texture) -> Result<()>>;
#[derive(Clone, Copy, PartialEq)]
pub enum Material {
    /// The drawing is the surface.
    Plain,
    /// The drawing sits on glass that blurs what is behind it. One region
    /// may be lit for hover and press.
    Glass(Option<Highlight>),
}
pub struct Spec {
    pub material: Material,
    pub key: String,
    pub owner: Option<Id>,
    pub pose: Matrix,
    /// The picture's size in meters, which sets its resolution.
    pub size: [f32; 2],
    /// Drawn this many times its size, as it shrinks or grows in motion,
    /// at the picture's own resolution.
    pub scale: f32,
    pub order: ZOrder,
    pub alpha: f32,
    pub regions: Vec<Region>,
    /// Whether all of the surface stops a laser, or only its regions do.
    pub solid: bool,
    pub revision: Option<String>,
    pub draw: Draw,
}
impl Spec {
    pub fn place(&self) -> Placement {
        Placement::flat(self.pose, self.size.map(|v| v * self.scale))
    }
    /// What a ray meets on the surface's regions, which may reach past what
    /// is drawn.
    pub fn hit(&self, ray: Matrix) -> Option<Hit> {
        let (distance, at) = Pose(ray).ray_plane(self.pose)?;
        let size = self.place().size;
        let uv = std::array::from_fn(|i| at[i] as f32 / size[i] + 0.5);
        self.regions.iter().rev().find_map(|region| {
            region.contains(uv, size).then_some(Hit {
                distance,
                action: region.action,
            })
        })
    }
}
/// The first surface a laser meets: how far along it, what pressing there
/// does if anything, and the surface.
pub struct Touch<'a> {
    pub distance: f32,
    pub action: Option<Action>,
    pub spec: &'a Spec,
}
/// What `ray` meets first in the frame. A solid surface stops it anywhere;
/// the others only where they have something to press.
pub fn touch(frame: &[Spec], ray: Matrix) -> Option<Touch<'_>> {
    frame
        .iter()
        .filter_map(|spec| {
            let hit = spec.hit(ray);
            let distance = match &hit {
                Some(hit) => hit.distance,
                None if spec.solid && spec.alpha > 0. => spec.place().hit(ray)?.0,
                None => return None,
            };
            Some(Touch {
                distance,
                action: hit.map(|h| h.action),
                spec,
            })
        })
        .min_by(|a, b| a.distance.total_cmp(&b.distance))
}
pub fn prepare(r: &mut Registry) {
    let mut frame = chrome::surfaces(r);
    let d = &r.desktop;
    // Window chrome steps away with its windows in theater.
    let theater = (1. - d.shell.theater.amount(d.now) * 2.).max(0.);
    for p in &mut frame {
        let born = p.owner.map_or(1., |id| d.stage.chrome(id, d.now));
        p.alpha *= theater * d.shell.veil() * born;
        if theater < 1. {
            p.regions.clear()
        }
    }
    // An invisible resize handle still has to be found by the pointer.
    frame.retain(|p| p.alpha > 0. || !p.regions.is_empty());
    frame.extend(shell::surfaces(r));
    r.desktop.frame = frame;
}
/// The nearest client window under a hand's laser.
#[derive(Clone, Copy, Debug)]
pub struct Client {
    pub distance: f32,
    pub id: Id,
}
/// How far a hand's laser reaches before it meets a client window.
pub fn reach(clients: [Option<Client>; 2], hand: usize) -> f32 {
    clients[hand].map_or(f32::INFINITY, |c| c.distance)
}
#[derive(Default)]
pub struct Router {
    pub capture: Option<Capture>,
    pub buttons: [bool; crate::registry::Action::ALL.len()],
    pub grips: [bool; 2],
    pub clicks: [bool; 2],
    /// The hand whose trigger went down last, which the pointer follows:
    /// the right until the left one clicks.
    left: bool,
    pub last_time: u32,
    /// A grip on a client window that may yet be a tap: a right click.
    pub tap: Option<Tap>,
    /// A grip tap just made on a client window, by this hand: the pointer
    /// right-clicks where it began.
    pub tapped: Option<usize>,
    /// The size last asked of a window being resized.
    pub asked: Option<[i32; 2]>,
}
#[derive(Clone, Copy)]
pub enum Capture {
    Primary,
    Grip(usize),
}
/// A grip let go within `TAP` seconds without moving the laser `SLACK` is a
/// tap.
#[derive(Clone, Copy)]
pub struct Tap {
    pub hand: usize,
    pub time: u32,
    pub ray: Matrix,
    /// How far along the laser it met the window.
    pub distance: f32,
}
pub const TAP: f32 = 0.25;
/// How far a laser moves, in radians, before a press becomes a drag: the
/// same at any distance.
pub const DRAG: f32 = 0.06;
/// The same for a grip: squeezing turns the hand more than a finger does.
pub const SLACK: f32 = 0.11;
/// How far the laser `from` has moved to `to`, as the angle at its origin
/// between the point it met `distance` along it and where `to` points at
/// that distance: turning the hand and moving it both count.
pub fn moved(from: Matrix, to: Matrix, distance: f32) -> f32 {
    let (a, b) = (Pose(from), Pose(to));
    let (o, d) = (a.origin(), a.axis(2));
    let (p, e) = (b.origin(), b.axis(2));
    let was: [f32; 3] = std::array::from_fn(|i| -d[i]);
    let now: [f32; 3] = std::array::from_fn(|i| p[i] - e[i] * distance - o[i]);
    let length = crate::geom::dot(now, now).sqrt();
    if length < 1e-6 {
        return std::f32::consts::PI;
    }
    (crate::geom::dot(was, now) / length).clamp(-1., 1.).acos()
}
impl Router {
    /// The hand the trigger pointer follows.
    pub fn hand(&self) -> usize {
        usize::from(!self.left)
    }
    pub fn deliver(
        &mut self,
        r: &mut Registry,
        s: &Sample,
        time: u32,
        clients: [Option<Client>; 2],
    ) -> bool {
        // Routing below says what is under the pointer, near it and held
        // this frame.
        let h = &mut r.desktop.highlights;
        (h.hover, h.held) = (None, None);
        h.near.clear();
        for hand in 0..2 {
            if s.clicks[hand] && !self.clicks[hand] {
                self.left = hand == 0
            }
        }
        // The hand that scrolls points, too, unless something is held.
        let idle = self.capture.is_none() && !s.clicks.contains(&true);
        if let Some(hand) = s.stick
            && idle
            && s.poses[hand].is_some()
            && s.scroll[1].abs() > crate::input::SCROLL_REST.max(s.scroll[0].abs())
        {
            self.left = hand == 0
        }
        shell::shortcuts(self, r, s, clients);
        let shell = self.capture.is_none() && shell::route(self, r, s, clients);
        let consumed = shell || self.controls(r, s, time, clients);
        r.desktop.beams = std::array::from_fn(|i| {
            let ray = s.poses[i]?;
            let held = match self.capture {
                Some(Capture::Grip(hand)) => Some(hand),
                Some(Capture::Primary) => Some(self.hand()),
                None => None,
            };
            if held.is_some_and(|hand| hand != i) {
                return None;
            }
            // The laser stops at the first thing it meets: a surface of the
            // shell, a window's controls or a client window.
            let distance = touch(&r.desktop.frame, ray)
                .map(|t| t.distance)
                .into_iter()
                .chain(clients[i].map(|c| c.distance))
                .min_by(f32::total_cmp)
                .or_else(|| {
                    let id = r.desktop.layout.drag?.id();
                    Pose(ray)
                        .ray_plane(r.windows.get(&id)?.transform)
                        .map(|v| v.0)
                })?;
            (distance < 10.).then_some((ray, distance))
        });
        let d = &mut r.desktop;
        (d.aims, d.curls, d.feels) = (s.hands, s.curls, s.feels);
        self.buttons = s.buttons;
        self.grips = s.grips;
        self.clicks = s.clicks;
        consumed
    }
}
pub fn isolate(result: Result<()>, name: &str) -> Result<()> {
    if let Err(e) = result {
        if e.downcast_ref::<ash::vk::Result>() == Some(&ash::vk::Result::ERROR_DEVICE_LOST) {
            return Err(e);
        }
        eprintln!("{name}: {e:#}");
    }
    Ok(())
}
/// A picture kept between frames: a window's, or a `Spec`'s drawing.
pub struct Surface {
    pub texture: Texture,
    revision: Option<String>,
    owner: Option<Id>,
    seen: bool,
    /// For glass: the drawing before it is composed over the backdrop,
    /// and what it was last composed with.
    ink: Option<Texture>,
    background: Option<(u64, Matrix)>,
    material: Material,
}
impl Surface {
    pub fn new(g: &Arc<Gpu>, size: [u32; 2]) -> Result<Self> {
        Ok(Self {
            texture: Texture::new(g, size)?,
            revision: None,
            owner: None,
            seen: true,
            ink: None,
            background: None,
            material: Material::Plain,
        })
    }
}
#[derive(Default)]
pub struct Renderer(BTreeMap<String, Surface>);
impl Renderer {
    /// Bring the picture of every surface in the frame up to date.
    pub fn render(&mut self, r: &Registry, g: &Arc<Gpu>, backdrop: &Backdrop) -> Result<()> {
        self.0
            .retain(|_, v| v.owner.is_none_or(|id| r.windows.contains_key(&id)));
        for v in self.0.values_mut() {
            v.seen = false
        }
        for spec in &r.desktop.frame {
            let mut render = || -> Result<()> {
                let size = pixels(spec.size);
                let surface = match self.0.entry(spec.key.clone()) {
                    std::collections::btree_map::Entry::Occupied(v) => v.into_mut(),
                    std::collections::btree_map::Entry::Vacant(v) => {
                        v.insert(Surface::new(g, size)?)
                    }
                };
                surface.owner = spec.owner;
                surface.seen = true;
                let glass = matches!(spec.material, Material::Glass(_));
                let dirty = spec.revision.is_none()
                    || surface.revision != spec.revision
                    || surface.texture.size != size;
                if dirty
                    || glass
                        && (surface.background != Some((backdrop.generation, spec.pose))
                            || surface.material != spec.material)
                {
                    if !surface.texture.ready()? {
                        return Ok(());
                    }
                    if surface.texture.size != size {
                        surface.texture = Texture::new(g, size)?;
                        surface.revision = None
                    }
                    if glass {
                        backdrop.paint(r, spec, surface, g, dirty)?
                    } else {
                        (spec.draw)(&mut surface.texture, backdrop.sky)?;
                        surface.revision = spec.revision.clone()
                    }
                }
                Ok(())
            };
            isolate(render(), &spec.key)?
        }
        Ok(())
    }
    /// The frame's surfaces as they stand in the scene, each with the
    /// picture drawn for it. One not drawn yet is left out.
    pub fn quads<'a>(&'a self, r: &'a Registry) -> impl Iterator<Item = Quad> + 'a {
        r.desktop.frame.iter().filter_map(|spec| self.stand(spec))
    }
    /// Only the one with this key.
    pub fn quad(&self, r: &Registry, key: &str) -> Option<Quad> {
        self.stand(r.desktop.frame.iter().find(|spec| spec.key == key)?)
    }
    fn stand(&self, spec: &Spec) -> Option<Quad> {
        Some(Quad {
            image: self.0.get(&spec.key)?.texture.image()?,
            place: spec.place(),
            alpha: spec.alpha,
            order: spec.order,
        })
    }
}
/// Save premultiplied RGBA as a PNG, over a mid grey so glass and light
/// read clearly, when `VERON_UI_DUMP` names a directory.
#[cfg(test)]
pub fn dump(name: &str, [w, h]: [u32; 2], rgba: &[u8]) -> Result<()> {
    use gdk_pixbuf::{Colorspace, Pixbuf};
    let Ok(dir) = std::env::var("VERON_UI_DUMP") else {
        return Ok(());
    };
    let grey = 0.35 * 255.;
    let flat: Vec<u8> = (rgba.as_chunks::<4>().0.iter())
        .flat_map(|p| {
            let a = p[3] as f32 / 255.;
            [0, 1, 2].map(|i| (p[i] as f32 + grey * (1. - a)).min(255.) as u8)
        })
        .collect();
    let pixbuf = Pixbuf::from_mut_slice(
        flat,
        Colorspace::Rgb,
        false,
        8,
        w as i32,
        h as i32,
        w as i32 * 3,
    );
    pixbuf.savev(format!("{dir}/{name}.png"), "png", &[])?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regions_pick_their_rounded_shape() {
        let round = Region {
            rect: [0.5, 0., 0.25, 1.],
            radius: 0.5,
            action: Action::Shell(shell::Btn::Voice),
        };
        // On a 2 × 0.5 m surface the region is a 0.5 m square, rounded
        // into a circle.
        let size = [2., 0.5];
        assert!(round.contains([0.625, 0.5], size));
        assert!(round.contains([0.625, 0.02], size), "top of the circle");
        assert!(!round.contains([0.51, 0.04], size), "outside its corner");
        assert!(!round.contains([0.8, 0.5], size));
        let square = Region {
            radius: 0.,
            ..round
        };
        assert!(square.contains([0.51, 0.04], size));
    }
    /// A ray from `from` at a point of a surface, given in its UV.
    fn at(spec: &Spec, from: [f32; 3], uv: [f32; 2]) -> (Matrix, f32) {
        let to = Pose(spec.pose).apply([
            (uv[0] - 0.5) * spec.size[0],
            (0.5 - uv[1]) * spec.size[1],
            0.,
        ]);
        let aim: [f32; 3] = std::array::from_fn(|i| to[i] - from[i]);
        let length = crate::geom::dot(aim, aim).sqrt();
        (
            std::array::from_fn(|i| [0., 0., -aim[i] / length, from[i]]),
            length,
        )
    }
    fn wall(key: &str, depth: f32, solid: bool, alpha: f32) -> Spec {
        Spec {
            material: Material::Plain,
            key: key.into(),
            owner: None,
            pose: [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., -depth]],
            size: [1., 1.],
            scale: 1.,
            order: ZOrder::Shell,
            alpha,
            regions: vec![],
            solid,
            revision: None,
            draw: Box::new(|_, _| Ok(())),
        }
    }
    #[test]
    fn a_solid_surface_stops_the_laser_anywhere_on_it() {
        let ray = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
        let first = |frame: &[Spec]| touch(frame, ray).map(|t| (t.spec.key.clone(), t.distance));
        // Only a solid surface that can be seen stops a laser where there
        // is nothing to press.
        assert!(first(&[wall("glow", 1., false, 1.)]).is_none());
        assert!(first(&[wall("gone", 1., true, 0.)]).is_none());
        assert_eq!(first(&[wall("a", 1., true, 1.)]), Some(("a".into(), 1.)));
        // The nearest one has it, whatever order they were drawn in.
        for frame in [
            [wall("far", 2., true, 1.), wall("near", 1.5, true, 1.)],
            [wall("near", 1.5, true, 1.), wall("far", 2., true, 1.)],
        ] {
            assert_eq!(first(&frame), Some(("near".into(), 1.5)));
        }
        // A button behind a solid surface is not pressed through it.
        let mut button = wall("button", 2., false, 1.);
        button.regions.push(Region {
            rect: [0., 0., 1., 1.],
            radius: 0.,
            action: Action::Shell(shell::Btn::Voice),
        });
        let frame = [button, wall("near", 1.5, true, 1.)];
        let t = touch(&frame, ray).unwrap();
        assert!(t.action.is_none() && t.spec.key == "near");
        // Off its edge the surface is not there.
        let mut aside = ray;
        aside[0][3] = 0.6;
        assert!(touch(&frame[1..], aside).is_none());
    }
    #[test]
    fn the_left_trigger_clicks_too_and_the_pointer_follows_it() {
        let mut r = Registry::default();
        shell::update(&mut r, 0);
        shell::update(&mut r, 5000);
        prepare(&mut r);
        let bar = r.desktop.frame.iter().find(|p| p.key == "taskbar").unwrap();
        let region = (bar.regions.iter())
            .find(|g| matches!(g.action, Action::Shell(shell::Btn::Open(_))))
            .unwrap();
        let [x, y, w, h] = region.rect;
        let (ray, _) = at(bar, [-0.2, 1.1, -0.1], [x + w / 2., y + h / 2.]);
        let mut router = Router::default();
        assert_eq!(router.hand(), 1);
        let mut s = Sample::default();
        s.poses[0] = Some(ray);
        (s.clicks[0], s.buttons[0]) = (true, true);
        assert!(router.deliver(&mut r, &s, 5000, [None; 2]));
        assert_eq!(router.hand(), 0);
        shell::update(&mut r, 5600);
        prepare(&mut r);
        assert!(r.desktop.frame.iter().any(|p| p.key == "launcher"));
        // The right trigger takes the pointer back.
        s = Sample::default();
        router.deliver(&mut r, &s, 5620, [None; 2]);
        (s.clicks[1], s.buttons[0]) = (true, true);
        router.deliver(&mut r, &s, 5640, [None; 2]);
        assert_eq!(router.hand(), 1);
    }
    #[test]
    fn a_quick_still_grip_on_a_window_is_a_tap() {
        let ray: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 1.4], [0., 0., 1., 0.]];
        let client = Some(Client {
            distance: 2.,
            id: 1,
        });
        // Down at `ray`, then up at `to` after `ms`.
        let tap = |to: Matrix, ms: u32| {
            let (mut r, mut router) = (Registry::default(), Router::default());
            // Theater keeps windows still, so a grip on one can only tap.
            r.desktop.shell.theater.begin(0., 1);
            let mut s = Sample::default();
            (s.poses[1], s.grips[1]) = (Some(ray), true);
            assert!(router.deliver(&mut r, &s, 1000, [None, client]));
            s.poses[1] = Some(to);
            router.deliver(&mut r, &s, 1000 + ms / 2, [None, client]);
            s.grips[1] = false;
            router.deliver(&mut r, &s, 1000 + ms, [None, client]);
            router.tapped
        };
        assert_eq!(tap(ray, 200), Some(1));
        // A shaking hand is still a tap.
        let shake = Pose(ray).about([0., 1.4, 0.], [0., 1., 0.], 0.08);
        assert_eq!(tap(shake, 200), Some(1));
        // Held on, or moved, it is not: turned or carried sideways alike.
        assert_eq!(tap(ray, 400), None);
        let turned = Pose(ray).about([0., 1.4, 0.], [0., 1., 0.], 0.15);
        assert_eq!(tap(turned, 200), None);
        assert_eq!(tap(Pose(ray).translate_local(0.3, 0., 0.), 200), None);
        assert!(moved(ray, ray, 2.) < 1e-3);
        let far = Pose(ray).translate_local(0.2, 0., 0.);
        assert!((moved(ray, far, 2.) - 0.1f32.atan()).abs() < 1e-4);
    }
    #[test]
    fn the_bare_taskbar_catches_the_laser_and_the_click() {
        let mut r = Registry::default();
        shell::update(&mut r, 0);
        shell::update(&mut r, 5000);
        prepare(&mut r);
        let bar = r.desktop.frame.iter().find(|p| p.key == "taskbar").unwrap();
        assert!(bar.solid && bar.alpha > 0.);
        let hand = [0.2, 1.1, -0.1];
        // Somewhere on the bar with nothing to press, only to hold it by.
        let bare = |a: &Action| matches!(a, Action::Shell(shell::Btn::Grip));
        let (ray, length) = (1..40)
            .map(|i| at(bar, hand, [i as f32 / 40., 0.5]))
            .find(|(ray, _)| {
                touch(&r.desktop.frame, *ray)
                    .unwrap()
                    .action
                    .is_some_and(|a| bare(&a))
            })
            .expect("the taskbar has bare glass");
        let t = touch(&r.desktop.frame, ray).unwrap();
        assert!((t.distance - length).abs() < 1e-4);
        let press = |r: &mut Registry, client: f32| {
            let mut s = Sample::default();
            s.poses[1] = Some(ray);
            s.buttons[0] = true;
            let client = Some(Client {
                distance: client,
                id: 1,
            });
            let consumed = Router::default().deliver(r, &s, 0, [None, client]);
            (consumed, r.desktop.beams)
        };
        // A window behind the bar: the laser ends on the bar and the click
        // stays there.
        let (consumed, beams) = press(&mut r, length + 1.);
        assert!(consumed);
        assert!(beams[0].is_none());
        assert!((beams[1].unwrap().1 - length).abs() < 1e-4);
        assert!(r.commands.is_empty());
    }
    #[test]
    #[ignore = "needs Vulkan"]
    fn headless_surfaces_retain_textures_and_isolate_errors() -> Result<()> {
        let gpu = Gpu::new()?;
        let sky = Texture::new(&gpu, [4, 4])?;
        let mut renderer = Renderer::default();
        let mut r = Registry::default();
        for key in ["broken", "ok"] {
            r.desktop.frame.push(Spec {
                material: Material::Plain,
                key: key.into(),
                owner: None,
                pose: [[0.; 4]; 3],
                size: [0.01; 2],
                scale: 1.,
                order: ZOrder::Chrome,
                alpha: 1.,
                regions: vec![],
                solid: false,
                revision: Some("static".into()),
                draw: Box::new(move |tex, _| {
                    if key == "broken" {
                        anyhow::bail!("injected draw failure")
                    }
                    tex.upload(&[88; 12 * 12 * 4])
                }),
            })
        }
        renderer.render(
            &r,
            &gpu,
            &Backdrop {
                sky: &sky,
                windows: Default::default(),
                generation: 1,
            },
        )?;
        assert_eq!(
            renderer.0.get_mut("ok").unwrap().texture.pixels()?,
            vec![88; 12 * 12 * 4]
        );
        r.desktop.frame.clear();
        renderer.render(
            &r,
            &gpu,
            &Backdrop {
                sky: &sky,
                windows: Default::default(),
                generation: 1,
            },
        )?;
        assert!(!renderer.0["ok"].seen);
        assert!(isolate(Err(ash::vk::Result::ERROR_DEVICE_LOST.into()), "gpu").is_err());
        Ok(())
    }
}
