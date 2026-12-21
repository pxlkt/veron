//! Exports room plans, screens, meshes and Vulkan parity reference renders for
//! the browser client (`web/generated`, `web/parity`).
use super::*;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize)]
struct SeatJson {
    row: char,
    number: u8,
    eye: Point,
    shape: Vec<[f32; 2]>,
}

#[derive(Serialize)]
struct PlanJson {
    outline: Vec<[f32; 2]>,
    stage: Vec<[f32; 2]>,
    seats: Vec<SeatJson>,
    home: usize,
}

#[derive(Serialize)]
struct ScreenJson {
    center: Point,
    half: [f32; 2],
    angles: Point,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WorldJson {
    name: &'static str,
    in_penthouse: bool,
    level: bool,
    plan: PlanJson,
    screen: ScreenJson,
}

#[derive(Serialize)]
#[allow(non_snake_case)]
struct WorldsJson {
    Cinema: WorldJson,
    Deck: WorldJson,
    Living: WorldJson,
    Bedroom: WorldJson,
}

fn world_json(world: World) -> WorldJson {
    let plan = world.plan();
    let screen = world.screen();
    WorldJson {
        name: world.name(),
        in_penthouse: world.in_penthouse(),
        level: world.level(),
        plan: PlanJson {
            outline: plan.outline.clone(),
            stage: plan.stage.clone(),
            seats: plan
                .seats
                .iter()
                .map(|s| SeatJson {
                    row: s.row,
                    number: s.number,
                    eye: s.eye,
                    shape: s.shape.clone(),
                })
                .collect(),
            home: plan.home,
        },
        screen: ScreenJson {
            center: screen.center,
            half: screen.half,
            angles: screen.angles,
        },
    }
}

fn encode_mesh(mesh: &Builder) -> Vec<u8> {
    let vcount = mesh.vertices.len() as u32;
    let icount = mesh.indices.len() as u32;
    let mut out = Vec::with_capacity(16 + mesh.vertices.len() * 32 + mesh.indices.len() * 4);
    out.extend_from_slice(b"VRM1");
    out.extend_from_slice(&vcount.to_le_bytes());
    out.extend_from_slice(&icount.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for v in &mesh.vertices {
        for f in v {
            out.extend_from_slice(&f.to_le_bytes());
        }
    }
    for i in &mesh.indices {
        out.extend_from_slice(&i.to_le_bytes());
    }
    out
}

fn filename(world: World) -> &'static str {
    match world {
        World::Cinema => "cinema.bin",
        World::Deck => "deck.bin",
        World::Living => "living.bin",
        World::Bedroom => "bedroom.bin",
    }
}

#[test]
#[ignore = "exports room plans and meshes for the web client"]
fn export_web_rooms() -> Result<()> {
    let worlds = WorldsJson {
        Cinema: world_json(World::Cinema),
        Deck: world_json(World::Deck),
        Living: world_json(World::Living),
        Bedroom: world_json(World::Bedroom),
    };
    let json = serde_json::to_string_pretty(&worlds)?;
    let dir = std::env::var_os("VERON_WEB_EXPORT_DIR");
    if let Some(dir) = &dir {
        let dir = Path::new(dir);
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join("worlds.json"), format!("{json}\n"))?;
    }
    for world in World::ALL {
        let mesh = world.mesh();
        assert!(!mesh.vertices.is_empty() && !mesh.indices.is_empty());
        let bytes = encode_mesh(&mesh);
        eprintln!(
            "{world:?}: {} vertices, {} triangles, {} bytes raw",
            mesh.vertices.len(),
            mesh.indices.len() / 3,
            bytes.len()
        );
        if let Some(dir) = &dir {
            std::fs::write(Path::new(dir).join(filename(world)), &bytes)?;
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParityRoom {
    world: String,
    time: f32,
    amount: f32,
    frame: Matrix,
    blink: f32,
}

#[derive(Deserialize)]
struct ParityGlow {
    center: [f32; 2],
    extent: [f32; 2],
    amount: f32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParityScreen {
    pose: Matrix,
    size: [f32; 2],
    curve: f32,
    alpha: f32,
    in_room: bool,
}

#[derive(Deserialize)]
struct ParityBeam {
    ray: Matrix,
    length: f32,
}

#[derive(Deserialize)]
struct ParityHighlight {
    rect: [f32; 4],
    radius: f32,
    amount: f32,
}

#[derive(Deserialize)]
struct ParityGlass {
    pose: Matrix,
    size: [f32; 2],
    alpha: f32,
    highlight: Option<ParityHighlight>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParityView {
    name: String,
    size: [u32; 2],
    pose: Matrix,
    fov: [f32; 4],
    room: Option<ParityRoom>,
    environment: String,
    previous: String,
    fade: f32,
    shade: f32,
    seconds: f32,
    sky_frame: Matrix,
    glow: Option<ParityGlow>,
    film_divisor: u8,
    screen: Option<ParityScreen>,
    #[serde(default)]
    beams: Vec<ParityBeam>,
    glass: Option<ParityGlass>,
}

fn parse_world(name: &str) -> Result<World> {
    match name {
        "Cinema" => Ok(World::Cinema),
        "Deck" => Ok(World::Deck),
        "Living" => Ok(World::Living),
        "Bedroom" => Ok(World::Bedroom),
        other => anyhow::bail!("unknown world: {other}"),
    }
}

fn parse_env(name: &str) -> Result<crate::environment::Environment> {
    use crate::environment::Environment;
    match name {
        "Sclimmer" => Ok(Environment::Sclimmer),
        "Undertow" => Ok(Environment::Undertow),
        "Orrery" => Ok(Environment::Orrery),
        "Lanterns" => Ok(Environment::Lanterns),
        "Black" => Ok(Environment::Black),
        "Passthrough" => Ok(Environment::Passthrough),
        other => anyhow::bail!("unknown environment: {other}"),
    }
}

/// Deterministic premultiplied ink pattern for glass parity: clear border,
/// translucent smoked glass card, and an opaque white header bar.
fn parity_glass_ink([w, h]: [u32; 2]) -> Vec<u8> {
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            let margin_x = w / 16;
            let margin_y = h / 10;
            if x < margin_x || x >= w - margin_x || y < margin_y || y >= h - margin_y {
                continue;
            }
            if y < margin_y + h / 6 && x >= margin_x + w / 12 && x < w - margin_x - w / 12 {
                out[idx..idx + 4].copy_from_slice(&[240, 244, 250, 255]);
            } else {
                // Premultiplied rgba(26, 28, 38, 136/255)
                out[idx..idx + 4].copy_from_slice(&[14, 15, 20, 136]);
            }
        }
    }
    out
}

#[test]
#[ignore = "renders Vulkan reference views for web room parity"]
fn render_web_parity() -> Result<()> {
    use crate::{
        environment::{Film, Lighting, Room, Sky},
        geom::{Placement, Pose, ZOrder, pixels},
        scene::{Beam, Quad, View, draw, tests::world as make_scene},
        ui::shell::theater::Glow,
        vulkan::{Gpu, Kernel, Raster, Texture, Viewport},
    };
    use std::collections::HashMap;

    let (Some(spec_path), Some(out_dir)) = (
        std::env::var_os("VERON_PARITY_SPEC"),
        std::env::var_os("VERON_PARITY_OUT"),
    ) else {
        // When invoked via `cargo test -- --include-ignored`, succeed cleanly.
        return Ok(());
    };

    let views: Vec<ParityView> = serde_json::from_str(&std::fs::read_to_string(&spec_path)?)?;
    let out_dir = Path::new(&out_dir);
    std::fs::create_dir_all(out_dir)?;

    let gpu = Gpu::new()?;
    let base_film = super::tests::frame()?;
    let mut halls: HashMap<u8, Arc<Hall>> = HashMap::new();
    let mut viewports: HashMap<[u32; 2], Viewport> = HashMap::new();
    let mut screens: HashMap<u8, (Texture, Film)> = HashMap::new();
    let mut black_film = Film::new(&gpu)?;
    black_film.texture.wait()?;
    let mut pano_target = Texture::new(&gpu, [1024, 512])?;

    for v in &views {
        let vp = match viewports.entry(v.size) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(Viewport::new(&Raster::new(&gpu, v.size)?)?)
            }
        };

        if v.film_divisor > 0 && !screens.contains_key(&v.film_divisor) {
            let mut tex = Texture::new(&gpu, [1600, 900])?;
            let mut px = base_film.clone();
            if v.film_divisor > 1 {
                for p in px.as_chunks_mut::<4>().0 {
                    for c in &mut p[..3] {
                        *c /= v.film_divisor;
                    }
                }
            }
            tex.upload(&px)?;
            let mut film = Film::new(&gpu)?;
            film.texture.wait()?;
            film.update(&tex)?;
            film.texture.wait()?;
            screens.insert(v.film_divisor, (tex, film));
        }
        let (screen_tex, film_img, film_tex) = if v.film_divisor == 0 {
            (None, black_film.image(), &black_film.texture)
        } else {
            let entry = &screens[&v.film_divisor];
            (Some(&entry.0), entry.1.image(), &entry.1.texture)
        };

        let parsed_room = v
            .room
            .as_ref()
            .map(|r| {
                Ok::<_, anyhow::Error>(Room {
                    world: parse_world(&r.world)?,
                    time: r.time,
                    amount: r.amount,
                    frame: r.frame,
                    blink: r.blink,
                })
            })
            .transpose()?;

        let sky = Sky {
            room: parsed_room,
            environment: parse_env(&v.environment)?,
            previous: parse_env(&v.previous)?,
            fade: v.fade,
            shade: v.shade,
            glow: v.glow.as_ref().map(|g| Glow {
                center: g.center,
                extent: g.extent,
                amount: g.amount,
            }),
            real: false,
            seconds: v.seconds,
            frame: v.sky_frame,
        };

        let mut quads = vec![];
        if let (Some(scr), Some(tex)) = (&v.screen, screen_tex) {
            quads.push(Quad {
                image: tex.image().unwrap(),
                place: Placement {
                    pose: scr.pose,
                    size: scr.size,
                    curve: scr.curve,
                },
                alpha: scr.alpha,
                order: if scr.in_room {
                    ZOrder::Room
                } else {
                    ZOrder::Window
                },
            });
        }

        // Keep glass Texture alive until after `draw`.
        let mut glass_tex_holder: Option<Texture> = None;
        if let Some(glass) = &v.glass {
            let mut lighting = Lighting::new(&gpu, [1024, 512])?;
            lighting.update(&sky, &mut pano_target, film_tex)?;
            pano_target.wait()?;

            let gsize = pixels(glass.size);
            let mut ink = Texture::new(&gpu, gsize)?;
            ink.upload(&parity_glass_ink(gsize))?;
            ink.wait()?;
            let mut out = Texture::new(&gpu, gsize)?;

            let mut params = [0f32; 32];
            let mut set_pose = |offset: usize, m: Matrix, [w, h]: [f32; 2]| {
                let m = Pose(m).within(sky.frame);
                for i in 0..3 {
                    params[offset + i] = m[i][3];
                    params[offset + 4 + i] = m[i][0] * w;
                    params[offset + 8 + i] = m[i][1] * h;
                }
            };
            set_pose(0, glass.pose, glass.size);
            let mut client = &pano_target;
            if let (Some(scr), Some(tex)) = (&v.screen, screen_tex)
                && scr.alpha > 0.
            {
                client = tex;
                set_pose(12, scr.pose, [1. / scr.size[0], 1. / scr.size[1]]);
                params[24..27].copy_from_slice(&Pose(Pose(scr.pose).within(sky.frame)).axis(2));
                params[27] = scr.alpha;
            }
            if let Some(hi) = &glass.highlight {
                params[28..32].copy_from_slice(&hi.rect);
                params[7] = hi.amount;
                params[11] = hi.radius;
            }
            out.run(
                Kernel::new::<32>(include_bytes!(concat!(env!("OUT_DIR"), "/glass.spv")), 3),
                &[&ink, &pano_target, client],
                &params.map(f32::to_bits),
            )?;
            out.wait()?;
            quads.push(Quad {
                image: out.image().unwrap(),
                place: Placement::flat(glass.pose, glass.size),
                alpha: glass.alpha,
                order: ZOrder::Shell,
            });
            glass_tex_holder = Some(out);
        }

        let mut scene = make_scene(sky, &film_img, quads);
        if let Some(r) = parsed_room {
            let key = r.world as u8;
            let hall = match halls.entry(key) {
                std::collections::hash_map::Entry::Occupied(e) => e.get().clone(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(Arc::new(r.world.build(&gpu)?)).clone()
                }
            };
            scene.room = Some(hall);
        }

        let beams: Vec<Beam> = v
            .beams
            .iter()
            .map(|b| Beam {
                ray: b.ray,
                length: b.length,
            })
            .collect();
        let view = View {
            pose: v.pose,
            fov: v.fov,
        };
        draw(vp, &view, &scene, v.seconds, &[], &beams)?;
        let rgba = vp.texture.pixels()?;
        drop(glass_tex_holder);
        std::fs::write(out_dir.join(format!("{}.rgba", v.name)), &rgba)?;
    }
    Ok(())
}
