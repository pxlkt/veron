//! The world veron draws: the environment, and standing in it every
//! window, panel and control as a sheet with a picture, the controllers
//! and their lasers, all with real depth.
//!
//! The compositor's thread describes the world as a `Scene` once per frame
//! of its own. In VR the `Presenter`'s thread draws the latest one for each
//! eye, as often as the headset asks and from wherever the head is by then,
//! so the picture keeps up with the head whatever the compositor is busy
//! with, and the compositor never waits on the headset's frame clock.
pub mod cast;
mod models;
pub mod presenter;
use crate::{
    environment::{Sky, Standing},
    geom::{Matrix, Placement, Pose, ZOrder, beam},
    vulkan::{self, Draw, Figure, Fill, Image, Mesh, Picture, Sheet, Viewport},
};
use anyhow::Result;
use std::{sync::Arc, time::Instant};

/// Nothing nearer the eye than this is drawn, in meters.
const NEAR: f32 = 0.02;
/// Sheets that share a plane are drawn this share of their distance apart
/// in depth, per step of their order: 0.2 mm at a meter.
const STEP: f32 = 2e-4;
/// Controllers keep this much of their brightness when the environment is
/// fully dimmed, so the hands are never lost.
const PROP_FLOOR: f32 = 0.45;
/// While the real world shows through anywhere, no other color is this much
/// greener than it is red or blue, in linear light: just under what Steam
/// Link begins to see through (`vr::passthrough::THRESHOLD`).
const GUARD: f32 = crate::vr::passthrough::THRESHOLD - 0.03;
/// A laser's width as a share of its length, and its tip's size in meters.
const BEAM_WIDTH: f32 = 1. / 160.;
const TIP: f32 = 0.011;
/// The tip is drawn over what is no more than this far in front of it, so
/// that it is whole on whatever it points at, however that is turned.
const TIP_LIFT: f32 = 0.1;

