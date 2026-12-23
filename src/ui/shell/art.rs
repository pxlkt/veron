//! The pictures of the shell on the website: the now bar's pills, each with
//! Sclimmer behind its glass, and nobody's own things on them.
use super::*;
use crate::vulkan::{Gpu, Texture};
use services::{Access, Call, Person, Player, Status, Thread, Threads};

/// A frame of the film that plays, which is Spring by Blender Studio, CC BY 4.0.
const COVER: &str = "site/film/spring.jpg";
/// Who is in the call, with a face that is nobody's.
const PEOPLE: [(&str, &str); 5] = [
    ("Juniper", "thumbnails/Sclimmer.png"),
    ("Milo", "thumbnails/Penthouse.png"),
    ("Wren", "thumbnails/Stillwater.png"),
    ("Otis", "thumbnails/Lanterns.png"),
    ("Pip", "thumbnails/Marquee.png"),
];
/// How large pictures are drawn on the panels.
const SIZES: [f32; 7] = [25., 28., 30., 32., 38., 40., 84.];
fn call() -> Call {
    Call {
        state: Access::Live,
        name: "Movie night".into(),
        people: (PEOPLE.iter().enumerate())
            .map(|(i, (name, picture))| Person {
                name: (*name).into(),
                picture: (*picture).into(),
                speaking: i == 1,
                muted: i == 2,
            })
            .collect(),
        ..Default::default()
    }
}
fn player() -> Player {
    Player {
        id: 1,
        playing: true,
        app: "Helium".into(),
        title: "Spring".into(),
        artist: "Blender Studio".into(),
        art: COVER.into(),
        position: 394,
        length: 464,
        skips: true,
        seeks: true,
        ..Default::default()
    }
}
fn threads() -> Threads {
    let thread = |title: &str, status| Thread {
        id: title.into(),
        title: title.into(),
        status,
    };
    Threads {
        state: Access::Live,
        items: vec![
            thread("Fix the login page", Status::Working),
            thread("Dark mode for the docs", Status::Input),
            thread("Faster image uploads", Status::Done),
        ],
    }
}
/// Set `VERON_ART_DIR` to keep them, as raw pixels for site/panels.py.
#[test]
#[ignore = "Vulkan"]
fn website_art() -> Result<()> {
    crate::icons::register_font();
    crate::geom::FINER.set(2.4);
    for size in SIZES {
        for picture in PEOPLE.map(|(_, picture)| picture).iter().chain([&COVER]) {
            crate::icons::wait(picture, canvas::art_size([size; 2]))
        }
    }
    let gpu = Gpu::new()?;
    let mut sky = Texture::new(&gpu, [1024, 512])?;
    sky.environment(Environment::Sclimmer, 0., false)?;
    let bg = Backdrop {
        sky: &sky,
        windows: Default::default(),
        generation: 1,
    };
    let mut r = Registry::default();
    let mut renderer = Renderer::default();
    let now = &mut r.desktop.shell.now;
    (now.call, now.players, now.threads) = (call(), vec![player()], threads());
    r.desktop.shell.show(r.desktop.now, None);
    // Until everything that moves has come to rest.
    for time in 0..60 {
        update(&mut r, time * 32)
    }
    prepare(&mut r);
    renderer.render(&r, &gpu, &bg)?;
    for (key, name) in [
        ("now.call", "call-pill"),
        ("now.player.1", "music-pill"),
        ("now.threads", "threads-pill"),
    ] {
        let surface = renderer.0.get_mut(key).unwrap();
        assert!(surface.seen, "{key}");
        let pixels = surface.texture.pixels()?;
        if let Some(dir) = std::env::var_os("VERON_ART_DIR") {
            let [w, h] = surface.texture.size;
            let file = std::path::Path::new(&dir).join(format!("{name}-{w}x{h}.rgba"));
            std::fs::write(file, pixels)?
        }
    }
    Ok(())
}
