use super::{dressed::Dressed, figure::*, *};
use crate::{
    geom::Pose,
    scene::{Person, View, portrait},
    vulkan::{Gpu, Raster, Viewport},
};

const CINEMA: Rest = Rest {
    cushion: 0.86,
    hips: 0.02,
    feet: 1.5,
    lying: false,
};
const LOUNGER: Rest = Rest {
    cushion: 0.48,
    hips: 0.4,
    feet: 0.48,
    lying: true,
};
fn now(stance: Stance) -> Now<'static> {
    Now {
        head: Pose::aimed([0.; 3], 0., 0.),
        hands: [None; 2],
        curls: [RELAXED; 2],
        stance,
        mouth: [0.; 3],
        expression: None,
    }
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
    let (sat, stood) = (Stance::Seated(CINEMA), Stance::Standing { floor: 1.5 });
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
        let pixels = photo::photograph(&gpu, &mut small, &avatar, &shot)?;
        crate::scene::tests::save(&dir.join(format!("{name}.png")), photo::SIZE, &pixels)?
    }
    let mut dressed = Dressed::new(&gpu, &avatar, &avatar.folder.outfit(), 7)?;
    for (name, now) in shows {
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