/// An eye or a camera: where it is in the room, and the tangents of the
/// edges of what it sees: left, right, top and bottom, with y up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub pose: Matrix,
    pub fov: [f32; 4],
}
impl View {
    /// Where a point of the room is in this view's picture, as a share of
    /// its width and height.
    #[cfg(test)]
    pub fn spot(&self, at: [f32; 3]) -> [f32; 2] {
        let mut pose = self.pose;
        for i in 0..3 {
            pose[i][3] = at[i]
        }
        let clip = self.clip(pose).0;
        [0, 1].map(|i| 0.5 + 0.5 * clip[i][3] / clip[3][3])
    }
    /// Something at `pose` in the room, to Vulkan clip space, whose y runs
    /// down and whose depth falls from 1 at `NEAR` toward 0 far away; and
    /// its directions as the eye sees them. Both are rows.
    fn clip(&self, pose: Matrix) -> ([[f32; 4]; 4], [[f32; 3]; 3]) {
        let seen = Pose(pose).within(self.pose);
        let [l, r, t, b] = self.fov;
        let (x, y) = (1. / (r - l), 1. / (t - b));
        let projection = [
            [2. * x, 0., (r + l) * x, 0.],
            [0., -2. * y, -(t + b) * y, 0.],
            [0., 0., 0., NEAR],
            [0., 0., -1., 0.],
        ];
        let clip = projection.map(|p| {
            std::array::from_fn(|c| {
                (0..3).map(|k| p[k] * seen[k][c]).sum::<f32>() + if c == 3 { p[3] } else { 0. }
            })
        });
        (clip, seen.map(|row| [row[0], row[1], row[2]]))
    }
}
/// A picture standing in the world: a window, or a surface of the shell.
#[derive(Clone)]
pub struct Quad {
    pub image: Arc<Image>,
    pub place: Placement,
    pub alpha: f32,
    /// Which is in front where two share a plane. Depth decides otherwise.
    pub order: ZOrder,
}
/// A window into the real world, whose place nothing else in the scene has
/// a say in. It is all there: Steam Link sees through pure green alone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Porthole {
    pub place: Placement,
}
/// A hand's laser: the ray it runs along, and how far before it stops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beam {
    pub ray: Matrix,
    pub length: f32,
}
/// The world at one moment of the compositor's.
pub struct Scene {
    /// The world they are in, once it has been loaded.
    pub room: Option<Standing>,
    pub sky: Sky,
    /// The theater screen's picture, as the light it casts.
    pub film: Arc<Image>,
    pub quads: Vec<Quad>,
    /// Everyone else in the room, behind the desktop as its walls are.
    pub people: Vec<Person>,
    /// What of the room they have on.
    pub worn: Vec<Prop>,
    /// What we see of ourselves.
    pub own: Option<Person>,
    /// Whether the controllers are seen: our own hands may be there instead. If
    /// there are both, those are before the desktop too, round them.
    pub controllers: bool,
    pub porthole: Option<Porthole>,
    pub beams: [Option<Beam>; 2],
    /// Where each hand pointed when the beams were worked out.
    pub aims: [Option<Matrix>; 2],
    pub at: Instant,
    /// Tag copied from the theater screen's composed buffer, for lag tests.
    #[cfg(test)]
    pub screen_tag: u64,
}
impl Scene {
    /// The environment's clock now.
    pub fn seconds(&self) -> f32 {
        self.sky.seconds + self.at.elapsed().as_secs_f32()
    }
    /// The lasers as they run from where the hands point now.
    pub fn beams(&self, hands: [Option<Matrix>; 2]) -> Vec<Beam> {
        follow(self.beams, self.aims, hands)
    }
}
/// Lasers worked out for hands that pointed along `aims`, moved to where
/// the hands point now: each keeps its length, and whatever it was turned
/// by from its hand.
fn follow(
    beams: [Option<Beam>; 2],
    aims: [Option<Matrix>; 2],
    hands: [Option<Matrix>; 2],
) -> Vec<Beam> {
    (0..2)
        .filter_map(|i| {
            let (beam, aimed, hand) = (beams[i]?, aims[i]?, hands[i]?);
            Some(Beam {
                ray: Pose(hand).then(Pose(beam.ray).within(aimed)),
                ..beam
            })
        })
        .collect()
}
/// Someone in their avatar, who stands or sits here.
pub struct Person {
    pub worn: Vec<Arc<vulkan::Worn>>,
    pub pose: Matrix,
}
/// A mesh somewhere in the room.
pub struct Prop {
    pub mesh: Arc<Mesh>,
    pub pose: Matrix,
}
/// Someone on their own, with nothing round them.
pub fn portrait(viewport: &mut Viewport, view: &View, person: &Person) -> Result<()> {
    let (clip, turned) = view.clip(person.pose);
    let people: Vec<_> = (person.worn.iter())
        .map(|worn| Figure {
            worn: worn.clone(),
            clip,
            view: turned,
            shade: 1.,
            near: false,
        })
        .collect();
    viewport.render(&Picture {
        people: &people,
        cut: true,
        ..Default::default()
    })
}
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}
/// Draw what one view sees of the scene at `seconds` on its clock, with
/// the props and lasers that belong in this picture of it.
pub fn draw(
    viewport: &mut Viewport,
    view: &View,
    scene: &Scene,
    seconds: f32,
    props: &[Prop],
    beams: &[Beam],
) -> Result<()> {
    paint(viewport, view, scene, seconds, props, beams, Fill::Real)
}
/// Draw the scene for a picture outside the headset. The headset's cameras are
/// not in reach, so a window into the real world is dark in it.
pub fn photograph(
    viewport: &mut Viewport,
    view: &View,
    scene: &Scene,
    props: &[Prop],
    beams: &[Beam],
) -> Result<()> {
    let seconds = scene.seconds();
    paint(viewport, view, scene, seconds, props, beams, Fill::Dark)
}
fn paint(
    viewport: &mut Viewport,
    view: &View,
    scene: &Scene,
    seconds: f32,
    props: &[Prop],
    beams: &[Beam],
    real: Fill,
) -> Result<()> {
    let sky = &scene.sky;
    let frame = Pose(view.pose).within(sky.frame);
    let params = sky.eye(frame, view.fov, seconds);
    // A picture to keep has neither: the cameras are not in its reach.
    let live = matches!(real, Fill::Real);
    let iris = sky.iris(frame, view.fov).filter(|_| live);
    let guard = if live && (scene.porthole.is_some() || iris.is_some()) {
        GUARD
    } else {
        0.
    };
    let amount = sky.immersion();
    let room = scene.room.as_ref().zip(sky.room).map(|(standing, room)| {
        let [x, y, z] = Pose(Pose(view.pose).within(room.frame)).origin();
        let screen = room.screen();
        let [a, b, c] = screen.center;
        let [yaw, pitch, roll] = screen.angles;
        vulkan::WorldDraw {
            world: room.world as usize,
            geometry: &standing.geometry,
            film: &scene.film,
            views: &standing.views,
            water: standing.water.as_ref(),
            drops: standing.drops,
            house: (standing.house.as_ref()).map(|h| (&h.geometry, &h.views[..])),
            clip: view.clip(room.frame).0,
            amount: room.amount,
            screen: [a, b, c, screen.half[0]],
            orientation: [yaw, pitch, roll, screen.half[1]],
            light: [
                sky.shade,
                sky.glow.map_or(0., |g| g.amount),
                1. - room.blink,
                room.time,
            ],
            // Waves go on between two moments as all else does.
            eye: match standing.water {
                Some(_) => [x, y, z, room.tide + seconds - sky.seconds],
                None => [x, y, z, seconds],
            },
        }
    });
    let shade = PROP_FLOOR + (1. - PROP_FLOOR) * sky.shade.clamp(0., 1.);
    let solid = |props: &[Prop]| -> Vec<_> {
        let draw = |prop: &Prop| {
            let (clip, view) = view.clip(prop.pose);
            Draw {
                mesh: prop.mesh.clone(),
                clip,
                view,
                shade,
            }
        };
        props.iter().map(draw).collect()
    };
    let (meshes, worn) = (solid(props), solid(&scene.worn));
    let figures = |p: &Person, near| -> Vec<_> {
        let (clip, view) = view.clip(p.pose);
        let figure = |worn: &Arc<vulkan::Worn>| Figure {
            worn: worn.clone(),
            clip,
            view,
            shade,
            near,
        };
        p.worn.iter().map(figure).collect()
    };
    let everyone = scene.people.iter().chain(&scene.own);
    let people: Vec<_> = everyone.flat_map(|p| figures(p, false)).collect();
    let holding = scene.own.as_ref().filter(|_| scene.controllers);
    let hands = holding.map_or(vec![], |p| figures(p, true));
    // Farthest first, so what is see-through shows what is behind it. Where
    // two are as far, and on one plane, their order says which is in front.
    let eye = Pose(view.pose).origin();
    let far = |place: &Placement| distance(Pose(place.pose).origin(), eye);
    let pictures =
        (scene.quads.iter()).map(|q| (Fill::Picture(q.image.clone()), q.place, q.alpha, q.order));
    let porthole = (scene.porthole).map(|p| (real, p.place, 1., ZOrder::Window));
    let mut standing: Vec<_> = pictures.chain(porthole).filter(|v| v.2 > 0.).collect();
    // The film is on more than one screen in some rooms.
    let mut others = vec![];
    if let Some(room) = &sky.room {
        for (fill, place, alpha, order) in standing.iter().filter(|v| v.3 == ZOrder::Room) {
            others.extend(
                room.copies(*place)
                    .map(|to| (fill.clone(), to, *alpha, *order)),
            )
        }
    }
    standing.extend(others);
    standing.sort_by(|a, b| far(&b.1).total_cmp(&far(&a.1)).then(a.3.cmp(&b.3)));
    let sheet = |(fill, place, alpha, order): (Fill, Placement, f32, ZOrder)| Sheet {
        fill,
        clip: view.clip(place.pose).0,
        size: place.size,
        curve: place.curve,
        alpha: alpha.min(1.),
        nudge: STEP * order as u32 as f32,
        solid: true,
    };
    let (fixed, standing): (Vec<_>, Vec<_>) =
        (standing.into_iter()).partition(|v| v.3 == ZOrder::Room);
    let (words, standing): (Vec<_>, Vec<_>) =
        (standing.into_iter()).partition(|v| v.3 == ZOrder::Word);
    let words: Vec<_> = words.into_iter().map(sheet).collect();
    let fixed: Vec<_> = fixed.into_iter().map(sheet).collect();
    let mut sheets: Vec<_> = standing.into_iter().map(sheet).collect();
    // Lasers are light: they hide nothing, and end at what they point at.
    let light = |fill, pose, size| Sheet {
        fill,
        clip: view.clip(pose).0,
        size,
        curve: 0.,
        alpha: 1.,
        nudge: STEP * (ZOrder::Shell as u32 + 1) as f32,
        solid: false,
    };
    for b in beams {
        let ribbon = [b.length * BEAM_WIDTH, b.length];
        sheets.push(light(Fill::Ribbon, beam(b.ray, b.length, eye), ribbon))
    }
    for b in beams {
        // It is as round from anywhere: it faces the eye.
        let (at, mut tip) = (Pose(b.ray).translate_local(0., 0., -b.length), view.pose);
        for i in 0..3 {
            tip[i][3] = at[i][3]
        }
        let near = distance(Pose(tip).origin(), eye).max(TIP_LIFT);
        sheets.push(Sheet {
            nudge: TIP_LIFT / near,
            ..light(Fill::Dot, tip, [TIP; 2])
        })
    }
    viewport.render(&Picture {
        world: room,
        sky: (amount < 1. && (amount > 0. || !sky.dark())).then_some(vulkan::Sky {
            params: &params,
            film: &scene.film,
        }),
        iris: iris.as_ref().map(|v| &v[..]),
        fixed: &fixed,
        people: &people,
        worn: &worn,
        hands: &hands,
        meshes: &meshes,
        sheets: &sheets,
        words: &words,
        guard,
        cut: false,
        drained: sky.room.map_or(0., |r| r.drained * r.amount),
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{
        environment::{Environment, FILM},
        geom::dot,
        ui::shell::theater::Glow,
        vulkan::{Gpu, Raster, Texture},
    };
    const LEVEL: Matrix = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]];
    /// A lopsided view, like a real headset's eye.
    pub fn view(pose: Matrix) -> View {
        View {
            pose,
            fov: [-1.39, 1.25, 1.47, -1.46],
        }
    }
    fn sky(environment: Environment) -> Sky {
        Sky {
            room: None,
            environment,
            previous: environment,
            fade: 1.,
            shade: 1.,
            glow: None,
            real: true,
            seconds: 0.,
            frame: LEVEL,
        }
    }
    /// An eye at `at`, turned right by `yaw` and then up by `pitch`.
    pub fn eye(at: [f32; 3], yaw: f32, pitch: f32) -> Matrix {
        let turned = Pose(LEVEL).about([0.; 3], [0., 1., 0.], -yaw);
        let mut m = Pose(turned).about([0.; 3], Pose(turned).axis(0), pitch);
        for i in 0..3 {
            m[i][3] = at[i]
        }
        m
    }
    #[test]
    fn what_is_drawn_solid_lines_up_with_the_sky_behind_it() {
        let v = view(eye([0.3, 1.6, -0.2], 0.4, 0.3));
        let [left, right, top, bottom] = v.fov;
        let mut depths = vec![];
        for local in [
            [0.1, 0.2, -0.5],
            [-0.4, -0.3, -1.],
            [0., 0., -3.],
            [0.6, -0.7, -0.6],
        ] {
            // A point in the room, as the solid pipelines put it on screen.
            let at = Pose(v.pose).translate_local(local[0], local[1], local[2]);
            let (clip, _) = v.clip(at);
            let w = clip[3][3];
            let uv = [0.5 + 0.5 * clip[0][3] / w, 0.5 + 0.5 * clip[1][3] / w];
            depths.push(clip[2][3] / w);
            // The ray eye.frag follows through that pixel, in the room.
            let t = [left + (right - left) * uv[0], top + (bottom - top) * uv[1]];
            let p = Pose(v.pose);
            let ray: [f32; 3] =
                std::array::from_fn(|i| p.axis(0)[i] * t[0] + p.axis(1)[i] * t[1] - p.axis(2)[i]);
            let to: [f32; 3] = std::array::from_fn(|i| at[i][3] - v.pose[i][3]);
            let cosine = dot(ray, to) / (dot(ray, ray) * dot(to, to)).sqrt();
            assert!(cosine > 0.999999, "{local:?}: {cosine}");
        }
        // Depth is 1 at the near limit and falls with distance, never to 0.
        assert!(depths.iter().all(|d| *d > 0. && *d < 1.));
        assert!(depths[0] > depths[1] && depths[1] > depths[2]);
        // Up in the room is the top of the picture, whose first row it is.
        let above = v.clip(Pose(v.pose).translate_local(0., 0.3, -1.)).0;
        let below = v.clip(Pose(v.pose).translate_local(0., -0.3, -1.)).0;
        assert!(above[1][3] / above[3][3] < below[1][3] / below[3][3]);
    }
    #[test]
    fn lasers_follow_the_hands_between_the_compositor_s_frames() {
        let near = |a: Matrix, b: Matrix| {
            (a.as_flattened().iter().zip(b.as_flattened())).all(|(a, b)| (a - b).abs() < 1e-5)
        };
        let aimed = eye([0.2, 1.1, -0.3], 0.3, 0.1);
        let moved = eye([0.25, 1.15, -0.3], 0.5, 0.);
        let beam = Beam {
            ray: aimed,
            length: 1.5,
        };
        // A hand that has moved on takes its laser with it, at its length.
        let now = follow([Some(beam), None], [Some(aimed), None], [Some(moved), None]);
        assert!(now.len() == 1 && near(now[0].ray, moved) && now[0].length == 1.5);
        // A ray steadied away from the hand stays as far from it.
        let steadied = Beam {
            ray: Pose(aimed).translate_local(0.01, 0., 0.),
            ..beam
        };
        let now = follow(
            [None, Some(steadied)],
            [None, Some(aimed)],
            [None, Some(moved)],
        );
        assert!(near(now[0].ray, Pose(moved).translate_local(0.01, 0., 0.)));
        // A hand that is no longer tracked has no laser.
        assert!(follow([Some(beam), None], [Some(aimed), None], [None, None]).is_empty());
    }
    /// A box, for something solid to stand in for a controller.
    pub fn block(g: &Arc<Gpu>) -> Arc<Mesh> {
        let mut vertices = vec![];
        let mut indices = vec![];
        for face in 0..6 {
            let (axis, sign) = (face / 2, if face % 2 == 0 { 1. } else { -1. });
            let mut normal = [0.; 3];
            normal[axis] = sign;
            for corner in 0..4 {
                let (a, b) = ((corner & 1) as f32 - 0.5, (corner >> 1) as f32 - 0.5);
                let mut p = [0.; 3];
                p[axis] = 0.5 * sign;
                p[(axis + 1) % 3] = a;
                p[(axis + 2) % 3] = b;
                vertices.push([
                    p[0] * 0.05,
                    p[1] * 0.05,
                    p[2] * 0.16,
                    normal[0],
                    normal[1],
                    normal[2],
                    a + 0.5,
                    b + 0.5,
                ])
            }
            let first = face as u16 * 4;
            indices.extend([0, 1, 2, 2, 1, 3].map(|i| first + i))
        }
        Mesh::new(g, &vertices, &indices, &[200, 205, 215, 255], [1, 1]).unwrap()
    }
    pub fn png(name: &str, [w, h]: [u32; 2], rgba: &[u8]) -> Result<()> {
        let Ok(dir) = std::env::var("VERON_SCENE_DIR") else {
            return Ok(());
        };
        save(
            &std::path::Path::new(&dir).join(format!("{name}.png")),
            [w, h],
            rgba,
        )
    }
    pub fn save(path: &std::path::Path, [w, h]: [u32; 2], rgba: &[u8]) -> Result<()> {
        let bytes = gdk_pixbuf::glib::Bytes::from(rgba);
        let picture = gdk_pixbuf::Pixbuf::from_bytes(
            &bytes,
            gdk_pixbuf::Colorspace::Rgb,
            true,
            8,
            w as i32,
            h as i32,
            w as i32 * 4,
        );
        picture.savev(path, "png", &[])?;
        Ok(())
    }
    /// A picture of one color, premultiplied.
    pub fn solid(gpu: &Arc<Gpu>, size: [u32; 2], rgba: [u8; 4]) -> Result<Arc<Image>> {
        let mut t = Texture::new(gpu, size)?;
        t.upload(&rgba.repeat((size[0] * size[1]) as usize))?;
        Ok(t.image().unwrap())
    }
    pub fn world(sky: Sky, film: &Arc<Image>, quads: Vec<Quad>) -> Scene {
        Scene {
            room: None,
            sky,
            film: film.clone(),
            quads,
            people: vec![],
            worn: vec![],
            own: None,
            controllers: true,
            porthole: None,
            beams: [None; 2],
            aims: [None; 2],
            at: Instant::now(),
            screen_tag: 0,
        }
    }
    fn brightness(rgba: &[u8]) -> f64 {
        let lit = rgba.as_chunks::<4>().0.iter();
        lit.map(|p| p[0] as f64 + p[1] as f64 + p[2] as f64)
            .sum::<f64>()
            / rgba.len() as f64
    }
    #[test]
    #[ignore = "requires Vulkan"]
    fn the_desktop_is_drawn_over_a_room_and_the_screen_within_it() -> Result<()> {
        use crate::environment::{Film, Hall, World};
        let gpu = Gpu::new()?;
        let size = [480, 512];
        let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
        let film = solid(&gpu, FILM, [20, 20, 20, 255])?;
        let mut hall = Hall::new(&gpu, World::Cinema)?;
        let mut seen = |order: ZOrder, out: f32| -> Result<usize> {
            let quad = Quad {
                image: solid(&gpu, [8, 8], [255, 0, 255, 255])?,
                place: Placement::flat(
                    eye([0., crate::geom::CENTER[1], -out], 0., 0.),
                    [out / 3., out / 6.],
                ),
                alpha: 1.,
                order,
            };
            let mut sky = sky(Environment::Black);
            sky.room = Some(crate::environment::Room {
                world: World::Cinema,
                part: 0,
                time: 0.,
                amount: 1.,
                frame: sky.frame,
                blink: 0.,
                drained: 0.,
                tide: 0.,
            });
            let mut scene = world(sky, &film, vec![quad]);
            scene.room = Some(hall.whole(&sky, &Film::new(&gpu)?, None, false)?);
            let from = view(eye(crate::geom::CENTER, 0., 0.));
            draw(&mut viewport, &from, &scene, 0., &[], &[])?;
            let rgba = viewport.texture.pixels()?;
            let pixels = rgba.as_chunks::<4>().0.iter();
            Ok(pixels
                .filter(|p| p[0] > 200 && p[1] < 60 && p[2] > 200)
                .count())
        };
        // As large to the eye in the open and far behind the stage's wall.
        let whole = seen(ZOrder::Window, 1.)?;
        let (over, within) = (seen(ZOrder::Window, 60.)?, seen(ZOrder::Room, 60.)?);
        assert!(
            whole > 1000 && over.abs_diff(whole) < whole / 10,
            "{over} of {whole}"
        );
        assert_eq!(within, 0);
        assert!(seen(ZOrder::Room, 1.)? > whole * 9 / 10);
        Ok(())
    }
    #[test]
    #[ignore = "requires Vulkan"]
    fn each_eye_sees_a_sharp_whole_environment() -> Result<()> {
        let gpu = Gpu::new()?;
        let size = [960, 1024];
        let raster = Raster::new(&gpu, size)?;
        let mut viewport = Viewport::new(&raster)?;
        let film = solid(&gpu, FILM, [255, 96, 32, 255])?;
        let hand = Prop {
            mesh: block(&gpu),
            pose: eye([0.12, 1.42, -0.42], 0.3, 0.5),
        };
        let mut shot = |sky: &Sky, pose: Matrix, props: &[Prop]| -> Result<Vec<u8>> {
            let scene = world(*sky, &film, vec![]);
            draw(&mut viewport, &view(pose), &scene, 20., props, &[])?;
            viewport.texture.pixels()
        };
        let eyes = [-0.032, 0.032].map(|x| eye([x, 1.6, 0.], 0., 0.));
        let pixel = |data: &[u8], x: u32, y: u32| {
            let at = ((y * size[0] + x) * 4) as usize;
            [data[at], data[at + 1], data[at + 2], data[at + 3]]
        };
        for scene in Environment::ALL {
            let s = sky(scene);
            let [left, right] = eyes.map(|pose| shot(&s, pose, &[]));
            let (left, right) = (left?, right?);
            // The environment is at infinity: both eyes see the same sky.
            assert_eq!(left, right, "{}", scene.name());
            assert!(left.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
            if scene.animated() {
                assert!(brightness(&left) > 2., "{}", scene.name());
            } else {
                let all = match scene {
                    Environment::Passthrough => [0, 255, 0, 255],
                    _ => [0, 0, 0, 255],
                };
                assert!(left.as_chunks::<4>().0.iter().all(|p| *p == all));
            }
            // Whichever way the head turns there is environment: up, down
            // and behind are drawn like ahead, with no edge to look past.
            for (name, yaw, pitch) in [
                ("up", 0., 1.57),
                ("down", 0., -1.57),
                ("behind", std::f32::consts::PI, 0.),
                ("side", 1.57, 0.2),
            ] {
                let around = shot(&s, eye([0., 1.6, 0.], yaw, pitch), &[])?;
                assert!(around.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
                png(&format!("{}-{name}", scene.name()), size, &around)?
            }
            // A controller stands in front, shifted between the eyes.
            let [near_left, near_right] = eyes.map(|pose| shot(&s, pose, &[hand_at(&hand)]));
            let (near_left, near_right) = (near_left?, near_right?);
            assert_ne!(near_left, left);
            assert_ne!(near_left, near_right);
            png(&format!("{}-left", scene.name()), size, &near_left)?;
            png(&format!("{}-right", scene.name()), size, &near_right)?
        }
        // The environment leans back with the desktop: lying back and
        // looking up shows what sitting up and looking ahead did.
        let lanterns = sky(Environment::Lanterns);
        let upright = shot(&lanterns, eyes[0], &[])?;
        let mut leaning = lanterns;
        leaning.frame = eye([0.; 3], 0., 0.9);
        assert_eq!(
            shot(&leaning, eye([-0.032, 1.6, 0.], 0., 0.9), &[])?
                .iter()
                .zip(&upright)
                .filter(|(a, b)| a.abs_diff(**b) > 2)
                .count(),
            0
        );
        // Lit like the panorama: dimmed, cross-fading, and glowing where
        // the theater screen hangs.
        let dim = Sky {
            shade: 0.5,
            ..lanterns
        };
        let ratio = brightness(&shot(&dim, eyes[0], &[])?) / brightness(&upright);
        assert!((ratio - 0.5).abs() < 0.02, "{ratio}");
        let fading = Sky {
            previous: Environment::Black,
            fade: 0.25,
            ..lanterns
        };
        let ratio = brightness(&shot(&fading, eyes[0], &[])?) / brightness(&upright);
        assert!((ratio - 0.25).abs() < 0.02, "{ratio}");
        let glowing = Sky {
            glow: Some(Glow {
                center: [0.5, 0.5],
                extent: [0.1, 0.12],
                amount: 0.5,
            }),
            ..sky(Environment::Black)
        };
        let lit = shot(&glowing, eyes[0], &[])?;
        // Straight ahead is off-center in this lopsided view.
        let [l, r, t, b] = view(eyes[0]).fov;
        let ahead = [
            (-l / (r - l) * size[0] as f32) as u32,
            (t / (t - b) * size[1] as f32) as u32,
        ];
        let [red, green, blue, _] = pixel(&lit, ahead[0], ahead[1]);
        assert!(
            red > 100 && red > green && green > blue,
            "the film's orange"
        );
        assert_eq!(pixel(&lit, 4, 4), [0, 0, 0, 255]);
        png("glow", size, &lit)?;
        // What it costs at a headset's size. Two eyes make a frame.
        let quest = Raster::new(&gpu, [2064, 2208])?;
        let mut big = Viewport::new(&quest)?;
        for scene in Environment::ALL {
            let s = world(sky(scene), &film, vec![]);
            draw(&mut big, &view(eyes[0]), &s, 0., &[], &[])?;
            big.texture.wait()?;
            let start = std::time::Instant::now();
            for frame in 0..10 {
                draw(&mut big, &view(eyes[0]), &s, frame as f32, &[], &[])?;
                big.texture.wait()?
            }
            eprintln!(
                "{}: {:.2} ms per 2064×2208 eye",
                scene.name(),
                start.elapsed().as_secs_f64() * 100.
            )
        }
        Ok(())
    }
    /// The pictures of veron in SteamVR's library and Steam's, assets/steam:
    /// its name over Sclimmer, both apart for Steam to lay one over the
    /// other, and its first letter as the icon. Set `VERON_ART_DIR` to that directory to draw them.
    #[test]
    #[ignore = "requires Vulkan"]
    fn library_art() -> Result<()> {
        crate::icons::register_font();
        let gpu = Gpu::new()?;
        let film = solid(&gpu, FILM, [0; 4])?;
        let scene = world(sky(Environment::Sclimmer), &film, vec![]);
        for (name, [w, h], text, margin) in [
            ("wide", [920, 430], "veron", 0.14),
            ("tall", [600, 900], "veron", 0.14),
            ("hero", [3840, 1240], "", 0.),
            ("logo", [1280, 280], "veron", 0.01),
            ("icon", [512, 512], "v", 0.2),
        ] {
            let mut viewport = Viewport::new(&Raster::new(&gpu, [w, h])?)?;
            let aspect = w as f32 / h as f32;
            let [x, y] = [aspect.max(1.), (1. / aspect).max(1.)].map(|v| v * 0.8);
            let view = View {
                pose: eye([0., 1.6, 0.], 0., 0.),
                fov: [-x, x, y, -y],
            };
            draw(&mut viewport, &view, &scene, 20., &[], &[])?;
            let mut picture = viewport.texture.pixels()?;
            if name == "logo" {
                picture.fill(0)
            }
            if !text.is_empty() {
                title(&mut picture, [w, h], text, margin)?
            }
            if let Some(dir) = std::env::var_os("VERON_ART_DIR") {
                save(
                    &std::path::Path::new(&dir).join(format!("{name}.png")),
                    [w, h],
                    &picture,
                )?
            }
        }
        Ok(())
    }
    /// Write `text` across the middle of a picture, opaque or empty, with a
    /// margin that is this much of its width.
    fn title(rgba: &mut [u8], [w, h]: [u32; 2], text: &str, margin: f64) -> Result<()> {
        use pangocairo::{cairo, pango};
        let mut s = cairo::ImageSurface::create(cairo::Format::ARgb32, w as i32, h as i32)?;
        let c = cairo::Context::new(&s)?;
        let layout = pangocairo::functions::create_layout(&c);
        layout.set_font_description(Some(&pango::FontDescription::from_string(
            "Google Sans Flex Bold 100",
        )));
        layout.set_text(text);
        let (ink, _) = layout.pixel_extents();
        let (w, h) = (w as f64, h as f64);
        let scale = w * (1. - 2. * margin) / ink.width() as f64;
        c.translate(w / 2., h / 2.);
        c.scale(scale, scale);
        let middle = |at: i32, size: i32| -(at as f64 + size as f64 / 2.);
        c.move_to(middle(ink.x(), ink.width()), middle(ink.y(), ink.height()));
        c.set_source_rgb(1., 1., 1.);
        pangocairo::functions::show_layout(&c, &layout);
        drop(c);
        // White, so every channel of the drawing is its coverage.
        let drawn = s.data()?;
        for (under, over) in rgba
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(drawn.as_chunks::<4>().0)
        {
            if under[3] == 0 {
                *under = [255, 255, 255, over[3]];
                continue;
            }
            for v in &mut under[..3] {
                *v = (*v as u32 + (255 - *v as u32) * over[3] as u32 / 255) as u8
            }
        }
        Ok(())
    }
    /// Depth decides what is seen, not the order things are listed in or
    /// the layer they belong to.
    #[test]
    #[ignore = "requires Vulkan"]
    fn what_is_nearer_hides_what_is_farther() -> Result<()> {
        let gpu = Gpu::new()?;
        let size = [200, 200];
        let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
        let film = solid(&gpu, FILM, [0; 4])?;
        let v = View {
            pose: eye([0., 1.5, 0.], 0., 0.),
            fov: [-1., 1., 1., -1.],
        };
        let ahead = |x: f32, z: f32| Pose(v.pose).translate_local(x, 0., -z);
        let quad = |image: &Arc<Image>, pose, width, order| Quad {
            image: image.clone(),
            place: Placement::flat(pose, [width, 0.5]),
            alpha: 1.,
            order,
        };
        let red = solid(&gpu, [8, 8], [255, 0, 0, 255])?;
        let green = solid(&gpu, [8, 8], [0, 255, 0, 255])?;
        // Premultiplied half-transparent white.
        let veil = solid(&gpu, [8, 8], [128, 128, 128, 128])?;
        let clear = solid(&gpu, [8, 8], [0; 4])?;
        // A shell panel at 2 m, listed first and in the front layer, and a
        // window at 1 m covering the left half of it.
        let mut quads = vec![
            quad(&red, ahead(0., 2.), 4., ZOrder::Shell),
            quad(&green, ahead(-0.5, 1.), 1., ZOrder::Window),
        ];
        let mut look = |quads: &[Quad], props: &[Prop], beams: &[Beam]| -> Result<Vec<u8>> {
            let scene = world(sky(Environment::Black), &film, quads.to_vec());
            draw(&mut viewport, &v, &scene, 0., props, beams)?;
            viewport.texture.pixels()
        };
        let px = |data: &[u8], x: usize, y: usize| -> [u8; 3] {
            data[(y * 200 + x) * 4..][..3].try_into().unwrap()
        };
        let seen = look(&quads, &[], &[])?;
        assert_eq!(px(&seen, 60, 100), [0, 255, 0], "the nearer window");
        assert_eq!(px(&seen, 140, 100), [255, 0, 0], "the panel beside it");
        assert_eq!(px(&seen, 100, 20), [0, 0, 0], "the sky above both");
        // A controller between the two is in front of the panel and behind
        // the window, wherever it comes in the drawing.
        let hand = |x: f32, z: f32| Prop {
            mesh: block(&gpu),
            pose: ahead(x, z),
        };
        let seen = look(&quads, &[hand(-0.3, 1.5), hand(0.3, 1.5)], &[])?;
        assert_eq!(px(&seen, 80, 100), [0, 255, 0], "hidden by the window");
        let [r, g, b] = px(&seen, 120, 100);
        assert!(r > 80 && g > 80 && b > 80, "over the panel: {r} {g} {b}");
        // Where a picture is empty there is nothing: what is behind shows,
        // and what is see-through tints it.
        quads[1].image = clear;
        assert_eq!(px(&look(&quads, &[], &[])?, 60, 100), [255, 0, 0]);
        quads[1].image = veil;
        let [r, g, b] = px(&look(&quads, &[], &[])?, 60, 100);
        assert!(r == 255 && (120..136).contains(&g) && g == b, "{r} {g} {b}");
        // Two on one plane: the later layer is in front, listed first or not.
        let flat = [
            quad(&green, ahead(0., 2.), 1., ZOrder::Chrome),
            quad(&red, ahead(0., 2.), 4., ZOrder::Window),
        ];
        assert_eq!(px(&look(&flat, &[], &[])?, 100, 100), [0, 255, 0]);
        // A laser shows over what it points at, and not through what
        // stands in front of it.
        let beam = Beam {
            ray: Pose(ahead(0.3, 0.6)).translate_local(0., -0.1, 0.),
            length: 1.4,
        };
        let lit = look(&quads[..1], &[], &[beam])?;
        let plain = look(&quads[..1], &[], &[])?;
        assert_ne!(lit, plain, "no laser");
        let wall = [
            quads[0].clone(),
            quad(&green, ahead(0., 0.5), 4., ZOrder::Window),
        ];
        assert_eq!(look(&wall, &[], &[beam])?, look(&wall, &[], &[])?);
        png("depth", size, &lit)
    }
    /// How much of a pixel Steam Link takes for its key color: how far its
    /// green is above its red and blue, in linear light.
    fn keyed(rgb: [u8; 3]) -> f32 {
        let [r, g, b] = rgb.map(|v| {
            let v = v as f32 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        });
        (g - r.max(b)).max(0.)
    }
    /// Steam Link sees through the window into the real world, wherever
    /// nothing stands in front of it, and through nothing else.
    #[test]
    #[ignore = "requires Vulkan"]
    fn only_the_window_into_the_real_world_is_seen_through() -> Result<()> {
        use crate::vr::passthrough::THRESHOLD;
        let gpu = Gpu::new()?;
        let size = [200, 200];
        let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
        let film = solid(&gpu, FILM, [0; 4])?;
        let v = View {
            pose: eye([0., 1.5, 0.], 0., 0.),
            fov: [-1., 1., 1., -1.],
        };
        let quad = |image: &Arc<Image>, x: f32, z: f32, alpha| Quad {
            image: image.clone(),
            place: Placement::flat(Pose(v.pose).translate_local(x, 0., -z), [0.6, 0.6]),
            alpha,
            order: ZOrder::Shell,
        };
        // Behind it on the left, in front of it in the middle, and beside
        // it on the right, all as green as a picture gets.
        let green = solid(&gpu, [8, 8], [0, 255, 0, 255])?;
        let quads = vec![
            quad(&green, -1., 2., 1.),
            quad(&green, 0., 1., 1.),
            quad(&green, 1.6, 2., 1.),
        ];
        // Undertow is a dark sky, dimmed further.
        let mut dim = sky(Environment::Undertow);
        dim.shade = 0.1;
        let mut scene = world(dim, &film, quads);
        scene.porthole = Some(Porthole {
            place: Placement::flat(Pose(v.pose).translate_local(-0.3, 0., -1.5), [2., 1.]),
        });
        let px = |data: &[u8], x: usize, y: usize| -> [u8; 3] {
            data[(y * 200 + x) * 4..][..3].try_into().unwrap()
        };
        draw(&mut viewport, &v, &scene, 0., &[], &[])?;
        let seen = viewport.texture.pixels()?;
        png("porthole", size, &seen)?;
        assert_eq!(px(&seen, 50, 100), [0, 255, 0], "over the window behind");
        assert_eq!(px(&seen, 20, 72), [0, 255, 0], "up to its edges");
        for (x, what) in [(100, "the window in front"), (180, "the one beside")] {
            let rgb = px(&seen, x, 100);
            assert!(rgb[1] > 100 && keyed(rgb) < THRESHOLD, "{what}: {rgb:?}");
        }
        assert!(keyed(px(&seen, 100, 10)) < THRESHOLD, "the sky");
        // Glass in front of it lets no green through.
        let glass = solid(&gpu, [8, 8], [30, 30, 40, 244])?;
        scene.quads = vec![quad(&glass, 0., 1., 1.)];
        draw(&mut viewport, &v, &scene, 0., &[], &[])?;
        assert_eq!(px(&viewport.texture.pixels()?, 100, 100), [30, 30, 40]);
        // Yellow through cyan is greener than either.
        let yellow = solid(&gpu, [8, 8], [255, 255, 0, 255])?;
        let cyan = solid(&gpu, [8, 8], [0, 128, 128, 128])?;
        scene.quads = vec![quad(&yellow, 0., 1.2, 1.), quad(&cyan, 0., 1., 1.)];
        draw(&mut viewport, &v, &scene, 0., &[], &[])?;
        let blend = px(&viewport.texture.pixels()?, 100, 100);
        assert!(blend[1] > 100 && keyed(blend) < THRESHOLD, "{blend:?}");
        // A picture to keep is dark there, and keeps its greens.
        scene.quads = vec![quad(&green, 0., 1., 1.)];
        photograph(&mut viewport, &v, &scene, &[], &[])?;
        let kept = viewport.texture.pixels()?;
        assert!(px(&kept, 50, 100).iter().all(|c| *c < 32));
        assert_eq!(px(&kept, 100, 100), [0, 255, 0]);
        // With none, colors are what the apps drew.
        scene.porthole = None;
        draw(&mut viewport, &v, &scene, 0., &[], &[])?;
        assert_eq!(px(&viewport.texture.pixels()?, 100, 100), [0, 255, 0]);
        Ok(())
    }
    /// As an environment the real world opens from ahead until it is all
    /// around, and is never a half-faded green.
    #[test]
    #[ignore = "requires Vulkan"]
    fn the_real_world_is_an_environment() -> Result<()> {
        use crate::{
            environment::{Film, Hall, Room, World},
            vr::passthrough::THRESHOLD,
        };
        let gpu = Gpu::new()?;
        let size = [200, 200];
        let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
        let film = solid(&gpu, FILM, [0; 4])?;
        let ahead = eye([0., 1.5, 0.], 0., 0.);
        let window = Quad {
            image: solid(&gpu, [8, 8], [0, 255, 0, 255])?,
            place: Placement::flat(Pose(ahead).translate_local(0., 0., -1.), [0.4, 0.4]),
            alpha: 1.,
            order: ZOrder::Window,
        };
        let mut hall = Hall::new(&gpu, World::Cinema)?;
        // How much of the picture is the real world, and whether the rest is
        // clear of it.
        let mut seen = |sky: Sky, yaw: f32, name: &str| -> Result<f32> {
            let mut scene = world(sky, &film, vec![window.clone()]);
            if sky.room.is_some() {
                scene.room = Some(hall.whole(&sky, &Film::new(&gpu)?, None, false)?)
            }
            let v = View {
                pose: eye([0., 1.5, 0.], yaw, 0.),
                fov: [-1., 1., 1., -1.],
            };
            draw(&mut viewport, &v, &scene, 0., &[], &[])?;
            let rgba = viewport.texture.pixels()?;
            png(name, size, &rgba)?;
            let pixels = rgba.as_chunks::<4>().0;
            let real = pixels.iter().filter(|p| p[..3] == [0, 255, 0]).count();
            let half = |p: &&[u8; 4]| {
                let k = keyed([p[0], p[1], p[2]]);
                k > THRESHOLD && k < 0.95
            };
            // Only the pixels of its own edge are between the two.
            assert!(pixels.iter().filter(half).count() < 900, "{name}");
            Ok(real as f32 / pixels.len() as f32)
        };
        let whole = Sky {
            previous: Environment::Lanterns,
            ..sky(Environment::Passthrough)
        };
        // The window is as green, stands in front and is not seen through.
        let window = 0.4_f32.powi(2) / 4.;
        assert!((seen(whole, 0., "real-ahead")? - (1. - window)).abs() < 0.01);
        assert_eq!(seen(whole, std::f32::consts::PI, "real-behind")?, 1.);
        let opening = Sky { fade: 0.2, ..whole };
        let some = seen(opening, 0., "real-opening")?;
        assert!((0.1..0.6).contains(&some), "{some}");
        assert_eq!(seen(opening, std::f32::consts::PI, "real-to-come")?, 0.);
        let closing = Sky {
            previous: Environment::Passthrough,
            fade: 0.8,
            ..sky(Environment::Lanterns)
        };
        assert!((seen(closing, 0., "real-closing")? - some).abs() < 0.01);
        // Not on a headset without it, and not in a room.
        let missing = Sky {
            real: false,
            ..whole
        };
        assert!((seen(missing, 0., "real-missing")? - window).abs() < 0.01);
        let room = |amount| Sky {
            room: Some(Room {
                world: World::Cinema,
                part: 0,
                time: 0.,
                amount,
                frame: whole.frame,
                blink: 0.,
                drained: 0.,
                tide: 0.,
            }),
            ..whole
        };
        assert!(!room(1.).wants_real() && seen(room(1.), 0., "real-room")? < window + 0.01);
        assert!(seen(room(0.8), 0., "real-to-room")? < some + 0.05);
        Ok(())
    }
    /// The rooms have plants, and light from a green picture. The bare film
    /// must be too green, or this shows nothing.
    #[test]
    #[ignore = "requires Vulkan"]
    fn nothing_in_a_room_is_as_green_as_the_real_world_s_window() -> Result<()> {
        use crate::{
            environment::{Film, Hall, Room, World},
            ui::shell::theater::Glow,
            vr::passthrough::THRESHOLD,
        };
        let gpu = Gpu::new()?;
        let size = [320, 200];
        let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
        let film = solid(&gpu, FILM, [0, 255, 0, 255])?;
        let mut unlimited = 0;
        for room in World::ALL {
            let mut lit = sky(Environment::Black);
            lit.shade = 1.;
            lit.glow = Some(Glow {
                amount: 1.,
                ..Default::default()
            });
            lit.room = Some(Room {
                world: room,
                part: 0,
                time: 0.,
                amount: 1.,
                frame: lit.frame,
                blink: 0.,
                drained: 0.,
                tide: 0.,
            });
            let mut scene = world(lit, &film, vec![]);
            let mut film = Film::new(&gpu)?;
            film.texture.wait()?;
            (film.texture).upload(&[0, 255, 0, 255].repeat((FILM[0] * FILM[1]) as usize))?;
            let mut hall = Hall::new(&gpu, room)?;
            scene.room = Some(hall.whole(&lit, &film, Some(&film.texture), true)?);
            let mut greenest = [0; 2];
            for turn in 0..6 {
                let v = View {
                    pose: Pose(lit.frame).then(eye([0.; 3], turn as f32, 0.)),
                    fov: [-1.3, 1.3, 1., -1.],
                };
                // The window is open, behind the viewer.
                let hole = Porthole {
                    place: Placement::flat(Pose(v.pose).translate_local(0., 0., 1.), [0.5, 0.5]),
                };
                for (i, porthole) in [None, Some(hole)].into_iter().enumerate() {
                    scene.porthole = porthole;
                    draw(&mut viewport, &v, &scene, 0., &[], &[])?;
                    let seen = viewport.texture.pixels()?;
                    let most = (seen.as_chunks::<4>().0.iter()).map(|p| keyed([p[0], p[1], p[2]]));
                    greenest[i] = greenest[i].max((most.fold(0., f32::max) * 1000.) as i32)
                }
            }
            assert!(
                (greenest[1] as f32) < THRESHOLD * 1000.,
                "{room:?}: greenest {greenest:?} of 1000"
            );
            unlimited = unlimited.max(greenest[0])
        }
        assert!(unlimited as f32 > THRESHOLD * 1000., "{unlimited}");
        Ok(())
    }
    /// A sheet bent toward the viewer is hit where it is drawn.
    #[test]
    #[ignore = "requires Vulkan"]
    fn a_bent_sheet_is_drawn_where_it_is_hit() -> Result<()> {
        let gpu = Gpu::new()?;
        let size = [200, 200];
        let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
        let film = solid(&gpu, FILM, [0; 4])?;
        let v = View {
            pose: eye([0., 1.5, 0.], 0., 0.),
            fov: [-1., 1., 1., -1.],
        };
        // A quarter of a cylinder, 3 m ahead at its middle.
        let place = Placement {
            pose: Pose(v.pose).translate_local(0., 0., -3.),
            size: [4., 1.],
            curve: 0.25,
        };
        let quads = vec![Quad {
            image: solid(&gpu, [8, 8], [255; 4])?,
            place,
            alpha: 1.,
            order: ZOrder::Window,
        }];
        let scene = world(sky(Environment::Black), &film, quads);
        draw(&mut viewport, &v, &scene, 0., &[], &[])?;
        let seen = viewport.texture.pixels()?;
        for y in (5..200).step_by(10) {
            for x in (5..200).step_by(10) {
                // The ray through this pixel's middle.
                let t = [(x as f32 + 0.5) / 100. - 1., 1. - (y as f32 + 0.5) / 100.];
                let ray = Pose(v.pose).then(eye([0.; 3], t[0].atan(), 0.));
                let mut ray = Pose(ray).then(eye([0.; 3], 0., (t[1] * t[0].atan().cos()).atan()));
                for i in 0..3 {
                    ray[i][3] = v.pose[i][3]
                }
                let drawn = seen[(y * 200 + x) * 4] > 127;
                let Some((_, [mx, my])) = place.hit(ray) else {
                    assert!(!drawn, "drawn but not hit at {x},{y}");
                    continue;
                };
                // Away from the edges, where a pixel is all one or the other.
                if mx.abs() < 1.9 && my.abs() < 0.45 {
                    assert!(drawn, "hit but not drawn at {x},{y}")
                }
            }
        }
        png("bent", size, &seen)
    }
    fn hand_at(hand: &Prop) -> Prop {
        Prop {
            mesh: hand.mesh.clone(),
            pose: hand.pose,
        }
    }
}
