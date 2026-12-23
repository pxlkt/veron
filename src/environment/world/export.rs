//! Exports room plans, the mesh of Stillwater and Vulkan parity reference renders for the browser client (`web/generated`, `web/parity`).
use super::*;
use crate::lobby::voice::acoustics;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WorldJson {
    name: &'static str,
    has_daylight: bool,
    plan: &'static Plan,
    /// What can be taken along in it, whose meshes are in items.bin.
    items: &'static [Item],
    /// What a world that is a file has in place of code of its own: how many of
    /// its parts have a picture all round, and how each sounds.
    #[serde(skip_serializing_if = "Option::is_none")]
    own: Option<OwnJson>,
    /// What each part is heard to do by itself.
    ambience: Vec<Option<&'static str>>,
}
#[derive(Serialize)]
struct OwnJson {
    tiles: usize,
    sounds: Vec<&'static str>,
}
/// By name, in the order that theater's panel has them.
struct Worlds;
impl Serialize for Worlds {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_map(World::ALL.iter().map(|w| {
            let world = WorldJson {
                name: w.name(),
                has_daylight: w.has_daylight(),
                plan: w.plan(),
                items: w.items(),
                own: w.file().map(|f| OwnJson {
                    tiles: f.light.hearts.len(),
                    sounds: f.sounds.iter().map(|s| s.name).collect(),
                }),
                ambience: (0..w.plan().parts.len())
                    .map(|p| acoustics::of(acoustics::named(*w, p)?)?.ambience)
                    .collect(),
            };
            (format!("{w:?}"), world)
        }))
    }
}

/// The lake is drawn by the same shaders there as here. Its mesh is packed as
/// those of the other rooms are: positions, normals, materials with their
/// shade, and triangles in the order they are drawn in: what is near, what
/// burns, the water, what is beyond it, and the flames over all that.
fn encode_plain(mesh: &Builder) -> (Vec<u8>, [usize; 5]) {
    let pass = |triangle: &[u32; 3]| match mesh.vertices[triangle[0] as usize][6] as u8 {
        m if m == Flame as u8 => 1,
        m if m == Fire as u8 => 4,
        m if m == Water as u8 => 2,
        m if m == SkyDome as u8 => 3,
        _ => 0,
    };
    let mut passes: [Vec<[u32; 1]>; 5] = Default::default();
    for triangle in mesh.indices.as_chunks::<3>().0 {
        passes[pass(triangle)].extend(triangle.map(|i| [i]))
    }
    let mut out = b"VRP3".to_vec();
    out.extend((mesh.vertices.len() as u32).to_le_bytes());
    for part in &passes {
        out.extend((part.len() as u32).to_le_bytes())
    }
    let places: Vec<[i32; 3]> = (mesh.vertices.iter())
        .map(|v| [0, 1, 2].map(|k| (v[k] * 4096.).round() as i32))
        .collect();
    let normals: Vec<[i16; 4]> = (mesh.vertices.iter())
        .map(|v| {
            let long = (v[3] * v[3] + v[4] * v[4] + v[5] * v[5]).sqrt();
            let short = |x: f32| (x / long * 32767.).round() as i16;
            [short(v[3]), short(v[4]), short(v[5]), 0]
        })
        .collect();
    let looks: Vec<[u8; 4]> = (mesh.vertices.iter())
        .map(|v| [v[6] as u8, (v[7].clamp(0., 1.) * 255.).round() as u8, 0, 0])
        .collect();
    bake::each(&mut out, &places, 4);
    bake::each(&mut out, &normals, 2);
    bake::each(&mut out, &looks, 1);
    bake::each(&mut out, &passes.concat(), 4);
    (out, passes.map(|p| p.len() / 3))
}

