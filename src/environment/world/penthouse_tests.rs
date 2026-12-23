use super::tests::frame;
use super::*;
use crate::{
    environment::{Clock, Film, Hall, Room},
    geom::{Placement, Pose, ZOrder},
    scene::{
        Quad, View, draw,
        tests::{eye, png, world},
    },
    ui::{Desktop, shell::theater::Glow},
    vulkan::{Raster, Texture, Viewport},
};
#[test]
fn every_seat_leaves_room_for_a_head_and_sees_the_whole_picture() {
    use crate::geom::{cross, dot};
    let sub = |a: Point, b: Point| -> Point { std::array::from_fn(|i| a[i] - b[i]) };
    for room in World::ALL {
        let meshes = room.meshes();
        for (i, seat) in room.plan().seats.iter().enumerate() {
            let screen = room.plan().parts[seat.part].screen;
            let [w, h] = screen.half;
            // The sofa hides the foot of the picture from the stools, and the
            // deck does from the cabin's porch.
            let foot = match (room, seat.row) {
                (World::Penthouse, 'D') | (World::Lake, 'C') => 0.,
                // The stove hides some of it from the cabin's.
                (World::Lake, 'F') => 0.,
                _ => -h,
            };
            let targets = [[0., 0.], [-w, foot], [-w, h], [w, foot], [w, h]];
            let rays = (targets.into_iter())
                .map(|[x, y]| sub(Pose(screen.pose()).apply([x, y, 0.]), seat.eye));
            // Behind the head there is more: it goes back as they lean.
            let behind = Pose(room.seat_frame(i)).axis(2);
            // In a bed it is on the pillows already.
            let slack = match room {
                World::Cinema => 0.16,
                _ if room.plan().parts[seat.part].bed() => 0.2,
                _ => 0.33,
            };
            let rays: Vec<_> = rays
                .chain([
                    behind.map(|v| v * slack),
                    [0., -0.16, 0.],
                    [0., 0.16, 0.],
                    [0.16, 0., 0.],
                    [-0.16, 0., 0.],
                    [0., 0., -0.16],
                    [0., 0., 0.16],
                ])
                .collect();
            let triangles = (meshes.iter()).flat_map(|m| {
                m.indices
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .enumerate()
                    .map(move |t| (m, t))
            });
            for (mesh, (k, triangle)) in triangles {
                // From the ends of a cinema's front rows its curtains cover
                // a corner. Chairs never do.
                let chair = |c: &std::ops::Range<u32>| c.contains(&(k as u32 * 3));
                let all = room != World::Cinema || mesh.chairs.iter().any(chair);
                let [a, b, c] = triangle.map(|k| {
                    let [x, y, z, ..] = mesh.vertices[k as usize];
                    sub([x, y, z], seat.eye)
                });
                // Intersect in eye space. The edges of a large cushion can
                // be clear of the viewer while its middle clips their head.
                let u = sub(b, a);
                let v = sub(c, a);
                let normal = cross(u, v);
                let plane = dot(normal, a);
                let clear = |ray: Point| {
                    let denom = dot(ray, normal);
                    let t = plane / denom;
                    if !(0.0..1.).contains(&t) {
                        return true;
                    }
                    let p = sub(ray.map(|d| t * d), a);
                    let x = dot(cross(p, v), normal);
                    let y = dot(cross(u, p), normal);
                    x < 0. || y < 0. || x + y > dot(normal, normal)
                };
                for &ray in &rays[if all { 0 } else { targets.len() }..] {
                    assert!(
                        clear(ray),
                        "{room:?} seat {i} blocked along {ray:?} by {a:?} {b:?} {c:?}"
                    );
                }
            }
        }
    }
}
#[test]
#[ignore = "requires Vulkan"]
fn penthouse_views() -> Result<()> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let gpu = Gpu::new()?;
    let size = [1600, 1000];
    let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
    let mut screen = Texture::new(&gpu, [1600, 900])?;
    screen.upload(&frame()?)?;
    let mut film = Film::new(&gpu)?;
    film.texture.wait()?;
    film.update(&screen)?;
    let export = std::env::var_os("VERON_SCENE_DIR").is_some();
    let plan = World::Penthouse.plan();
    let mut hall = Hall::new(&gpu, World::Penthouse)?;
    for (part, name) in ["Deck", "Living", "Bed"].into_iter().enumerate() {
        let picture = plan.parts[part].screen;
        let seats: Vec<_> = plan.seats.iter().filter(|s| s.part == part).collect();
        let mut sky = Clock::default().sky(&Desktop::default(), false);
        sky.shade = 0.36;
        sky.glow = Some(Glow {
            amount: 0.55,
            ..Default::default()
        });
        sky.room = Some(Room {
            world: World::Penthouse,
            part,
            time: 1.,
            amount: 1.,
            frame: sky.frame,
            blink: 0.,
            drained: 0.,
            tide: 0.,
        });
        let frame = Pose(sky.frame);
        let mut scene = world(
            sky,
            &film.image(),
            vec![Quad {
                image: screen.image().unwrap(),
                place: Placement::flat(frame.then(picture.pose()), picture.half.map(|v| 2. * v)),
                alpha: 1.,
                order: ZOrder::Room,
            }],
        );
        let [yaw, pitch, _] = picture.angles;
        for (time, phase) in [(1., "sunset"), (0., "day"), (2., "night")] {
            scene.sky.room.as_mut().unwrap().time = time;
            scene.room = Some(hall.whole(&scene.sky, &film, None, false)?);
            for (i, seat) in seats.iter().enumerate() {
                if !export && i != 1 {
                    continue;
                }
                let [x, y, z] = Pose(Pose(picture.pose()).inverse()).apply(seat.eye);
                let aim = eye([0.; 3], (-x).atan2(z), (-y).atan2(x.hypot(z)));
                let mut views = vec![
                    ("screen", seat.eye, yaw, pitch),
                    ("ahead", seat.eye, yaw, -0.06),
                    ("left", seat.eye, yaw - FRAC_PI_2, 0.),
                    ("right", seat.eye, yaw + FRAC_PI_2, 0.),
                    ("up", seat.eye, yaw, FRAC_PI_2),
                    ("back", seat.eye, yaw + PI, 0.),
                ];
                if i == 1 {
                    match name {
                        "Bed" => views.extend([
                            ("preview", [2.62, 0.04, 6.91], 2.58, 0.31),
                            ("living", [2.5, 0.6, 5.8], -FRAC_PI_2, -0.1),
                            ("deck", [4.6, 0.6, 7.2], -0.2, -0.05),
                        ]),
                        "Living" => views.extend([
                            ("preview", [-1.44, 0.82, 9.87], -1.01, -0.17),
                            ("deck", [-1.2, 0.6, 7.6], -0.2, -0.05),
                            ("bed", [-0.4, 0.6, 5.8], 1.7, -0.1),
                            ("door", [-2., 0.6, 4.], PI + 0.5, -0.1),
                        ]),
                        _ => views.extend([
                            ("inside", [-0.9, 0.6, 2.3], PI, -0.08),
                            ("glass", [2.8, 0.6, 1.6], PI - 0.35, -0.08),
                            ("outside", [-10.8, 6., -10.8], 2.45, -0.39),
                            ("city", [-4.6, 0.4, -5.2], -0.54, 0.04),
                        ]),
                    }
                }
                for (label, at, turn, rise) in views {
                    if !export && (label != "ahead" || time != 2.) {
                        continue;
                    }
                    if name == "Deck"
                        && !matches!(
                            label,
                            "outside" | "back" | "city" | "inside" | "glass" | "screen"
                        )
                    {
                        continue;
                    }
                    let wide = match label {
                        "city" | "outside" => 0.76,
                        "screen" => 1.04,
                        _ => 1.31,
                    };
                    let mut camera = eye(at, turn, rise);
                    if label == "screen" {
                        camera = Pose(camera).then(aim);
                    }
                    let view = View {
                        pose: frame.then(camera),
                        fov: [-wide, wide, wide * 0.625, -wide * 0.625],
                    };
                    draw(&mut viewport, &view, &scene, 0., &[], &[])?;
                    let pixels = viewport.texture.pixels()?;
                    png(&format!("{name}-{}-{phase}-{label}", i + 1), size, &pixels)?;

                    if label == "ahead" && time == 2. && std::env::var_os("VERON_FILM").is_none() {
                        // Below the screen: the duvet or the coffee tables,
                        // lit from overhead or from the media wall.
                        let reflected = |rgba: &[u8]| {
                            rgba[rgba.len() * 3 / 4..]
                                .as_chunks::<4>()
                                .0
                                .iter()
                                .map(|p| p[0] as u64 + p[1] as u64 + p[2] as u64)
                                .sum::<u64>()
                        };
                        scene.sky.glow = None;
                        draw(&mut viewport, &view, &scene, 0., &[], &[])?;
                        let dark = reflected(&viewport.texture.pixels()?);
                        assert!(reflected(&pixels) > dark + dark / 10, "{name} screen spill");
                        scene.sky.glow = sky.glow;
                    }
                }
            }
        }
    }
    Ok(())
}
