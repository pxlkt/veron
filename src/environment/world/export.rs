//! Exports room plans, screens and meshes for the browser client (`web/generated`).
use super::*;
use anyhow::Result;
use serde::Serialize;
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