/// What can be taken along in every world, one after another: how many corners
/// and indices each has, then its places, normals, colors and triangles.
fn encode_items() -> Vec<u8> {
    let mut out = b"VRI1".to_vec();
    for world in World::ALL {
        for item in world.items() {
            let (corners, indices) = world.file().unwrap().mesh(&item.thing);
            out.extend((corners.len() as u32).to_le_bytes());
            out.extend((indices.len() as u32).to_le_bytes());
            let places: Vec<_> = (corners.iter())
                .map(|c| c.0.map(|v| (v * 4096.).round() as i32))
                .collect();
            let normals: Vec<_> = (corners.iter())
                .map(|c| {
                    let long = crate::geom::dot(c.1, c.1).sqrt();
                    let [x, y, z] = c.1.map(|v| (v / long * 32767.).round() as i16);
                    [x, y, z, 0]
                })
                .collect();
            let colors: Vec<_> = (corners.iter())
                .map(|c| {
                    let [r, g, b] = file::color(c.2);
                    [r, g, b, 255]
                })
                .collect();
            let indices: Vec<_> = indices.iter().map(|&i| [i]).collect();
            bake::each(&mut out, &places, 4);
            bake::each(&mut out, &normals, 2);
            bake::each(&mut out, &colors, 1);
            bake::each(&mut out, &indices, 4)
        }
    }
    out
}

#[test]
#[ignore = "exports room plans and meshes for the web client"]
fn export_web_rooms() -> Result<()> {
    let json = serde_json::to_string_pretty(&Worlds)?;
    let dir = std::env::var_os("VERON_WEB_EXPORT_DIR");
    if let Some(dir) = &dir {
        let dir = Path::new(dir);
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join("worlds.json"), format!("{json}\n"))?;
    }
    let mesh = World::Lake.mesh();
    let (bytes, passes) = encode_plain(&mesh);
    eprintln!("{passes:?} triangles, {} bytes", bytes.len());
    if let Some(dir) = &dir {
        std::fs::write(Path::new(dir).join("lake.bin"), &bytes)?;
        std::fs::write(Path::new(dir).join("items.bin"), encode_items())?
    }
    Ok(())
}

// --- Vulkan Parity Reference Renderer ---

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParityRoom {
    world: World,
    part: usize,
    time: f32,
    amount: f32,
    frame: Matrix,
    blink: f32,
    drained: f32,
    #[serde(default)]
    tide: f32,
    /// Someone jumped into the pool there: x, z and how many seconds ago.
    #[serde(default)]
    plunge: Option<[f32; 3]>,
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
    #[serde(default)]
    word: bool,
}

/// Something of the room's that someone has on.
#[derive(Deserialize)]
struct ParityProp {
    item: usize,
    pose: Matrix,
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
    #[serde(default)]
    worn: Vec<ParityProp>,
    glass: Option<ParityGlass>,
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
        environment::{Film, Hall, Lighting, Room, Sky},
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
        return Ok(());
    };

    let views: Vec<ParityView> = serde_json::from_str(&std::fs::read_to_string(&spec_path)?)?;
    let out_dir = Path::new(&out_dir);
    std::fs::create_dir_all(out_dir)?;

    let gpu = Gpu::new()?;
    let base_film = super::tests::frame()?;
    let mut halls: HashMap<u8, Hall> = HashMap::new();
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
        let film = (screens.get(&v.film_divisor)).map_or(&black_film, |s| &s.1);

        let parsed_room = v.room.as_ref().map(|r| Room {
            world: r.world,
            part: r.part,
            time: r.time,
            amount: r.amount,
            frame: r.frame,
            blink: r.blink,
            drained: r.drained,
            tide: r.tide,
        });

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
                order: if glass.word {
                    ZOrder::Word
                } else {
                    ZOrder::Shell
                },
            });
            glass_tex_holder = Some(out);
        }

        let mut scene = make_scene(sky, &film_img, quads);
        if let Some(r) = parsed_room {
            let hall = match halls.entry(r.world as u8) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(Hall::small(&gpu, r.world)?)
                }
            };
            let pool = r.world.plan().ground.pool.as_ref();
            let told = v.room.as_ref().unwrap();
            if let Some(pool) = pool {
                hall.stir(&match told.plunge {
                    Some([x, z, ago]) => splash::tests::plunge([x, z], r.tide, ago),
                    None => splash::Splash::new(pool),
                })?
            }
            scene.room = Some(hall.whole(&sky, film, screen_tex, false)?);
            let prop = |p: &ParityProp| {
                let mesh = r.world.item(&gpu, &r.world.items()[p.item])?;
                Ok(crate::scene::Prop { mesh, pose: p.pose })
            };
            scene.worn = v.worn.iter().map(prop).collect::<Result<_>>()?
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
