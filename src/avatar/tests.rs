use super::{dressed::Dressed, figure::*, turn::Point, *};
use crate::{
    geom::Pose,
    scene::{Person, View, portrait},
    vulkan::{Gpu, Raster, Viewport},
};

const CINEMA: Rest = Rest {
    cushion: 0.86,
    back: 0.13,
    lean: 0.09,
    front: 0.22,
    feet: 1.5,
    lying: false,
    arms: Some(Arms {
        apart: 0.27,
        wide: 0.12,
        top: 0.735,
        front: 0.22,
    }),
};
const LOUNGER: Rest = Rest {
    cushion: 0.48,
    back: 0.1,
    lean: 0.54,
    front: 1.3,
    feet: 0.48,
    lying: true,
    arms: None,
};
/// The Tworpian as an avatar of somebody's own.
pub fn fox() -> Avatar {
    let one = Avatar::tworpian();
    let mut folder = one.folder.clone();
    folder.name = "Fox".into();
    folder.wardrobe.clear();
    let json = Bytes::from(serde_json::to_vec(&folder).unwrap());
    let body = one.get(&folder.model).unwrap();
    let got = HashMap::from([(FILE.to_string(), json), (folder.model.clone(), body)]);
    let parts = got.iter().map(|(name, v)| (name.clone(), sum(v))).collect();
    Avatar::new("fox", folder, Arc::new(parts), got)
}
fn now(stance: Stance) -> Now<'static> {
    Now {
        head: Pose::aimed([0.; 3], 0., 0.),
        hands: [None; 2],
        curls: [RELAXED; 2],
        holds: false,
        stance,
        ring: false,
        mouth: [0.; 3],
        expression: None,
    }
}
/// Bones of someone with legs, and nothing round them, who is so many times as
/// large as people are.
pub fn sized_walker(k: f32) -> Figure {
    let mut rig = walker().rig;
    let larger = |at: &mut Point| *at = at.map(|v| v * k);
    rig.bones.iter_mut().for_each(|b| larger(&mut b.at));
    larger(&mut rig.eyes);
    for v in [&mut rig.seat, &mut rig.back, &mut rig.thigh] {
        *v *= k
    }
    Figure::new(rig, 1)
}
/// Bones of someone with legs, and nothing round them.
fn walker() -> Figure {
    let mut bones: Vec<model::Bone> = vec![];
    let mut bone = |above: Option<usize>, at: Point| {
        bones.push(model::Bone {
            name: String::new(),
            above,
            at,
        });
        bones.len() - 1
    };
    let hips = bone(None, [0., 0.9, 0.]);
    let chest = bone(Some(hips), [0., 1.2, 0.]);
    let head = bone(Some(chest), [0., 1.42, 0.]);
    let legs = [1., -1.].map(|side| {
        let upper = bone(Some(hips), [side * 0.09, 0.86, 0.]);
        let lower = bone(Some(upper), [side * 0.09, 0.47, 0.01]);
        let foot = bone(Some(lower), [side * 0.09, 0.08, -0.01]);
        Some(rig::Leg { upper, lower, foot })
    });
    let arms = [1., -1.].map(|side| {
        let upper = bone(Some(chest), [side * 0.17, 1.35, 0.]);
        let lower = bone(Some(upper), [side * 0.42, 1.35, 0.]);
        let hand = bone(Some(lower), [side * 0.67, 1.35, 0.]);
        Some(rig::Arm {
            shoulder: None,
            upper,
            lower,
            hand,
            fingers: Default::default(),
            palm: turn::NONE,
            reach: [0.; 2],
            closed: super::hold::SHUT,
        })
    });
    let rig = rig::Rig {
        crown: vec![],
        near: vec![],
        bones,
        models: vec![],
        eyes: [0., 1.5, 0.08],
        top: 0.12,
        head,
        trunk: vec![hips, chest],
        hips: Some(hips),
        chest,
        sight: vec![],
        arms,
        legs,
        tail: vec![],
        chains: vec![],
        capsules: vec![],
        face: Default::default(),
        seat: 0.09,
        back: 0.09,
        thigh: 0.1,
        grips: [None; 2],
    };
    Figure::new(rig, 1)
}
const FLOOR: f32 = 1.5;
/// Where the feet are after each frame of a walk this way, with the head's
/// place, both as the model has its axes.
fn walk(
    f: &mut Figure,
    from: Point,
    speed: Point,
    rate: f32,
    long: f32,
) -> Vec<([Point; 2], Point)> {
    let feet = [0, 1].map(|i| f.rig.legs[i].as_ref().unwrap().foot);
    (1..=(long * rate) as usize)
        .map(|n| {
            let [x, y, z] = turn::add(from, speed, n as f32 / rate);
            let now = Now {
                // The desktop has x and z the other way.
                head: Pose::aimed([-x, y, -z], 0., 0.),
                ..now(Stance::on(FLOOR))
            };
            f.step(&now, 1. / rate);
            (feet.map(|b| f.posed.at[b]), [x, y, z])
        })
        .collect()
}
/// A foot on the floor stays where it is, and they take turns.
#[test]
fn feet_do_not_slide() {
    for rate in [30., 72., 144.] {
        for speed in [
            [0., 0., 0.8],
            [0., 0., 1.7],
            [0., 0., -1.2],
            [1.4, 0., 0.],
            [-1., 0., 1.],
        ] {
            let mut f = walker();
            walk(&mut f, [0.; 3], [0.; 3], rate, 0.5);
            let fast = turn::length(speed);
            let went = walk(&mut f, [0.; 3], speed, rate, 5.);
            let went = &went[rate as usize..];
            let (mut steps, mut last, mut slid) = (0, 2, 0f32);
            for pair in went.windows(2) {
                let (was, (feet, head)) = (pair[0].0, &pair[1]);
                let moved = [0, 1].map(|i| {
                    let d = turn::sub(feet[i], was[i]);
                    d[0].hypot(d[2]) * rate
                });
                let on = (moved[1] < moved[0]) as usize;
                slid = slid.max(moved[on]);
                if on != last && moved[1 - on] > fast {
                    (steps, last) = (steps + 1, on)
                }
                for foot in feet {
                    let far = turn::sub(*foot, *head);
                    assert!(far[0].hypot(far[2]) < 0.75, "{speed:?} at {rate}: {far:?}");
                    assert!((-FLOOR + 0.05..-FLOOR + 0.42).contains(&foot[1]))
                }
            }
            println!("{speed:?} at {rate}: {steps} steps, slid {slid} m/s");
            assert!(
                slid < 0.3 * fast,
                "{speed:?} at {rate}: a foot slid at {slid} m/s"
            );
            let quick = steps as f32 / 4.;
            assert!(
                (1.2..4.).contains(&quick),
                "{speed:?} at {rate}: {quick} steps a second"
            )
        }
    }
}
/// Once they stop, both feet are under them again.
#[test]
fn who_stops_stands() {
    let mut f = walker();
    walk(&mut f, [0.; 3], [0., 0., 1.7], 90., 2.2);
    let went = walk(&mut f, [0., 0., 3.74], [0.; 3], 90., 1.5);
    let (feet, head) = went.last().unwrap();
    for (foot, side) in feet.iter().zip([1., -1.]) {
        assert!((foot[0] - side * 0.09).abs() < 0.17, "{foot:?}");
        assert!((foot[2] - head[2]).abs() < 0.25, "{foot:?} {head:?}");
        assert!((foot[1] + FLOOR - 0.08).abs() < 0.01, "{foot:?}")
    }
    // And nothing goes on by itself.
    let again = walk(&mut f, *head, [0.; 3], 90., 0.2);
    for (a, b) in again.last().unwrap().0.iter().zip(feet) {
        assert!(turn::length(turn::sub(*a, *b)) < 1e-3, "{a:?} {b:?}")
    }
}
/// Nobody who sits down is on the seat within a frame.
#[test]
fn sitting_down_takes_a_moment() {
    let mut f = walker();
    walk(&mut f, [0.; 3], [0.; 3], 90., 1.);
    let knee = f.rig.legs[0].as_ref().unwrap().lower;
    let mut was = f.posed.at[knee];
    let first = was;
    for _ in 0..90 {
        f.step(&now(Stance::Seated(CINEMA)), 1. / 90.);
        let at = f.posed.at[knee];
        assert!(turn::length(turn::sub(at, was)) < 0.05, "{was:?} to {at:?}");
        was = at
    }
    assert!(turn::length(turn::sub(was, first)) > 0.1);
    let mut sat = walker();
    sat.step(&now(Stance::Seated(CINEMA)), 1. / 90.);
    assert!(turn::length(turn::sub(was, sat.posed.at[knee])) < 1e-4)
}
/// Whoever looks round from a seat turns their back with their neck, not only
/// their neck, and does not spin when they look behind them.
#[test]
fn who_looks_round_from_a_seat_turns_with_it() {
    let mut f = walker();
    let turned = |f: &Figure, bone: usize| {
        let [x, _, z] = turn::turn(f.posed.turns[bone], [0., 0., 1.]);
        x.atan2(z)
    };
    let (hips, chest) = (f.rig.hips.unwrap(), f.rig.chest);
    let mut was = 0.;
    for i in 0..900 {
        // Round to the left until it is behind them, and past that.
        let yaw = (i as f32 / 200.).min(3.4);
        let head = Pose::aimed([0.; 3], yaw, 0.);
        let now = Now {
            head,
            ..now(Stance::Seated(CINEMA))
        };
        f.step(&now, 1. / 90.);
        let (low, high) = (turned(&f, hips).abs(), turned(&f, chest));
        assert!((high - was).abs() < 0.06, "{yaw}: {was} to {high}");
        assert!(low < 0.5, "{yaw}: {low}");
        if yaw > 1. && yaw < 2.5 {
            assert!(yaw - high.abs() < 1.45, "{yaw}: {high}")
        }
        was = high
    }
    assert!(was.abs() > 1.)
}
/// A walk with all there is to one, which web/src/avatar/figure.test.ts takes
/// too. Set VERON_WALK to write down anew how it goes.
#[test]
fn the_browser_walks_the_same_way() {
    let at = concat!(env!("CARGO_MANIFEST_DIR"), "/web/src/avatar/walk.json");
    let mut f = walker();
    let short = |v: f32| (v as f64 * 1e4).round() / 1e4;
    let (mut x, mut z, mut heads, mut frames) = (0f32, 0f32, vec![], vec![]);
    for n in 0..72 * 6 {
        let t = n as f32 / 72.;
        // Ahead, aside, round a corner, back, and to a seat.
        let ([right, back], yaw) = match t {
            ..0.3 => ([0., 0.], 0.),
            ..1.8 => ([0., -1.7], 0.),
            ..2.6 => ([1.2, 0.], 0.),
            ..3.8 => ([-0.9, -0.9], (t - 2.6) * 0.9),
            ..4.6 => ([0.4, 1.], 1.08),
            _ => ([0., 0.], 0.2),
        };
        (x, z) = (x + right / 72., z + back / 72.);
        let (sits, head) = (t >= 5.2, [x, z, yaw].map(short));
        let [a, b, turned] = head.map(|v| v as f32);
        let now = Now {
            head: Pose::aimed([a, 0., b], turned, 0.),
            ..now(if sits {
                Stance::Seated(CINEMA)
            } else {
                Stance::on(FLOOR)
            })
        };
        heads.push((head, sits));
        f.step(&now, 1. / 72.);
        if n % 9 == 8 {
            let at = f.posed.at.iter().map(|p| p.map(short));
            frames.push(at.collect::<Vec<_>>())
        }
    }
    let bones = f.rig.bones.iter().map(|b| (b.above, b.at.map(short)));
    let goes = serde_json::json!({
        "floor": FLOOR,
        "seat": CINEMA,
        "bones": bones.collect::<Vec<_>>(),
        "heads": heads,
        "every": 9,
        "frames": frames,
    });
    if std::env::var_os("VERON_WALK").is_some() {
        std::fs::write(at, format!("{goes}\n")).unwrap()
    }
    let written: serde_json::Value = serde_json::from_slice(&std::fs::read(at).unwrap()).unwrap();
    assert!(near(&goes, &written), "it is written down otherwise")
}
fn near(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value::*;
    match (a, b) {
        (Number(a), Number(b)) => (a.as_f64().unwrap() - b.as_f64().unwrap()).abs() < 2e-3,
        (Array(a), Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| near(a, b)),
        (Object(a), Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, a)| b.get(k).is_some_and(|b| near(a, b)))
        }
        _ => a == b,
    }
}
/// Pictures of a walk, for whoever changes it: ahead, back, to the side, and
/// from standing. Set VERON_AVATAR and VERON_SCENE_DIR as below; without the
/// first it is the Tworpian.
#[test]
#[ignore = "requires Vulkan"]
fn look_at_a_walk() -> Result<()> {
    let Some(dir) = std::env::var_os("VERON_SCENE_DIR").map(std::path::PathBuf::from) else {
        return Ok(());
    };
    let gpu = Gpu::new()?;
    let avatar = match std::env::var_os("VERON_AVATAR") {
        Some(at) => Arc::new(Avatar::open("", Path::new(&at))?),
        None => Avatar::tworpian(),
    };
    let mut worn = avatar.folder.outfit();
    if let Ok(outfit) = std::env::var("VERON_OUTFIT") {
        worn = avatar.folder.change(&worn, Some(&outfit))
    }
    let size = [300, 420];
    let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
    let floor = Stance::on(1.5);
    // Where to, as the desktop has its axes, and from where it is seen.
    let ways = [
        ("ahead", [0., 0., -1.7], 1.9),
        ("front", [0., 0., -1.7], std::f32::consts::PI - 0.3),
        ("slow", [0., 0., -0.7], 1.9),
        ("back", [0., 0., 1.4], 1.9),
        ("aside", [1.4, 0., 0.], std::f32::consts::PI),
        ("starts", [0., 0., -1.7], 1.9),
    ];
    for (name, speed, yaw) in ways {
        let mut dressed = Dressed::new(&gpu, &avatar, &worn, 7, &Default::default())?;
        let from = if name == "starts" { 0 } else { 220 };
        for n in 0..from + 96 {
            let t = (n as f32 - 30.).max(0.) / 90.;
            let at = turn::add([0.; 3], speed, t);
            let now = Now {
                head: Pose::aimed(at, 0., 0.),
                ..now(floor)
            };
            dressed.figure.step(&now, 1. / 90.);
            if n < from || n % 8 != 0 {
                continue;
            }
            let middle = [at[0], -0.68, at[2] - 0.05];
            let view = View {
                pose: Pose(Pose::aimed(middle, yaw, -0.1)).translate_local(0., 0., 2.6),
                fov: [-0.27, 0.27, 0.38, -0.38],
            };
            let person = Person {
                worn: dressed.frame()?,
                pose: Pose::aimed([0.; 3], 0., 0.),
            };
            portrait(&mut viewport, &view, &person)?;
            let mut pixels = viewport.texture.pixels()?;
            for p in pixels.as_chunks_mut::<4>().0 {
                let a = p[3] as f32 / 255.;
                for (v, under) in p[..3].iter_mut().zip([70., 76., 92.]) {
                    *v = (*v as f32 + under * (1. - a)) as u8
                }
                p[3] = 255
            }
            let file = format!("{name}-{:02}.png", (n - from) / 8);
            crate::scene::tests::save(&dir.join(file), size, &pixels)?
        }
    }
    Ok(())
}
/// Set VERON_AVATAR to a folder and VERON_SCENE_DIR to where its pictures go.
#[test]
#[ignore = "requires Vulkan and an avatar"]
fn look_at_one() -> Result<()> {
    let Some(at) = std::env::var_os("VERON_AVATAR") else {
        return Ok(());
    };
    let dir = std::path::PathBuf::from(std::env::var_os("VERON_SCENE_DIR").unwrap());
    let gpu = Gpu::new()?;
    let avatar = Avatar::open("", Path::new(&at))?;
    let size = [700, 1000];
    let raster = Raster::new(&gpu, size)?;
    let mut viewport = Viewport::new(&raster)?;
    let hand = |x: f32, y: f32, z: f32, pitch: f32| Some(Pose::aimed([x, y, z], 0., pitch));
    let (sat, stood) = (Stance::Seated(CINEMA), Stance::on(1.5));
    let shows = [
        ("a", now(Stance::Shown)),
        ("sat", now(sat)),
        (
            "reach",
            Now {
                hands: [hand(-0.25, -0.3, -0.45, 0.2), hand(0.2, -0.1, -0.4, 0.6)],
                ..now(sat)
            },
        ),
        (
            "look",
            Now {
                head: Pose::aimed([0.05, -0.05, -0.1], 0.8, -0.4),
                ..now(sat)
            },
        ),
        ("stood", now(stood)),
        (
            "wave",
            Now {
                hands: [None, hand(0.35, 0.1, -0.2, 1.3)],
                curls: [RELAXED, [0.; 5]],
                ..now(stood)
            },
        ),
        ("lying", now(Stance::Seated(LOUNGER))),
        (
            "talk",
            Now {
                ring: false,
                mouth: [1., 0., 0.],
                ..now(Stance::Shown)
            },
        ),
    ];
    let mut small = Viewport::new(&Raster::new(&gpu, photo::SIZE)?)?;
    for (name, shot) in [
        ("portrait", photo::Shot::Portrait(avatar.folder.outfit())),
        ("thumbnail", photo::Shot::Avatar),
    ] {
        let pixels = photo::photograph(&gpu, &mut small, &avatar, &shot, &mut Default::default())?;
        crate::scene::tests::save(&dir.join(format!("{name}.png")), photo::SIZE, &pixels)?
    }
    let folder = &avatar.folder;
    let first = folder.outfit();
    let mut looks: Vec<_> = shows
        .iter()
        .map(|(name, now)| (name.to_string(), *now, first.clone()))
        .collect();
    // Then each outfit, and each accessory on its own.
    let mut others: Vec<_> = (folder.outfits().into_iter())
        .map(|o| (o.to_string(), folder.change(&first, Some(o))))
        .collect();
    for i in folder
        .wardrobe
        .iter()
        .filter(|i| i.kind == folder::Sort::Accessory)
    {
        others.push((
            i.id.clone(),
            folder.toggle(&folder.change(&[], None), &i.id),
        ))
    }
    for (what, worn) in others {
        for (name, now) in [&shows[0], &shows[2]] {
            looks.push((format!("{what}-{name}"), *now, worn.clone()))
        }
    }
    let mut dressed = Dressed::new(&gpu, &avatar, &first, 7, &Default::default())?;
    let mut has = first;
    for (name, now, worn) in looks {
        if has != worn {
            dressed = Dressed::new(&gpu, &avatar, &worn, 7, &dressed.skins)?;
            has = worn
        }
        for _ in 0..240 {
            dressed.figure.step(&now, 1. / 90.)
        }
        let head = dressed.figure.rig.eyes;
        let shown = now.stance == Stance::Shown;
        let middle = if shown {
            [0., head[1] * 0.52, 0.]
        } else {
            [0., -0.65, -0.1]
        };
        for (side, yaw) in [
            ("front", std::f32::consts::PI),
            ("side", 1.9),
            ("back", 0.35),
        ] {
            let far = if name == "talk" { 0.9 } else { 2.6 };
            let middle = if name == "talk" { head } else { middle };
            let camera = Pose(Pose::aimed(middle, yaw, -0.1)).translate_local(0., 0., far);
            let t = [0.35 * 0.95, 0.5 * 0.95];
            let view = View {
                pose: camera,
                fov: [-t[0], t[0], t[1], -t[1]],
            };
            let person = Person {
                worn: dressed.frame()?,
                pose: Pose::aimed([0.; 3], 0., 0.),
            };
            portrait(&mut viewport, &view, &person)?;
            let mut pixels = viewport.texture.pixels()?;
            for p in pixels.as_chunks_mut::<4>().0 {
                let a = p[3] as f32 / 255.;
                for (v, under) in p[..3].iter_mut().zip([70., 76., 92.]) {
                    *v = (*v as f32 + under * (1. - a)) as u8
                }
                p[3] = 255
            }
            crate::scene::tests::save(&dir.join(format!("{name}-{side}.png")), size, &pixels)?
        }
    }
    Ok(())
}
/// What someone sees of themselves, sitting and standing, with their hands free
/// and with the controllers in them. Set the same variables as below.
#[test]
#[ignore = "requires Vulkan"]
fn look_at_oneself() -> Result<()> {
    use crate::{
        environment::{Clock, Film, Hall, Room, World},
        scene::{
            draw,
            tests::{eye, save, world},
        },
        ui::{Desktop, shell::me},
    };
    let Some(dir) = std::env::var_os("VERON_SCENE_DIR").map(std::path::PathBuf::from) else {
        return Ok(());
    };
    let gpu = Gpu::new()?;
    let avatar = match std::env::var_os("VERON_AVATAR") {
        Some(at) => Arc::new(Avatar::open("", Path::new(&at))?),
        None => Avatar::tworpian(),
    };
    let mut worn = avatar.folder.outfit();
    if let Ok(outfit) = std::env::var("VERON_OUTFIT") {
        worn = avatar.folder.change(&worn, Some(&outfit))
    }
    // One more thing to have on, by its id.
    worn.extend(std::env::var("VERON_ITEM").ok().filter(|v| !v.is_empty()));
    let worn = avatar.folder.settle(worn);
    let size = [640, 640];
    let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
    let mut film = Film::new(&gpu)?;
    film.texture.wait()?;
    let place = World::Penthouse;
    let plan = place.plan();
    let mut hall = Hall::new(&gpu, place)?;
    let seat = std::env::var("VERON_SEAT").map_or(4, |v| v.parse().unwrap());
    let mut sky = Clock::default().sky(&Desktop::default(), false);
    sky.shade = 1.;
    sky.room = Some(Room {
        world: place,
        part: plan.seats[seat].part,
        time: 0.,
        amount: 1.,
        frame: sky.frame,
        blink: 0.,
        drained: 0.,
        tide: 0.,
    });
    let own = Pose(sky.frame).then(place.seat_frame(seat));
    let mut scene = world(sky, &film.image(), vec![]);
    scene.room = Some(hall.whole(&scene.sky, &film, None, false)?);
    let hand = |x: f32, y, z, yaw, pitch| Some(Pose::aimed([x, y, z], yaw, pitch));
    let free = [
        hand(-0.18, -0.32, -0.42, -0.3, 0.3),
        hand(0.2, -0.3, -0.4, 0.4, 0.5),
    ];
    let sat = Stance::Seated(plan.seats[seat].rest);
    let stood = Stance::on(1.6);
    for (name, stance, hands, holds) in [
        ("sat", sat, [None; 2], false),
        ("free", sat, free, false),
        ("holds", sat, free, true),
        ("stands", stood, free, false),
    ] {
        let mut dressed = Dressed::new(&gpu, &avatar, &worn, 7, &Default::default())?;
        dressed.figure.own = true;
        for (from, yaw, pitch) in [
            ("down", 0., -1.05),
            ("hands", 0., -0.55),
            ("round", 1.5, -0.8),
            // With their chin on their chest.
            ("under", 0., -1.3),
        ] {
            // Who lies flat looks up at the ceiling.
            let pitch = pitch
                + if from != "under" && plan.seats[seat].rest.lean > 1. {
                    0.9
                } else {
                    0.
                };
            let head = Pose::aimed([0.; 3], yaw, pitch);
            let now = Now {
                head,
                hands,
                holds,
                ..now(stance)
            };
            for _ in 0..200 {
                dressed.figure.step(&now, 1. / 90.)
            }
            let mut seen = dressed.frame()?;
            if holds {
                // These stand for the real ones.
                let held = dressed.figure.controllers();
                seen.push(dressed.controllers.frame(&held, &[])?)
            }
            // The room is as large as it is to them.
            let frame = Pose(scene.sky.frame).times(1. / dressed.figure.small());
            scene.sky.room.as_mut().unwrap().frame = frame;
            let own = Pose(Pose(frame).then(place.seat_frame(seat)));
            let pose = own.then(me::put(&dressed.figure, dressed.figure.eyes()));
            scene.people = vec![];
            scene.own = Some(Person { worn: seen, pose });
            scene.controllers = holds;
            let view = View {
                pose: Pose(own.then(dressed.figure.eyes())).squared(),
                fov: [-0.9, 0.9, 0.9, -0.9],
            };
            draw(&mut viewport, &view, &scene, 0., &[], &[])?;
            let file = dir.join(format!("{name}-{from}.png"));
            save(&file, size, &viewport.texture.pixels()?)?
        }
        // And as others see them.
        scene.own = None;
        scene.sky.room.as_mut().unwrap().frame = scene.sky.frame;
        dressed.figure.own = false;
        let head = Pose::aimed([0.; 3], 0., -0.2);
        let now = Now {
            head,
            hands,
            holds,
            ..now(stance)
        };
        for _ in 0..200 {
            dressed.figure.step(&now, 1. / 90.)
        }
        scene.people = vec![Person {
            worn: dressed.frame()?,
            pose: own,
        }];
        for (from, at, yaw, pitch) in [
            ("front", [0.3, 0.2, -1.45], 0.2, -0.25),
            ("near", [0.45, -0.12, -0.75], 0.9, -0.25),
        ] {
            let view = View {
                pose: Pose(own).then(eye(at, std::f32::consts::PI + yaw, pitch)),
                fov: [-0.55, 0.55, 0.55, -0.55],
            };
            draw(&mut viewport, &view, &scene, 0., &[], &[])?;
            let file = dir.join(format!("{name}-{from}.png"));
            save(&file, size, &viewport.texture.pixels()?)?
        }
    }
    Ok(())
}
/// Someone in each kind of seat there is, from before them, from the side and
/// from above: as they should sit, with their head higher than that, and
/// leaning. Set VERON_AVATAR and VERON_SCENE_DIR as above, and VERON_OUTFIT
/// to what they have on.
#[test]
#[ignore = "requires Vulkan"]
fn look_at_who_sits() -> Result<()> {
    use crate::{
        environment::{Clock, Film, Hall, Room, World},
        scene::{
            draw,
            tests::{eye, save, world},
        },
        ui::Desktop,
    };
    let Some(dir) = std::env::var_os("VERON_SCENE_DIR").map(std::path::PathBuf::from) else {
        return Ok(());
    };
    let gpu = Gpu::new()?;
    let avatar = match std::env::var_os("VERON_AVATAR") {
        Some(at) => Arc::new(Avatar::open("", Path::new(&at))?),
        None => Avatar::tworpian(),
    };
    let folder = &avatar.folder;
    let mut worn = folder.outfit();
    if let Ok(outfit) = std::env::var("VERON_OUTFIT") {
        worn = folder.change(&worn, Some(&outfit))
    }
    let size = [560, 560];
    let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
    let mut film = Film::new(&gpu)?;
    film.texture.wait()?;
    for (place, seats) in [
        (World::Cinema, &[("chair", 0), ("home", usize::MAX)][..]),
        (World::Penthouse, &[("deck", 1), ("sofa", 4), ("bed", 7)]),
        (World::Lake, &[("lake", 1)]),
    ] {
        let mut hall = Hall::new(&gpu, place)?;
        let plan = place.plan();
        for &(name, seat) in seats {
            let seat = if seat == usize::MAX { plan.home } else { seat };
            let mut sky = Clock::default().sky(&Desktop::default(), false);
            sky.shade = 1.;
            sky.room = Some(Room {
                world: place,
                part: plan.seats[seat].part,
                time: 0.,
                amount: 1.,
                frame: sky.frame,
                blink: 0.,
                drained: 0.,
                tide: 0.,
            });
            let own = Pose(sky.frame).then(place.seat_frame(seat));
            let mut scene = world(sky, &film.image(), vec![]);
            scene.room = Some(hall.whole(&scene.sky, &film, None, false)?);
            let rest = plan.seats[seat].rest;
            // Whoever lies flat looks up at the screen there.
            let ahead = if plan.parts[plan.seats[seat].part].bed() {
                1.3
            } else {
                0.1
            };
            for (pose, head) in [
                ("rest", Pose::aimed([0.; 3], 0., ahead)),
                ("high", Pose::aimed([0., 0.14, 0.], 0., ahead)),
                ("lean", Pose::aimed([0.12, -0.05, -0.2], 0.5, -0.3)),
                ("aside", Pose::aimed([0.05, 0., 0.], -1.5, 0.)),
                ("behind", Pose::aimed([0.05, 0., 0.], 2.7, 0.)),
            ] {
                let mut dressed = Dressed::new(&gpu, &avatar, &worn, 7, &Default::default())?;
                let now = Now {
                    head,
                    ..now(Stance::Seated(rest))
                };
                for _ in 0..200 {
                    dressed.figure.step(&now, 1. / 90.)
                }
                scene.people = vec![Person {
                    worn: dressed.frame()?,
                    pose: own,
                }];
                for (from, at, yaw, pitch) in [
                    ("front", [0.35, 0.35, -1.75], 0.2, -0.38),
                    ("side", [1.75, 0.1, -0.35], -1.57, -0.22),
                    ("above", [0., 1.15, -0.95], 0., -1.05),
                ] {
                    let turned = if from == "side" {
                        yaw
                    } else {
                        std::f32::consts::PI + yaw
                    };
                    let view = View {
                        pose: Pose(own).then(eye(at, turned, pitch)),
                        fov: [-0.55, 0.55, 0.55, -0.55],
                    };
                    draw(&mut viewport, &view, &scene, 0., &[], &[])?;
                    let file = format!("{name}-{pose}-{from}.png");
                    save(&dir.join(file), size, &viewport.texture.pixels()?)?
                }
            }
        }
    }
    Ok(())
}
/// Someone who has the wave pool's ring round them: on its floor, wading and
/// afloat, from before them, from the side and as they see it. Set the same
/// variables as above.
#[test]
#[ignore = "requires Vulkan"]
fn look_at_who_floats() -> Result<()> {
    use crate::{
        environment::{Clock, Film, Hall, Room, World},
        scene::{
            Prop, draw,
            tests::{eye, save, world},
        },
        ui::Desktop,
    };
    let Some(dir) = std::env::var_os("VERON_SCENE_DIR").map(std::path::PathBuf::from) else {
        return Ok(());
    };
    let gpu = Gpu::new()?;
    let avatar = match std::env::var_os("VERON_AVATAR") {
        Some(at) => Arc::new(Avatar::open("", Path::new(&at))?),
        None => Avatar::tworpian(),
    };
    let folder = &avatar.folder;
    let mut worn = folder.change(&folder.outfit(), None);
    for id in std::env::var("VERON_WORN").unwrap_or_default().split(' ') {
        if folder.wardrobe.iter().any(|i| i.id == id) {
            worn = folder.toggle(&worn, id)
        }
    }
    let size = [700, 700];
    let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
    let mut film = Film::new(&gpu)?;
    film.texture.wait()?;
    let place = World::WavePool;
    let (plan, tide) = (place.plan(), 40.);
    let ring = place.item(&gpu, &place.items()[0])?;
    let mut hall = Hall::new(&gpu, place)?;
    let mut sky = Clock::default().sky(&Desktop::default(), false);
    sky.shade = 1.;
    sky.room = Some(Room {
        world: place,
        part: 0,
        time: 0.,
        amount: 1.,
        frame: sky.frame,
        blink: 0.,
        drained: 0.,
        tide,
    });
    let own = Pose(sky.frame);
    let mut scene = world(sky, &film.image(), vec![]);
    scene.room = Some(hall.whole(&scene.sky, &film, None, false)?);
    let hand = |x: f32, y: f32, z: f32| Some(Pose::aimed([x, y, z], 0., 0.3));
    for (name, [x, z], yaw, hands) in [
        ("dry", [-3., 9.], 0.6, [None; 2]),
        ("wades", [-1., 0.6], 0., [None; 2]),
        ("floats", [0., -8.], 0.4, [None; 2]),
        (
            "holds",
            [1., -9.],
            -0.5,
            [hand(-0.3, -0.45, -0.35), hand(0.3, -0.45, -0.35)],
        ),
    ] {
        let mut dressed = Dressed::new(&gpu, &avatar, &worn, 7, &Default::default())?;
        let small = dressed.figure.small();
        let floor = plan.ground.floor([x, z]);
        let sea = plan.ground.sea([x, z], tide).map(|s| s.height);
        let stands = floor + 1.6 * small;
        let waist = dressed.figure.waist();
        let floats = place.items()[0].floats.unwrap() + waist / small - figure::WAIST;
        let up = sea.map_or(stands, |s| s + floats * small);
        let (eyes, stance) = told(up.max(stands), floor, small);
        let head = Pose::aimed([x, eyes, z], yaw, -0.1);
        let now = Now {
            head,
            ring: true,
            hands: hands.map(|h| h.map(|h| Pose(head).then(h))),
            ..now(stance)
        };
        for _ in 0..200 {
            dressed.figure.step(&now, 1. / 90.)
        }
        let seen = dressed.figure.eyes();
        let at = Pose(plan.ground.worn(Pose(seen).origin(), waist, tide)).sized(small);
        scene.worn = vec![Prop {
            mesh: ring.clone(),
            pose: own.then(at),
        }];
        scene.people = vec![Person {
            worn: dressed.frame()?,
            pose: own.0,
        }];
        let around = Pose(Pose::aimed(Pose(seen).origin(), yaw, 0.));
        for (from, at, turned, pitch) in [
            (
                "front",
                [0.5, 0.1, -1.7],
                std::f32::consts::PI + 0.29,
                -0.28,
            ),
            ("side", [1.7, 0.1, 0.], -std::f32::consts::FRAC_PI_2, -0.28),
            ("above", [0., 1.1, -0.7], std::f32::consts::PI, -1.),
        ] {
            let view = View {
                pose: own.then(around.then(eye(at, turned, pitch))),
                fov: [-0.55, 0.55, 0.55, -0.55],
            };
            draw(&mut viewport, &view, &scene, 0., &[], &[])?;
            let file = format!("{name}-{from}.png");
            save(&dir.join(file), size, &viewport.texture.pixels()?)?
        }
    }
    Ok(())
}
/// How others are told of someone `small` whose eyes are at `y`, over the floor of a
/// pool, and how they see them.
fn told(y: f32, floor: f32, small: f32) -> (f32, Stance) {
    use crate::environment::walk::{STANDS, hangs, human};
    let eyes = human(y, Some(-floor), small, true);
    let over = eyes - floor - STANDS;
    let (air, up) = hangs(over);
    let floor = if over > 0. { -floor - up } else { -floor };
    (eyes, Stance::Standing { floor, air })
}
/// A film of who floats in the wave pool, as its waves take them: from beside it, as
/// they see it and from the beach. Everyone is moved as a guest is. VERON_FILM may name
/// one of the shots, VERON_SCENE_DIR says where they go, and the rest is as above.
#[test]
#[ignore = "requires Vulkan and FFmpeg"]
fn film_who_floats() -> Result<()> {
    use crate::{
        environment::splash::Splash,
        environment::{Clock, Film, Hall, Room, World, walk::Walk},
        geom::{Placement, ZOrder},
        scene::{
            Prop, Quad, draw,
            tests::{eye, world},
        },
        ui::{
            Desktop,
            shell::{
                splash::{Swimmer, dips},
                theater::Glow,
            },
        },
        vulkan::Texture,
    };
    use std::{f32::consts::PI, io::Write, process};
    let Some(dir) = std::env::var_os("VERON_SCENE_DIR").map(std::path::PathBuf::from) else {
        return Ok(());
    };
    const FPS: usize = 30;
    // How often they are moved for each picture.
    const FINE: usize = 3;
    let gpu = Gpu::new()?;
    let ours = match std::env::var_os("VERON_AVATAR") {
        Some(at) => Arc::new(Avatar::open("", Path::new(&at))?),
        None => Avatar::tworpian(),
    };
    let size = [1280, 720];
    let mut viewport = Viewport::new(&Raster::new(&gpu, size)?)?;
    // What plays: a picture, with which its screen lights the room.
    let still = concat!(env!("CARGO_MANIFEST_DIR"), "/site/video/penthouse.jpg");
    let still = gdk_pixbuf::Pixbuf::from_file_at_scale(still, 1600, 900, false)?;
    let still = still.add_alpha(false, 0, 0, 0)?;
    let mut screen = Texture::new(&gpu, [1600, 900])?;
    screen.upload(&still.read_pixel_bytes())?;
    let mut film = Film::new(&gpu)?;
    film.texture.wait()?;
    film.update(&screen)?;
    let place = World::WavePool;
    let plan = place.plan();
    let item = &place.items()[0];
    let ring = place.item(&gpu, item)?;
    let mut hall = Hall::new(&gpu, place)?;
    // Who is where and looks where to, the seconds it is filmed for, and from where. The
    // highest wave of a set is at the far wall some seconds before the first picture.
    type Shot<'a> = (&'a str, &'a [([f32; 2], f32)], usize, Option<[f32; 5]>);
    let shots: [Shot; 4] = [
        (
            "ride",
            &[([-1.7, -5.3], -1.9), ([1.4, -7.3], -1.6)],
            16,
            Some([-4.7, 1.0, -4.0, 1.24, -0.12]),
        ),
        (
            "eyes",
            &[([-2.5, -8.], 1.45), ([0.9, -6.9], -2.2)],
            12,
            None,
        ),
        (
            "beach",
            &[([-0.5, -1.9], 2.6), ([1.9, -4.2], PI)],
            12,
            Some([2.2, 0.8, 2.6, -0.48, -0.1]),
        ),
        // One falls in beside another, kicks, and slaps the water.
        (
            "splash",
            &[([-0.2, -6.6], -2.3), ([1.5, -7.5], -2.6)],
            13,
            Some([-3.4, 1.9, -4.0, 0.92, -0.36]),
        ),
    ];
    let only = std::env::var("VERON_FILM").ok();
    for (name, people, seconds, from) in shots {
        if only.as_ref().is_some_and(|only| only != name) {
            continue;
        }
        let mut swimmers = vec![];
        for (i, &([x, z], yaw)) in people.iter().enumerate() {
            let avatar = if i == 0 { &ours } else { &Avatar::tworpian() };
            let folder = &avatar.folder;
            let mut worn = folder.outfit();
            if i == 0
                && let Ok(all) = std::env::var("VERON_WORN")
            {
                worn = folder.change(&worn, None);
                for id in all.split(' ') {
                    worn = folder.toggle(&worn, id)
                }
            }
            let dressed = Dressed::new(&gpu, avatar, &worn, 7 + i as u32, &Default::default())?;
            let small = dressed.figure.small();
            let tall = 1.6 * small;
            let seat = Pose::aimed([x, plan.ground.floor([x, z]) + tall, z], yaw, 0.);
            let mut walk = Walk::beside(&plan.ground, seat, tall);
            let lower = dressed.figure.waist() / small - figure::WAIST;
            walk.buoy = item.floats.map(|f| f + lower);
            swimmers.push((dressed, walk, small, yaw))
        }
        let out = dir.join(format!("{name}.mp4"));
        let mut ffmpeg = process::Command::new("ffmpeg")
            .args([
                "-y",
                "-loglevel",
                "error",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
            ])
            .args([
                "-s", "1280x720", "-r", "30", "-i", "-", "-pix_fmt", "yuv420p",
            ])
            .args(["-c:v", "libx264", "-crf", "17", "-preset", "veryfast"])
            .arg(out)
            .stdin(process::Stdio::piped())
            .spawn()?;
        // They have been in for a while when it begins.
        let lead = 4 * FPS;
        let mut splash = Splash::new(plan.ground.pool.as_ref().unwrap());
        for n in 0..lead + seconds * FPS {
            let mut tide = 0.;
            for fine in 0..FINE {
                tide = 42. + (n * FINE + fine) as f32 / (FPS * FINE) as f32;
                let dt = 1. / (FPS * FINE) as f32;
                let mut within = vec![];
                // Seconds of the film.
                let t = ((n * FINE + fine) as f32 / FINE as f32 - lead as f32) / FPS as f32;
                let plays = name == "splash";
                for (i, (dressed, walk, small, yaw)) in swimmers.iter_mut().enumerate() {
                    walk.tide = tide;
                    let up = 0.7 * splash.at([walk.at[0], walk.at[2]]);
                    walk.stir += (up - walk.stir) * (1. - (-dt * 10.).exp());
                    let first = plays && i == 0;
                    if first && t < 0.7 {
                        walk.hold(2.6)
                    }
                    if first && [3.6, 4.9].iter().any(|k| (t - k).abs() < dt) {
                        walk.jump()
                    }
                    walk.update(&plan.ground, [0.; 2], [0.; 2], dt);
                    let [x, y, z] = walk.at;
                    let (eyes, stance) = told(y, plan.ground.floor([x, z]), *small);
                    let look = 0.16 * (tide * 0.7 + 2. * i as f32).sin();
                    let head = Pose::aimed([x, eyes, z], *yaw + look, -0.08);
                    // Both hands, and then one and the other.
                    let slaps = first && (6.3..11.5).contains(&t);
                    let hand = |k: usize| {
                        let side = if k == 0 { -1. } else { 1. };
                        let turn = if t < 8.4 { 0. } else { PI * k as f32 };
                        let up = 0.22 * (0.5 + 0.5 * ((t - 6.3) * 2. * PI / 0.5 + turn).cos());
                        Pose(head).then(Pose::aimed(
                            [0.56 * side, -0.76 + up * 1.3, -0.36],
                            0.,
                            -0.4,
                        ))
                    };
                    let hands = [0, 1].map(|k| slaps.then(|| hand(k)));
                    let eyes_at = [x, y, z];
                    within.push(Swimmer {
                        id: i as u32,
                        eyes: eyes_at,
                        small: *small,
                        ring: Some(dressed.figure.waist()),
                        hands: hands.map(|h| {
                            let h = Pose(h?).origin();
                            Some(std::array::from_fn(|k| {
                                eyes_at[k] + (h[k] - [x, eyes, z][k]) * *small
                            }))
                        }),
                    });
                    let now = Now {
                        head,
                        hands,
                        ring: true,
                        ..now(stance)
                    };
                    dressed.figure.step(&now, dt)
                }
                let floor = |w: &Swimmer| plan.ground.floor([w.eyes[0], w.eyes[2]]);
                let all: Vec<_> = within.iter().flat_map(|w| dips(floor(w), w)).collect();
                splash.update(&plan.ground, tide, &all, dt)
            }
            if n < lead {
                continue;
            }
            let mut sky = Clock::default().sky(&Desktop::default(), false);
            sky.shade = 0.7;
            sky.glow = Some(Glow {
                amount: 0.5,
                ..Default::default()
            });
            sky.room = Some(Room {
                world: place,
                part: 0,
                time: 0.,
                amount: 1.,
                frame: sky.frame,
                blink: 0.,
                drained: 0.,
                tide,
            });
            let own = Pose(sky.frame);
            let picture = plan.parts[0].screen;
            let playing = Quad {
                image: screen.image().unwrap(),
                place: Placement::flat(own.then(picture.pose()), picture.half.map(|v| 2. * v)),
                alpha: 1.,
                order: ZOrder::Room,
            };
            hall.stir(&splash)?;
            let mut scene = world(sky, &film.image(), vec![playing]);
            scene.room = Some(hall.whole(&scene.sky, &film, None, false)?);
            let seen = |(i, walk): (usize, &Walk)| {
                let yaw = people[i].1 + 0.10 * (tide * 0.35).sin();
                own.then(eye(walk.at, yaw, -0.22))
            };
            let pose = match from {
                Some([x, y, z, yaw, pitch]) => own.then(eye([x, y, z], yaw, pitch)),
                None => seen((0, &swimmers[0].1)),
            };
            for (i, (dressed, _, small, _)) in swimmers.iter_mut().enumerate() {
                let eyes = Pose(dressed.figure.eyes()).origin();
                let at = Pose(plan.ground.worn(eyes, dressed.figure.waist(), tide)).sized(*small);
                scene.worn.push(Prop {
                    mesh: ring.clone(),
                    pose: own.then(at),
                });
                // Nobody sees their own head from inside it.
                if from.is_some() || i > 0 {
                    scene.people.push(Person {
                        worn: dressed.frame()?,
                        pose: own.0,
                    })
                }
            }
            let view = View {
                pose,
                fov: [-0.85, 0.85, 0.478, -0.478],
            };
            draw(&mut viewport, &view, &scene, 0., &[], &[])?;
            let pixels = viewport.texture.pixels()?;
            ffmpeg.stdin.as_mut().unwrap().write_all(&pixels)?
        }
        drop(ffmpeg.stdin.take());
        assert!(ffmpeg.wait()?.success())
    }
    Ok(())
}
#[test]
fn fingers_that_are_guessed_at_mean_something() {
    use super::figure::{RELAXED, gesture};
    for (told, seen) in [
        ([0.9, 0.95, 1., 1., 1.], [1.; 5]),
        ([0., 0., 0.1, 0.1, 0.1], [0.; 5]),
        ([0.9, 0., 1., 1., 1.], [1., 0., 1., 1., 1.]),
        ([0., 0.5, 1., 1., 1.], [0., 1., 1., 1., 1.]),
        ([0.9, 0., 0., 0., 0.], [1., 0., 0., 1., 1.]),
        ([0., 0., 1., 1., 1.], [0., 0., 1., 1., 1.]),
        ([0.9, 1., 0., 0., 0.], [1., 0., 1., 1., 0.]),
        // Resting on it is nothing in particular.
        ([0.9, 0.5, 1., 1., 1.], [0.9, 0.5, 1., 1., 1.]),
        (RELAXED, RELAXED),
    ] {
        assert_eq!(gesture(told), seen)
    }
}
