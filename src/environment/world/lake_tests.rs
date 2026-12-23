use super::tests::frame;
use super::*;
use crate::{
    environment::{Clock, Film, Hall, Room},
    geom::{Placement, Pose, ZOrder},
    scene::{
        Person, Quad, View, draw,
        tests::{eye, png, world},
    },
    ui::{Desktop, shell::theater::Glow},
    vulkan::{Raster, Texture, Viewport},
};
/// Someone runs off the deck: what they see, and what a friend sees of it. Each
/// is a row of pictures, 15 a second.
#[test]
#[ignore = "requires Vulkan"]
fn a_fall_into_the_lake() -> Result<()> {
    use crate::{
        avatar::{Avatar, dressed::Dressed, figure::Now},
        input::Sample,
        registry::{Action, Registry},
        ui::shell::{lobby, theater, theater::Scene as To, *},
    };
    if std::env::var_os("VERON_SCENE_DIR").is_none() {
        return Ok(());
    }
    let gpu = Gpu::new()?;
    let avatar = Avatar::tworpian();
    let worn = avatar.folder.outfit();
    let mut dressed = Dressed::new(&gpu, &avatar, &worn, 7, &Default::default())?;
    let size = [960, 600];
    let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
    let mut screen = Texture::new(&gpu, [1600, 900])?;
    screen.upload(&frame()?)?;
    let mut film = Film::new(&gpu)?;
    film.texture.wait()?;
    film.update(&screen)?;
    film.texture.wait()?;
    let mut hall = Hall::new(&gpu, World::Lake)?;
    let mut r = Registry::default();
    // They look down a little, and toward the bowl of fire.
    let head = Pose::aimed([0., 1.2, 0.], 0.75, -0.16);
    r.desktop.shell.head = Some(head);
    let to = Btn::Scene(To::Room(World::Lake));
    r.desktop.shell.theater.begin(0., 1);
    r.desktop.shell.theater.click(0., to, [0.; 3]);
    r.desktop.shell.theater.menu = false;
    r.desktop.shell.theater.grow(dressed.figure.build());
    let mut sample = Sample::default();
    let mut shown = 0;
    let mut out = 0;
    for i in 0..1200 {
        r.desktop.now = i as f32 / 90.;
        if i == 360 {
            sample.sticks[0] = [0., -1.];
            sample.buttons[Action::Run as usize] = true
        }
        theater::stride(&mut r, sample, None);
        // Off the rim with a leap.
        let stands = r.desktop.layout.stands();
        let t = &mut r.desktop.shell.theater;
        if let Some(room) = t.world(r.desktop.now, stands) {
            let [x, _, z] = Pose(Pose(head).within(room.frame)).origin();
            if t.stood() && !t.jumps() && x.hypot(z - 3.9) > 5.75 {
                t.jump(r.desktop.now, Some(head), stands)
            }
        }
        theater::update(&mut r, 1. / 90.);
        let d = &r.desktop;
        let t = &d.shell.theater;
        let body = lobby::body(d);
        let stance = t.stance(t.seat(), &body).unwrap();
        dressed.figure.step(
            &Now {
                head: body.head.unwrap(),
                hands: [None; 2],
                curls: body.curls,
                holds: false,
                stance,
                ring: false,
                mouth: [0.; 3],
                expression: None,
            },
            1. / 90.,
        );
        if i < 340 || i % 6 != 0 {
            continue;
        }
        // For a while after they are back.
        out += (shown > 30 && !t.stood()) as u32;
        if out > 15 {
            break;
        }
        let mut sky = Clock::default().sky(d, false);
        (sky.shade, sky.seconds) = (0.36, 40. + d.now);
        sky.glow = Some(Glow {
            amount: 0.55,
            ..Default::default()
        });
        sky.room = t.world(d.now, d.layout.stands());
        let room = sky.room.as_mut().unwrap();
        room.time = 1.;
        let (frame, eyes) = (Pose(room.frame), room.screen());
        let quad = |image, pose, size, alpha, order| Quad {
            image,
            place: Placement::flat(pose, size),
            alpha,
            order,
        };
        let film_at = Pose(frame.then(eyes.pose())).squared();
        let wide = eyes.half.map(|v| 2. * v * frame.scale());
        let film_quad = |a| quad(screen.image().unwrap(), film_at, wide, a, ZOrder::Room);
        let word = theater::word(t, d.now);
        let mut quads = vec![film_quad(1. - room.blink)];
        if let Some(word) = &word {
            let mut picture = Texture::new(&gpu, [2600, 330])?;
            (word.draw)(&mut picture, &screen)?;
            let size = word.place().size;
            let image = picture.image().unwrap();
            quads.push(quad(image, word.pose, size, word.alpha, word.order))
        }
        let own = lobby::own(d);
        let mut scene = world(sky, &film.image(), quads);
        scene.room = Some(hall.whole(&scene.sky, &film, Some(&screen), false)?);
        let view = View {
            pose: head,
            fov: [-1.1, 1.1, 0.69, -0.69],
        };
        draw(&mut viewport, &view, &scene, sky.seconds, &[], &[])?;
        png(
            &format!("fall-eyes-{shown:03}"),
            size,
            &viewport.texture.pixels()?,
        )?;
        // A friend's color stays.
        let room = scene.sky.room.as_mut().unwrap();
        (room.drained, room.blink) = (0., 0.);
        scene.quads = vec![film_quad(1.)];
        scene.people = vec![Person {
            worn: dressed.frame()?,
            pose: own,
        }];
        scene.room = Some(hall.whole(&scene.sky, &film, Some(&screen), false)?);
        let view = View {
            pose: frame.then(eye([-1.6, 1.1, 1.4], 1.1, -0.3)),
            fov: [-0.8, 0.8, 0.5, -0.5],
        };
        draw(&mut viewport, &view, &scene, sky.seconds, &[], &[])?;
        png(
            &format!("fall-friend-{shown:03}"),
            size,
            &viewport.texture.pixels()?,
        )?;
        shown += 1
    }
    Ok(())
}
/// The flames would hide a corner of it from some chairs.
#[test]
fn no_fire_is_before_the_screen() {
    let plan = World::Lake.plan();
    let screen = lake::SCREEN;
    let [x, _, z] = lake::FIRE;
    let stood = (-60..=60).flat_map(|i| (0..=100).map(move |j| [i as f32 * 0.1, j as f32 * 0.1]));
    let stood = stood.filter(|[x, z]| x.hypot(z - 3.9) < 6.);
    let seated = plan.seats.iter().filter(|s| s.row < 'C');
    for [a, b] in stood.chain(seated.map(|s| [s.eye[0], s.eye[2]])) {
        let far = (screen.center[2] - b) / (z - b);
        // With the air they sway in, on the side that is nearest to the middle.
        let past = a.abs() + (x - 0.41 - a.abs()) * far;
        assert!(z > b || past > screen.half[0], "from {a:.1} {b:.1}: {past}");
    }
}
/// Pictures from the deck, for looking at. `VERON_LAKE_VIEWS` picks some by
/// their names, `VERON_LAKE_TIMES` the times of day. Without names, or with
/// `timing`, it is timed too.
#[test]
#[ignore = "requires Vulkan"]
fn lake_views() -> Result<()> {
    use std::f32::consts::{FRAC_PI_2, PI};
    let gpu = Gpu::new()?;
    let export = std::env::var_os("VERON_SCENE_DIR").is_some();
    let wanted = std::env::var("VERON_LAKE_VIEWS").unwrap_or_default();
    let times = std::env::var("VERON_LAKE_TIMES").unwrap_or_default();
    let room = World::Lake;
    let size = [1920, 1200];
    let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
    let mut screen = Texture::new(&gpu, [1600, 900])?;
    screen.upload(&frame()?)?;
    let mut film = Film::new(&gpu)?;
    film.texture.wait()?;
    film.update(&screen)?;
    film.texture.wait()?;
    let start = std::time::Instant::now();
    let mesh = room.mesh();
    eprintln!(
        "{} vertices, {} triangles in {:.1} ms",
        mesh.vertices.len(),
        mesh.indices.len() / 3,
        start.elapsed().as_secs_f64() * 1000.
    );
    let mut sky = Clock::default().sky(&Desktop::default(), false);
    sky.shade = 0.36;
    sky.seconds = 40.;
    sky.glow = Some(Glow {
        amount: 0.55,
        ..Default::default()
    });
    sky.room = Some(Room {
        world: room,
        part: 0,
        time: 2.,
        amount: 1.,
        frame: sky.frame,
        blink: 0.,
        drained: 0.,
        tide: 0.,
    });
    let frame = Pose(sky.frame);
    let quad = |room: &Room| {
        let picture = room.screen();
        Quad {
            image: screen.image().unwrap(),
            place: Placement::flat(frame.then(picture.pose()), picture.half.map(|v| 2. * v)),
            alpha: 1.,
            order: ZOrder::Room,
        }
    };
    let mut scene = world(sky, &film.image(), vec![quad(&sky.room.unwrap())]);
    let plan = room.plan();
    let home = plan.seats[plan.home].eye;
    let start = std::time::Instant::now();
    // As large as a headset's eye, and there before the room is, as that is.
    let timing = export && (wanted.is_empty() || wanted.contains("timing"));
    let mut big = match timing {
        true => Some(Viewport::new(&Raster::new(&gpu, [2900, 3104])?)?),
        false => None,
    };
    let mut hall = Hall::new(&gpu, room)?;
    // Shaders are compiled now, on the compositor's thread.
    eprintln!("Made in {:.1} ms", start.elapsed().as_secs_f64() * 1000.);
    hall.update(&sky, &film, Some(&screen))?;
    eprintln!(
        "First frame by {:.1} ms",
        start.elapsed().as_secs_f64() * 1000.
    );
    for (phase, time) in [("night", 2.), ("sunset", 1.), ("day", 0.), ("idle", 2.)] {
        if !export && matches!(phase, "sunset" | "idle")
            || !times.is_empty() && !times.contains(phase)
        {
            continue;
        }
        let mut sky = sky;
        if phase == "idle" {
            sky.glow = None;
            sky.shade = 0.78
        }
        sky.room.as_mut().unwrap().time = time;
        scene.room = Some(hall.whole(&sky, &film, Some(&screen), true)?);
        scene.sky = sky;
        for (name, at, yaw, pitch, wide) in [
            ("ahead", home, 0., 0.10, 1.25),
            ("screen", home, 0., 0.17, 0.72),
            ("water", home, 0.05, -0.22, 0.62),
            ("left", home, -FRAC_PI_2 * 0.8, 0.12, 1.15),
            ("right", home, FRAC_PI_2 * 0.8, 0.12, 1.15),
            ("up", home, 0., 1.1, 1.25),
            ("back", home, PI, 0.05, 1.15),
            ("peaks", home, -0.95, 0.17, 0.40),
            ("row-b", plan.seats[3].eye, 0.2, 0., 1.25),
            ("deck", [3.4, 1.15, 5.2], -0.35, -0.13, 0.95),
            ("over", [-10., 4.2, 13.], 0.62, -0.22, 0.9),
            ("seats", [-3.6, 0.48, -0.9], 0.95, -0.38, 0.9),
            ("chaise", [-1., 0.48, 1.6], 0.75, -0.75, 0.75),
            ("table", [1.75, -0.1, -0.55], -2.54, -0.57, 0.42),
            ("front", [-0.7, 0.35, -2.], 2.8, -0.42, 0.75),
            ("bowl", [5.75, 0.48, 1.9], 0.5, -0.45, 0.6),
            // One fire after another moment, from near.
            ("flames-0", [-6.45, 0.3, 1.1], -0.49, -0.52, 0.42),
            ("flames-1", [-6.45, 0.3, 1.1], -0.49, -0.52, 0.42),
            ("flames-2", [-6.45, 0.3, 1.1], -0.49, -0.52, 0.42),
            ("hearth-0", [1.4, 0.7, 39.42], FRAC_PI_2, -0.5, 0.4),
            ("hearth-1", [1.4, 0.7, 39.42], FRAC_PI_2, -0.5, 0.4),
            ("rim", [-6.75, 0.48, 2.5], -0.2, -0.65, 0.8),
            ("steps", [5.1, 0.48, 0.2], 0.55 + PI, -0.6, 0.8),
            ("wall", [0.9, 1.1, 6.6], 2.4, -0.2, 0.9),
            ("lamp", [0.1, 1.05, 10.6], PI - 0.18, -0.1, 0.6),
            ("jetty", [0., 1.05, 8.6], PI, -0.12, 0.9),
            ("cabin", [0.3, 1.05, 25.], PI, 0.06, 0.75),
            ("beside", [-8., 1.6, 30.], PI - 0.75, -0.02, 0.8),
            ("porch", [-2.9, 1.05, 34.9], 2.1, -0.18, 1.1),
            ("room", [0.1, 1.1, 37.1], PI, -0.1, 1.25),
            ("bed", [1.3, 1.1, 40.7], PI + 0.95, -0.25, 1.),
            ("kitchen", [-0.7, 1.1, 40.2], PI - 1.05, -0.2, 1.05),
            ("stove", [-1.4, 1.1, 39.9], 1.35, -0.2, 0.95),
            ("sofa", [1.5, 1.1, 40.], -1.2, -0.25, 1.),
            ("out", [0.2, 1.1, 42.2], 0., -0.02, 1.25),
            ("roof", [0.4, 1.1, 41.4], 0., 0.75, 1.2),
            // With the film on the television.
            ("tv", plan.seats[10].eye, FRAC_PI_2, -0.05, 0.9),
            (
                "tv-stool",
                plan.seats[13].eye,
                plan.seats[13].yaw,
                -0.1,
                0.9,
            ),
            ("tv-chair", [1.9, 1.1, 41.1], -0.95, -0.25, 0.95),
            ("tv-room", [0.1, 1.1, 37.1], PI, -0.1, 1.25),
            ("tv-out", home, PI, 0.05, 1.15),
            ("tv-lake", home, 0., 0.1, 1.25),
        ] {
            if !export && name != "ahead" || !wanted.is_empty() && !wanted.contains(name) {
                continue;
            }
            let part = usize::from(name.starts_with("tv"));
            let now = scene.sky.room.as_mut().unwrap();
            if now.part != part {
                now.part = part;
                scene.quads = vec![quad(now)];
                scene.room = Some(hall.whole(&scene.sky, &film, Some(&screen), true)?)
            }
            let view = View {
                pose: frame.then(eye(at, yaw, pitch)),
                fov: [-wide, wide, wide * 0.625, -wide * 0.625],
            };
            let later = name.rsplit_once('-').and_then(|v| v.1.parse().ok());
            let seconds = 40. + 0.43 * later.unwrap_or(0.);
            draw(&mut viewport, &view, &scene, seconds, &[], &[])?;
            let pixels = viewport.texture.pixels()?;
            png(&format!("lake-{phase}-{name}"), size, &pixels)?;
            if name == "ahead" && phase == "night" {
                // The lake below the screen, with the film and without.
                let below = |rgba: &[u8]| {
                    (rgba[rgba.len() * 3 / 5..].as_chunks::<4>().0.iter())
                        .map(|p| p[0] as u64 + p[1] as u64 + p[2] as u64)
                        .sum::<u64>()
                };
                scene.sky.glow = None;
                let with = scene.room.take();
                let mut none = Hall::new(&gpu, room)?;
                scene.room = Some(none.whole(&scene.sky, &film, None, true)?);
                draw(&mut viewport, &view, &scene, 40., &[], &[])?;
                let dark = below(&viewport.texture.pixels()?);
                let lit = below(&pixels);
                assert!(
                    lit > dark + dark / 5,
                    "the lake shows the film: {lit} {dark}"
                );
                scene.sky.glow = sky.glow;
                scene.room = with
            }
        }
        if let Some(big) = &mut big {
            for (name, at, yaw) in [
                ("ahead", home, 0.),
                ("behind", home, PI),
                ("jetty", [0.3, 1.05, 25.], PI),
                ("room", [0.1, 1.1, 37.1], PI),
                ("out", [0.2, 1.1, 42.2], 0.),
            ] {
                let view = crate::scene::tests::view(frame.then(eye(at, yaw, 0.)));
                let mut start = std::time::Instant::now();
                for i in 0..60 {
                    if i == 20 {
                        start = std::time::Instant::now()
                    }
                    draw(big, &view, &scene, 40., &[], &[])?;
                    big.texture.wait()?;
                }
                eprintln!(
                    "{phase} {name} 2900x3104 eye: {:.3} ms",
                    start.elapsed().as_secs_f64() * 25.
                );
            }
        }
    }
    Ok(())
}
