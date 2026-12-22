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
    });
    let frame = Pose(sky.frame);
    let picture = sky.room.unwrap().screen();
    let quad = Quad {
        image: screen.image().unwrap(),
        place: Placement::flat(frame.then(picture.pose()), picture.half.map(|v| 2. * v)),
        alpha: 1.,
        order: ZOrder::Room,
    };
    let mut scene = world(sky, &film.image(), vec![quad]);
    let plan = room.plan();
    let home = plan.seats[plan.home].eye;
    let start = std::time::Instant::now();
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
            ("bowl", [2.6, 0.48, -1.2], 0.5, -0.45, 0.6),
            ("rim", [-3.6, 0.48, -0.6], -0.6, -0.65, 0.8),
            ("steps", [5.1, 0.48, 0.2], 0.55 + PI, -0.6, 0.8),
            ("wall", [0.9, 1.1, 6.6], 2.4, -0.2, 0.9),
            ("lamp", [0.1, 1.05, 10.6], PI - 0.18, -0.1, 0.6),
            ("jetty", [0., 1.05, 8.6], PI, -0.12, 0.9),
        ] {
            if !export && name != "ahead" || !wanted.is_empty() && !wanted.contains(name) {
                continue;
            }
            let view = View {
                pose: frame.then(eye(at, yaw, pitch)),
                fov: [-wide, wide, wide * 0.625, -wide * 0.625],
            };
            draw(&mut viewport, &view, &scene, 40., &[], &[])?;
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
        if export && (wanted.is_empty() || wanted.contains("timing")) {
            let mut big = Viewport::new(&Raster::new(&gpu, [2900, 3104])?)?;
            for (name, yaw) in [("ahead", 0.), ("behind", PI)] {
                let view = crate::scene::tests::view(frame.then(eye(home, yaw, 0.)));
                let mut start = std::time::Instant::now();
                for i in 0..60 {
                    if i == 20 {
                        start = std::time::Instant::now()
                    }
                    draw(&mut big, &view, &scene, 40., &[], &[])?;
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
