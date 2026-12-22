//! The pictures of the shell on the website: its panels alone, each with
//! Sclimmer behind its glass, and nobody's own things on them.
use super::*;
use crate::{
    dictation::Phase,
    lobby,
    vulkan::{Gpu, Texture},
};
use services::{Access, App, Call, Person, Player, Status, Thread, Threads};

const COVER: &str = "thumbnails/Orrery.png";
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
/// What they have on in the lobby.
const DRESSED: [[&str; 2]; 5] = [
    ["mint", "flower"],
    ["periwinkle", "headphones"],
    ["coral", "bow"],
    ["cocoa", "beanie"],
    ["yellow", "glasses"],
];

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
        app: "Music".into(),
        title: "Orbit Lullaby".into(),
        artist: "The Paper Moons".into(),
        art: COVER.into(),
        position: 82,
        length: 214,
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
fn apps() -> Vec<App> {
    [
        ("Helium", "helium-browser"),
        ("T3 Code", "t3code-nightly"),
        ("Discord", "discord"),
    ]
    .map(|(name, icon)| App {
        id: format!("{icon}.desktop"),
        name: name.into(),
        icon: icon.into(),
        ..Default::default()
    })
    .into()
}
/// Set `VERON_ART_DIR` to keep them, as raw pixels for site/panels.py, and
/// `VERON_GAMES` as `games::sample` has it for games with pictures.
#[test]
#[ignore = "Vulkan"]
fn website_art() -> Result<()> {
    crate::icons::register_font();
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
    let mut time = 0;
    update(&mut r, time);
    let mut shoot = |r: &mut Registry, panel, shots: &[(&str, &str)]| -> Result<()> {
        r.desktop.shell.show(r.desktop.now, panel);
        // Until everything that moves has come to rest.
        for _ in 0..60 {
            time += 32;
            update(r, time)
        }
        prepare(r);
        renderer.render(r, &gpu, &bg)?;
        for (key, name) in shots {
            let surface = renderer.0.get_mut(*key).unwrap();
            assert!(surface.seen, "{key}");
            let pixels = surface.texture.pixels()?;
            if let Some(dir) = std::env::var_os("VERON_ART_DIR") {
                let [w, h] = surface.texture.size;
                let file = std::path::Path::new(&dir).join(format!("{name}-{w}x{h}.rgba"));
                std::fs::write(file, pixels)?
            }
        }
        Ok(())
    };
    let now = &mut r.desktop.shell.now;
    (now.call, now.players, now.threads) = (call(), vec![player()], threads());
    shoot(
        &mut r,
        None,
        &[
            ("now.call", "call-pill"),
            ("now.player.1", "music-pill"),
            ("now.threads", "threads-pill"),
        ],
    )?;
    r.desktop.shell.now = Default::default();

    let (items, categories) = games::sample();
    r.desktop.shell.launcher.games.list(items, categories);
    click(&mut r, Btn::Launcher(launcher::Tab::Games));
    shoot(&mut r, Some(Panel::Launcher), &[("launcher", "games")])?;
    let session = &mut r.desktop.shell.dictation.session;
    session.phase = Phase::Listening;
    session.level = 0.7;
    session.heard = "Lorem ipsum dolor sit amet".into();
    // The bars in the taskbar go with the voice.
    let s = &mut r.desktop.shell;
    s.launcher.apps = apps();
    for (i, app) in apps().iter().enumerate() {
        s.pins.place(&app.id, i)
    }
    let shots = [("caption", "dictation"), ("taskbar", "taskbar")];
    shoot(&mut r, None, &shots)?;
    r.desktop.shell.dictation.session.phase = Default::default();

    let at = r.desktop.now;
    r.desktop.shell.theater.begin(at, 0);
    r.desktop.shell.theater.menu = true;
    shoot(&mut r, Some(Panel::Theater), &[("theater", "rooms")])?;
    click(&mut r, Btn::Side(theater::Side::Seats));
    shoot(&mut r, Some(Panel::Theater), &[("theater", "seats")])?;
    let link = &mut r.desktop.shell.lobby.link;
    link.status = lobby::Status::Hosting("paper-moon-quiet-harbor".into());
    link.members = (PEOPLE.iter().zip(0..))
        .map(|((name, _), id)| lobby::wire::Member {
            id,
            name: (*name).into(),
            seat: id as usize,
            muted: id == 2,
            look: crate::avatar::Look {
                worn: DRESSED[id as usize].map(String::from).into(),
                ..Default::default()
            },
        })
        .collect();
    let heads: Vec<_> = (1..PEOPLE.len() as u16)
        .map(|id| (id, Pose::aimed([0.; 3], 0., 0.)))
        .collect();
    link.pretend(&heads, &[]);
    let closet = &mut r.desktop.shell.dressing.closet;
    for id in DRESSED[0] {
        let items = &closet.avatar().folder.wardrobe;
        let item = items.iter().position(|i| i.id == id).unwrap();
        closet.toggle(item)
    }
    // Their pictures are taken one after the other.
    let album = std::env::temp_dir().join(format!("veron-art-{}", std::process::id()));
    r.desktop.shell.dressing.album.dir = Some(album.clone());
    r.desktop.shell.gpu = Some(gpu.clone());
    let start = std::time::Instant::now();
    while r.desktop.shell.lobby.portraits.len() < PEOPLE.len() {
        anyhow::ensure!(start.elapsed().as_secs() < 20, "no portraits");
        std::thread::sleep(std::time::Duration::from_millis(5));
        update(&mut r, (at * 1000.) as u32)
    }
    for picture in r.desktop.shell.lobby.portraits.values() {
        for size in SIZES {
            crate::icons::wait(picture, canvas::art_size([size; 2]))
        }
    }
    let shot = shoot(&mut r, Some(Panel::Theater), &[("theater", "lobby")]);
    std::fs::remove_dir_all(album)?;
    shot
}
