//! Exports room plans, optimized UV-packed meshes (`VRM3`) and Vulkan parity
//! reference renders for the browser client (`web/generated`, `web/parity`).
use super::*;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

/// Records one `Builder::grid` surface patch for UV packing and simplification.
pub(super) struct Patch {
    pub material: u8,
    pub cols: usize,
    pub rows: usize,
    pub base_vertex: u32,
}

#[derive(Serialize)]
struct SeatJson {
    row: char,
    number: u8,
    eye: Point,
    rest: Rest,
    shape: Vec<[f32; 2]>,
}

#[derive(Serialize)]
struct PlanJson {
    outline: Vec<[f32; 2]>,
    stage: Vec<[f32; 2]>,
    floors: Vec<[f32; 2]>,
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
            floors: plan.floors.clone(),
            seats: plan
                .seats
                .iter()
                .map(|s| SeatJson {
                    row: s.row,
                    number: s.number,
                    eye: s.eye,
                    rest: s.rest,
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

// --- VRM3 smooth lightmap (1024x1024) + LUT-accelerated procedural albedo ---
const GUTTER: u32 = 2;

fn atlas_dims(_world: World) -> (u32, u32) {
    (1024, 1024)
}

// Shader kinds matching web/src/render/mesh.ts.
const KIND_BAKED_SOLID: u8 = 0; // Cinema: Panel/Brass/Black/Piping/Fluting; Penthouse: Chalk/Leaf/Print
const KIND_BAKED_RIM: u8 = 1; // Cinema: Velvet, Leather
const KIND_CINEMA_DETAIL: u8 = 2; // Cinema: Carpet, Quilt, Plaster
const KIND_PENTHOUSE_METAL: u8 = 3; // Penthouse: Metal
const KIND_PENTHOUSE_GLOSS: u8 = 4; // Penthouse: Clay, Bronze
const KIND_PENTHOUSE_DECK_FLOOR: u8 = 5; // Penthouse: Teak deck floor top (uDeckTeak + uDeckAo)
const KIND_PENTHOUSE_TEAK_WOOD: u8 = 6; // Penthouse: Teak non-floor + Slats
const KIND_PENTHOUSE_OAK_FLOOR: u8 = 7; // Penthouse: Oak interior floor (uWalnutLut + boards + strip)
const KIND_PENTHOUSE_OAK: u8 = 8; // Penthouse: Oak walls/cabinets/furniture (uWalnutLut)
const KIND_PENTHOUSE_STONE: u8 = 9; // Penthouse: Stone (uMarbleField + uHashMain)
const KIND_PENTHOUSE_EXT_TEXTILE: u8 = 10; // Penthouse: exterior Linen, Jade
const KIND_PENTHOUSE_TEXTILE: u8 = 11; // Penthouse: interior Linen, Jade, Mist
const KIND_PENTHOUSE_WOOL: u8 = 12; // Penthouse: interior Wool rug
const KIND_PENTHOUSE_PAD: u8 = 13; // Penthouse: interior Pad headboard & sofa backs
const KIND_PENTHOUSE_BEDDING: u8 = 14; // Penthouse: interior Throw, Cuff, Pillow
const KIND_PENTHOUSE_PRINT: u8 = 15; // Penthouse: framed Print landscapes (exact albedo & spill)
const KIND_EMISSIVE_CINEMA: u8 = 16; // Cinema: Lamp, Cove
const KIND_CINEMA_LENS: u8 = 17; // Cinema: Lens, rear Black
const KIND_CINEMA_CURTAIN: u8 = 18; // Cinema: pleated Curtain (per-vertex Gouraud)
const KIND_PENTHOUSE_BEACON: u8 = 19; // Penthouse: Beacon
const KIND_PENTHOUSE_LED: u8 = 20; // Penthouse: Led
const KIND_PENTHOUSE_BEZEL: u8 = 21; // Penthouse: Bezel
const KIND_PENTHOUSE_TOWER: u8 = 22; // Penthouse: Tower
const KIND_PENTHOUSE_STREETS: u8 = 23; // Penthouse: Streets
const KIND_PENTHOUSE_DOME: u8 = 24; // Penthouse: SkyDome

// Zone tags for exact portal/side culling.
const ZONE_SHARED: u8 = 0;
const ZONE_OUTSIDE: u8 = 1;
const ZONE_LIVING: u8 = 2;
const ZONE_BEDROOM: u8 = 3;

// Depth layer tags:
// 0 = foreground props (depthWrite), 1 = building floors/walls/ceiling (depthWrite in penthouse),
// 2 = distant skyline & streets (drawn AFTER floors/walls so HiZ rejects behind deck!), 3 = sky.
const LAYER_FG: u8 = 0;
const LAYER_ENCLOSURE: u8 = 1;
const LAYER_OUTSIDE_FAR: u8 = 2;
const LAYER_SKY: u8 = 3;

fn uses_baked_atlas(kind: u8) -> bool {
    kind <= KIND_PENTHOUSE_PRINT
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dist3(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = sub3(a, b);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-8 {
        [v[0] / l, v[1] / l, v[2] / l]
    } else {
        [0., 1., 0.]
    }
}

fn screen_basis(angles: [f32; 3]) -> [[f32; 3]; 3] {
    let (sx, cx) = angles[0].sin_cos();
    let (sy, cy) = angles[1].sin_cos();
    let (sz, cz) = angles[2].sin_cos();
    let x = [cx, 0., sx];
    let y = [-sx * sy, cy, cx * sy];
    let z = crate::geom::cross(x, y);
    [
        [
            cz * x[0] + sz * y[0],
            cz * x[1] + sz * y[1],
            cz * x[2] + sz * y[2],
        ],
        [
            cz * y[0] - sz * x[0],
            cz * y[1] - sz * x[1],
            cz * y[2] - sz * x[2],
        ],
        z,
    ]
}

fn compute_film_uv(
    pos: [f32; 3],
    screen: Screen,
    basis: [[f32; 3]; 3],
    penthouse: bool,
) -> [f32; 2] {
    let d = sub3(pos, screen.center);
    let rel = [
        crate::geom::dot(d, basis[0]),
        crate::geom::dot(d, basis[1]),
        crate::geom::dot(d, basis[2]),
    ];
    let hw = screen.half[0];
    let hh = screen.half[1];
    let lx = (rel[0] / hw).clamp(-1., 1.);
    let ly = (rel[1] / hh).clamp(-1., 1.);
    let (scale, k, ux, uy) = if penthouse {
        (0.85, 0.056, 0.41, -0.39)
    } else {
        (0.83, 0.075, 0.36, -0.34)
    };
    let dx = scale * hw * lx - rel[0];
    let dy = scale * hh * ly - rel[1];
    let dz = -rel[2];
    let falloff = 1. / (1. + k * (dx * dx + dy * dy + dz * dz));
    let sf = falloff.sqrt();
    [
        (0.5 + ux * lx * sf).clamp(0., 1.),
        (0.5 + uy * ly * sf).clamp(0., 1.),
    ]
}

fn is_dead_face(world: World, mat: u8, min: [f32; 3], max: [f32; 3], avg_n: [f32; 3]) -> bool {
    if mat == Material::SkyDome as u8 {
        return false;
    }
    if !world.in_penthouse() {
        // Strictly outer shell of The Marquee facing outward.
        if min[0] >= 5.28 && avg_n[0] > 0.99 {
            return true;
        }
        if max[0] <= -5.28 && avg_n[0] < -0.99 {
            return true;
        }
        if max[2] <= -4.25 && avg_n[2] < -0.99 {
            return true;
        }
        if min[2] >= 6.34 && avg_n[2] > 0.99 {
            return true;
        }
        if max[1] <= -2.55 && avg_n[1] < -0.99 {
            return true;
        }
        if min[1] >= 3.33 && avg_n[1] > 0.99 {
            return true;
        }
        // Buried rear face of chair Quilt backrest (enclosed inside Leather shell).
        if mat == Material::Quilt as u8
            && avg_n[2] > 0.9
            && max[1] < 2.0
            && min[2] > -2.5
            && max[2] < 5.5
        {
            return true;
        }
        // Buried bottoms of floor-resting chair pedestals (flat blocks resting on floor).
        if mat == Material::Leather as u8
            && avg_n[1] < -0.99
            && max[1] < 0.7
            && min[2] > -2.5
            && max[2] < 5.5
            && (max[0] - min[0]) > 0.35
            && (max[0] - min[0]) < 0.55
            && (max[2] - min[2]) > 0.45
            && (max[2] - min[2]) < 0.60
        {
            return true;
        }
        return false;
    }
    // Underground bottoms of skyline towers & streets.
    if max[1] <= -104.5 && avg_n[1] < -0.99 {
        return true;
    }
    // Skyline towers, beacons and antennas (r >= 50 m): cull faces that point
    // strictly away from the penthouse footprint [-7..7, -5..11] or hidden caps.
    let mid_x = 0.5 * (min[0] + max[0]);
    let mid_z = 0.5 * (min[2] + max[2]);
    let r = mid_x.hypot(mid_z);
    if r >= 50.
        && (mat == Material::Tower as u8
            || mat == Material::Beacon as u8
            || mat == Material::Metal as u8)
    {
        let out_dot = (avg_n[0] * mid_x + avg_n[2] * mid_z) / r;
        if out_dot > 0.28 {
            return true;
        }
        if avg_n[1] < -0.95 && max[1] < 2.4 {
            return true;
        }
        if avg_n[1] > 0.95 && min[1] > 2.6 {
            return true;
        }
    }
    // Underside of building floor slabs & top of roof slab.
    let in_bldg_xz = min[0] >= -7.6 && max[0] <= 7.6 && min[2] >= -5.2 && max[2] <= 11.6;
    if in_bldg_xz && max[1] <= -1.18 && avg_n[1] < -0.99 {
        return true;
    }
    if in_bldg_xz && min[1] >= 2.88 && avg_n[1] > 0.99 {
        return true;
    }
    // Floor-resting undersides of furniture, rugs, planters and cabinets.
    if in_bldg_xz && max[1] <= -0.92 && avg_n[1] < -0.95 && mat != Material::Teak as u8 {
        return true;
    }
    // Outer back wall at z=11 and side exterior walls of the interior suites.
    if min[2] >= 11.08 && max[2] <= 11.2 && avg_n[2] > 0.99 {
        return true;
    }
    if min[2] >= 3.9 && max[2] <= 11.2 {
        if min[0] >= 7.08 && max[0] <= 7.2 && avg_n[0] > 0.99 {
            return true;
        }
        if max[0] <= -7.08 && min[0] >= -7.2 && avg_n[0] < -0.99 {
            return true;
        }
    }
    false
}

fn classify_patch(world: World, mat: u8, min: [f32; 3], max: [f32; 3]) -> (u8, u8, u8, u16) {
    let mid = [
        0.5 * (min[0] + max[0]),
        0.5 * (min[1] + max[1]),
        0.5 * (min[2] + max[2]),
    ];

    if !world.in_penthouse() {
        let kind = match mat {
            5 | 9 => KIND_EMISSIVE_CINEMA,         // Lamp, Cove
            6 => KIND_CINEMA_CURTAIN,              // Pleated curtains (constant-folded fold shader)
            12 => KIND_CINEMA_LENS,                // Lens
            8 if mid[2] > 5.8 => KIND_CINEMA_LENS, // Rear projection booth fascia with lens spill
            0 | 1 => KIND_BAKED_RIM,               // Velvet, Leather
            2 | 7 | 11 => KIND_CINEMA_DETAIL,      // Carpet, Plaster, Quilt
            _ => KIND_BAKED_SOLID,
        };
        // Only Cinema's outer room walls, ceiling and front masking never occlude each other.
        let layer = if (mat == Material::Panel as u8)
            || (mat == Material::Plaster as u8)
            || (mat == Material::Black as u8 && max[2] < -4.0)
            || (mat == Material::Carpet as u8 && max[1] < -2.3)
        {
            LAYER_ENCLOSURE
        } else {
            LAYER_FG
        };
        // Spatial cell for frustum culling (chairs by row/col blocks, walls/stage/ceiling).
        let cell: u16 = if mid[2] < -3.0 {
            100 // stage, masking, curtains
        } else if mid[1] > 2.65 {
            101 // ceiling & rose
        } else if mid[0] < -4.6 {
            102 // left wall & pilasters & sconces
        } else if mid[0] > 4.6 {
            103 // right wall & pilasters & sconces
        } else if mid[2] > 5.7 {
            104 // rear wall & projection booth
        } else {
            // Per-row (8 rows A..H) x 3 X-bands for strict front-to-back HiZ chair occlusion.
            let zb = ((mid[2] + 2.6) / 1.0).clamp(0., 7.) as u16;
            let xb = if mid[0] < -1.6 {
                0
            } else if mid[0] > 1.6 {
                2
            } else {
                1
            };
            zb * 3 + xb
        };
        return (kind, ZONE_SHARED, layer, cell);
    }

    // Penthouse materials (14..=37).
    let inside = mid[2] > 4.02;
    let kind = match mat {
        14 => KIND_PENTHOUSE_DOME,
        15 => KIND_PENTHOUSE_TOWER,
        16 => KIND_PENTHOUSE_BEACON,
        27 => KIND_PENTHOUSE_STREETS,
        23 => KIND_PENTHOUSE_LED,
        26 => KIND_PENTHOUSE_BEZEL,
        18 => KIND_PENTHOUSE_METAL,
        29 | 31 => KIND_PENTHOUSE_GLOSS,
        17 if max[1] < -0.98 && (max[0] - min[0]) > 4.0 => KIND_PENTHOUSE_DECK_FLOOR,
        17 | 25 => KIND_PENTHOUSE_TEAK_WOOD,
        24 if max[1] < -0.98 && (max[0] - min[0]) > 4.0 => KIND_PENTHOUSE_OAK_FLOOR,
        24 => KIND_PENTHOUSE_OAK,
        19 => KIND_PENTHOUSE_STONE,
        20 | 21 if !inside => KIND_PENTHOUSE_EXT_TEXTILE,
        30 => KIND_PENTHOUSE_WOOL,
        34 => KIND_PENTHOUSE_PAD,
        35..=37 => KIND_PENTHOUSE_BEDDING,
        32 => KIND_PENTHOUSE_PRINT,
        20 | 21 | 33 => KIND_PENTHOUSE_TEXTILE,
        _ => KIND_BAKED_SOLID, // Chalk, Leaf
    };

    let r_mid = mid[0].hypot(mid[2]);
    let zone = if mat == Material::SkyDome as u8 {
        ZONE_SHARED
    } else if r_mid >= 45. || max[2] <= 4.02 {
        ZONE_OUTSIDE
    } else if min[2] >= 3.92 && max[0] <= 2.12 {
        ZONE_LIVING
    } else if min[2] >= 3.92 && min[0] >= 1.88 {
        ZONE_BEDROOM
    } else {
        ZONE_SHARED
    };

    // Put outer boundary floors, ceilings and perimeter walls in LAYER_ENCLOSURE
    // (drawn after furniture/rugs/screen so HiZ rejects occluded oak/teak/chalk pixels),
    // and distant skyline/streets in LAYER_OUTSIDE_FAR (drawn AFTER building floors/walls!).
    let is_floor_enclosure = (mat == Material::Oak as u8 || mat == Material::Teak as u8)
        && max[1] < -0.98
        && (max[0] - min[0]) > 4.0;
    let is_outer_chalk = mat == Material::Chalk as u8
        && (min[1] > 2.30 || min[2] > 10.95 || max[0] < -6.95 || min[0] > 6.95);
    let is_roof_slats = mat == Material::Slats as u8 && min[1] > 2.40;
    let is_roof_stone = mat == Material::Stone as u8 && min[1] > 2.40;
    let is_far_outside = mat == Material::Streets as u8 || r_mid >= 45. || is_roof_stone;
    let layer = if mat == Material::SkyDome as u8 {
        LAYER_SKY
    } else if is_far_outside {
        LAYER_OUTSIDE_FAR
    } else if is_floor_enclosure || is_outer_chalk || is_roof_slats {
        LAYER_ENCLOSURE
    } else {
        LAYER_FG
    };

    let cell: u16 = match mat {
        14 => 0,
        27 => 1,
        15 | 16 => {
            // 8 compass octants x 2 radial rings (near vs far) for skyline culling & front-to-back.
            let ang = mid[0].atan2(-mid[2]) + std::f32::consts::PI;
            let oct = ((ang / std::f32::consts::TAU * 8.).floor() as u16).min(7);
            let r = mid[0].hypot(mid[2]);
            let ring = if r < 210. { 0 } else { 1 };
            10 + ring * 8 + oct
        }
        _ => match zone {
            ZONE_OUTSIDE => {
                let xb = if mid[0] < -2.2 {
                    0
                } else if mid[0] > 2.2 {
                    2
                } else {
                    1
                };
                30 + xb
            }
            ZONE_LIVING => {
                if mid[0] < -5.8 {
                    40 // media wall
                } else if mid[0] < -2.2 {
                    41 // sofa & coffee tables
                } else {
                    42 // kitchen & entry
                }
            }
            ZONE_BEDROOM => {
                if mid[2] >= 7.6 {
                    50 // bed, pillows, headboard
                } else {
                    51 // front console, drapes, plant
                }
            }
            _ => 60, // shared facade / glazing / divider
        },
    };
    (kind, zone, layer, cell)
}

fn detail_weight(
    mat: u8,
    _inside: bool,
    world: World,
    zone: u8,
    min: [f32; 3],
    max: [f32; 3],
) -> f32 {
    // Distant skyline antennas need minimal lightmap area (uniform ambient + rim).
    if world.in_penthouse() {
        let r = (0.5 * (min[0] + max[0])).hypot(0.5 * (min[2] + max[2]));
        if r >= 45. {
            return 1.0;
        }
    }
    // All patterned materials run procedural/LUT albedo at runtime, so the 1024x1024
    // lightmap holds smooth irradiance + contact shadows.
    let base = match mat {
        17 if max[1] < -0.95 => 95., // Deck teak floor (contact shadows + curb glow)
        24 if max[1] < -0.95 => 95., // Interior oak floor (contact shadows)
        30 => 90.,                   // Wool rug (furniture contact shadows)
        2 | 3 | 6 | 13 => 80.,       // Cinema carpet, sconce walls, fluting
        28 => 58.,                   // Penthouse chalk walls & ceiling (coves, sconces, pendants)
        17 | 19 | 20 | 21 | 24 | 25 | 32..=37 => 48.,
        0 | 1 | 11 => 38., // Cinema chairs (velvet, leather, quilt)
        7 => 34.,          // Cinema plaster ceiling
        8 => 10.,          // Cinema black masking
        _ => 22.,          // Metal, brass, piping, clay, bronze, leaf
    };
    if !world.in_penthouse() {
        return base;
    }
    let home_zone = match world {
        World::Deck => ZONE_OUTSIDE,
        World::Living => ZONE_LIVING,
        World::Bedroom => ZONE_BEDROOM,
        World::Cinema => ZONE_SHARED,
    };
    if zone == home_zone {
        base * 3.0
    } else if zone == ZONE_SHARED {
        base * 1.0
    } else {
        base * 0.38
    }
}

fn nearest_seat_dist(world: World, min: [f32; 3], max: [f32; 3]) -> f32 {
    let mut best = f32::INFINITY;
    for seat in &world.plan().seats {
        let p = [
            seat.eye[0].clamp(min[0], max[0]),
            seat.eye[1].clamp(min[1], max[1]),
            seat.eye[2].clamp(min[2], max[2]),
        ];
        best = best.min(dist3(seat.eye, p));
    }
    best.max(0.45)
}

struct PreparedPatch {
    material: u8,
    kind: u8,
    zone: u8,
    layer: u8,
    cell: u16,
    double_sided: bool,
    cols: usize,
    rows: usize,
    /// Sampled grid vertices of size `(cols + 1) * (rows + 1)`.
    grid: Vec<Vertex>,
    /// Planar XZ cap projection `[cx, cz, radius]` for round `drum()` tops.
    planar_cap: Option<[f32; 3]>,
    min: [f32; 3],
    max: [f32; 3],
    /// Desired unscaled atlas dimensions in pixels (0 if not baked).
    want_w: f32,
    want_h: f32,
    min_px: u32,
    /// Assigned pixel rect in atlas `[x, y, w, h]`.
    rect: [u32; 4],
}

fn sample_indices(
    n: usize,
    mat: u8,
    min: [f32; 3],
    max: [f32; 3],
    is_cols: bool,
    cols: usize,
    rows: usize,
) -> Vec<usize> {
    if n == 17 {
        // rounded_mesh::<8> (Bedroom bedding) — 4 segs per 45-deg bevel (<0.4 mm chord error).
        if mat == Material::Mist as u8 && (max[1] - min[1]) < 0.03 {
            return vec![0, 4, 8, 9, 13, 17];
        }
        return vec![0, 2, 4, 6, 8, 9, 11, 13, 15, 17];
    }
    if n == 13 {
        // rounded_mesh::<6> (Living sofa cushions).
        return vec![0, 2, 4, 6, 7, 9, 11, 13];
    }
    // Cinema top valance: height j is strictly linear (x, z, normal, ao independent of j).
    // Brass hems are 2.3 cm tall (exact 1 row); Curtain swag uses 3 rows to hit cove peak.
    if !is_cols && cols == 90 && n == 6 {
        if mat == Material::Brass as u8 {
            return vec![0, 6];
        }
        if mat == Material::Curtain as u8 {
            return vec![0, 2, 4, 6];
        }
    }
    // Cinema chair sewn piping [36, 1] -> 18 smooth segments.
    if mat == Material::Piping as u8 && is_cols && n == 36 {
        return (0..=36).step_by(2).collect();
    }
    // Cinema ceiling rose [144, 1] -> 72 smooth segments (5-deg steps).
    if is_cols && rows == 1 && n == 144 {
        return (0..=144).step_by(2).collect();
    }
    (0..=n).collect()
}

/// Shelf-packs rectangles with `GUTTER` padding into `atlas_w x atlas_h`.
fn try_pack(patches: &mut [PreparedPatch], scale: f32, atlas_w: u32, atlas_h: u32) -> bool {
    let mut order: Vec<(usize, u32, u32)> = patches
        .iter()
        .enumerate()
        .filter(|(_, p)| uses_baked_atlas(p.kind))
        .map(|(i, p)| {
            let max_dim: f32 = 384.;
            let pw = (p.want_w * scale).round().clamp(p.min_px as f32, max_dim) as u32;
            let ph = (p.want_h * scale).round().clamp(p.min_px as f32, max_dim) as u32;
            (i, pw, ph)
        })
        .collect();
    // Sort by height descending for tight shelf packing.
    order.sort_by(|a, b| b.2.cmp(&a.2).then(b.1.cmp(&a.1)));

    let mut x = GUTTER;
    let mut y = GUTTER;
    let mut shelf_h = 0u32;
    for (idx, pw, ph) in order {
        if x + pw + GUTTER > atlas_w {
            x = GUTTER;
            y += shelf_h + GUTTER;
            shelf_h = 0;
        }
        if y + ph + GUTTER > atlas_h {
            return false;
        }
        patches[idx].rect = [x, y, pw, ph];
        x += pw + GUTTER;
        shelf_h = shelf_h.max(ph);
    }
    true
}

fn quant_snorm16(v: f32) -> i16 {
    (v.clamp(-1., 1.) * 32767.).round() as i16
}

fn quant_unorm16(v: f32) -> u16 {
    (v.clamp(0., 1.) * 65535.).round() as u16
}

struct PackedVertex {
    pos: [f32; 3],
    norm_aux: [i16; 4], // nx, ny, nz snorm16; aux = ao/2 (or seed/2 for Tower) as snorm16
    atlas_uv: [u16; 2],
    film_uv: [u16; 2],
    meta: [u8; 4], // [material, inside_flag, 0, 0]
}

struct ClusterMeta {
    index_offset: u32,
    index_count: u32,
    kind: u8,
    zone: u8,
    layer: u8,
    flags: u8,
    aabb: [f32; 6],
}

fn encode_vrm2(world: World, mesh: &Builder) -> (Vec<u8>, usize, usize, usize, f32) {
    let screen = world.screen();
    let basis = screen_basis(screen.angles);
    let penthouse = world.in_penthouse();

    let mut patches: Vec<PreparedPatch> = Vec::with_capacity(mesh.patches.len());
    for p in &mesh.patches {
        let stride = p.cols + 1;
        let v_at = |i: usize, j: usize| mesh.vertices[p.base_vertex as usize + j * stride + i];

        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        let mut sum_n = [0f32; 3];
        let mut flat = true;
        let n0 = norm3([v_at(0, 0)[3], v_at(0, 0)[4], v_at(0, 0)[5]]);
        for j in 0..=p.rows {
            for i in 0..=p.cols {
                let v = v_at(i, j);
                for a in 0..3 {
                    min[a] = min[a].min(v[a]);
                    max[a] = max[a].max(v[a]);
                    sum_n[a] += v[a + 3];
                }
                let nv = norm3([v[3], v[4], v[5]]);
                if crate::geom::dot(n0, nv) < 0.999 {
                    flat = false;
                }
            }
        }
        let avg_n = norm3(sum_n);
        if is_dead_face(world, p.material, min, max, avg_n) {
            continue;
        }

        // Measure physical arc lengths along cols (i) and rows (j).
        let mut wm = 0f32;
        let mid_j = p.rows / 2;
        for i in 0..p.cols {
            let a = v_at(i, mid_j);
            let b = v_at(i + 1, mid_j);
            wm += dist3([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
        }
        let mut hm = 0f32;
        let mid_i = p.cols / 2;
        for j in 0..p.rows {
            let a = v_at(mid_i, j);
            let b = v_at(mid_i, j + 1);
            hm += dist3([a[0], a[1], a[2]], [b[0], b[1], b[2]]);
        }
        wm = wm.max(0.01);
        hm = hm.max(0.01);

        let (kind, zone, layer, cell) = classify_patch(world, p.material, min, max);
        let inside = 0.5 * (min[2] + max[2]) > 4.02;

        // Split `drum()` [32, 3] into a full-32-segment side cylinder (j=0..=1) and
        // a planar-UV top cap disc (j=2..=3) so round tables & planters keep exact
        // circular silhouettes, flat upward normals, and uniform lightmap density.
        if p.cols == 32 && p.rows == 3 {
            let center = v_at(0, 3);
            let rim = v_at(0, 2);
            let cx = center[0];
            let cz = center[2];
            let r = (rim[0] - cx).hypot(rim[2] - cz).max(0.005);
            let h = (v_at(0, 1)[1] - v_at(0, 0)[1]).abs().max(0.005);
            // A drum has no bottom and veron culls nothing, so from below one
            // sees into it. Eyes rest at about 0 and seldom get under this.
            let seen_into = v_at(0, 0)[1] > -0.3;

            // Side cylinder (j = 0..=1)
            let mut side_grid = Vec::with_capacity(33 * 2);
            for j in 0..=1 {
                for i in 0..=32 {
                    side_grid.push(v_at(i, j));
                }
            }
            let (sw, sh, smpx) = if uses_baked_atlas(kind) {
                let d = nearest_seat_dist(world, min, max);
                let w = detail_weight(p.material, inside, world, zone, min, max);
                let ppm = w / d.powf(0.75);
                let mpx = if w < 5. { 2 } else { 4 };
                (
                    (std::f32::consts::TAU * r * ppm).max(mpx as f32),
                    (h * ppm).max(mpx as f32),
                    mpx,
                )
            } else {
                (0., 0., 0)
            };
            patches.push(PreparedPatch {
                material: p.material,
                kind,
                zone,
                layer,
                cell,
                double_sided: seen_into,
                cols: 32,
                rows: 1,
                grid: side_grid,
                planar_cap: None,
                min,
                max,
                want_w: sw,
                want_h: sh,
                min_px: smpx,
                rect: [0; 4],
            });

            // Top cap disc (j = 2..=3) with planar XZ UV inside a square chart.
            let mut cap_grid = Vec::with_capacity(33 * 2);
            for j in 2..=3 {
                for i in 0..=32 {
                    cap_grid.push(v_at(i, j));
                }
            }
            let cap_y = center[1];
            let cap_min = [cx - r, cap_y, cz - r];
            let cap_max = [cx + r, cap_y, cz + r];
            let (cw, ch, cmpx) = if uses_baked_atlas(kind) {
                let d = nearest_seat_dist(world, cap_min, cap_max);
                let w = detail_weight(p.material, inside, world, zone, cap_min, cap_max);
                let ppm = w / d.powf(0.75);
                let mpx = if w < 5. { 2 } else { 6 };
                let dim = (2. * r * ppm).max(mpx as f32);
                (dim, dim, mpx)
            } else {
                (0., 0., 0)
            };
            patches.push(PreparedPatch {
                material: p.material,
                kind,
                zone,
                layer,
                cell,
                double_sided: seen_into,
                cols: 32,
                rows: 1,
                grid: cap_grid,
                planar_cap: Some([cx, cz, r]),
                min: cap_min,
                max: cap_max,
                want_w: cw,
                want_h: ch,
                min_px: cmpx,
                rect: [0; 4],
            });
            continue;
        }

        // Subdivide large flat baked quads near the screen so vertex filmUv stays accurate.
        let near_scr = dist3(
            [
                screen.center[0].clamp(min[0], max[0]),
                screen.center[1].clamp(min[1], max[1]),
                screen.center[2].clamp(min[2], max[2]),
            ],
            screen.center,
        );
        let (grid, cols, rows) = if flat
            && p.cols == 1
            && p.rows == 1
            && uses_baked_atlas(kind)
            && near_scr < 11.0
            && (wm > 1.8 || hm > 1.8)
        {
            let sc = (wm / 1.9).ceil().clamp(1., 6.) as usize;
            let sr = (hm / 1.9).ceil().clamp(1., 6.) as usize;
            let v00 = v_at(0, 0);
            let v10 = v_at(1, 0);
            let v01 = v_at(0, 1);
            let v11 = v_at(1, 1);
            let mut g = Vec::with_capacity((sc + 1) * (sr + 1));
            for j in 0..=sr {
                let fy = j as f32 / sr as f32;
                for i in 0..=sc {
                    let fx = i as f32 / sc as f32;
                    let mut out = [0f32; 8];
                    for k in 0..8 {
                        let top = v00[k] + (v10[k] - v00[k]) * fx;
                        let bot = v01[k] + (v11[k] - v01[k]) * fx;
                        out[k] = top + (bot - top) * fy;
                    }
                    g.push(out);
                }
            }
            (g, sc, sr)
        } else {
            let cs = sample_indices(p.cols, p.material, min, max, true, p.cols, p.rows);
            let rs = sample_indices(p.rows, p.material, min, max, false, p.cols, p.rows);
            let mut g = Vec::with_capacity(cs.len() * rs.len());
            for &j in &rs {
                for &i in &cs {
                    g.push(v_at(i, j));
                }
            }
            (g, cs.len() - 1, rs.len() - 1)
        };

        // From the seats at the sides one sees the back of a curtain's folds.
        let double_sided = p.material == Material::Leaf as u8
            || kind == KIND_CINEMA_CURTAIN
            || (p.material == Material::Mist as u8 && min[2] < 4.5 && max[2] > 4.1);

        let (want_w, want_h, min_px) = if uses_baked_atlas(kind) {
            let d = nearest_seat_dist(world, min, max);
            let w = detail_weight(p.material, inside, world, zone, min, max);
            let ppm = w / d.powf(0.75);
            let mpx = if p.material == Material::Mist as u8 && p.cols == 48 {
                24
            } else if w < 5. {
                2
            } else {
                4
            };
            ((wm * ppm).max(mpx as f32), (hm * ppm).max(mpx as f32), mpx)
        } else {
            (0., 0., 0)
        };

        patches.push(PreparedPatch {
            material: p.material,
            kind,
            zone,
            layer,
            cell,
            double_sided,
            cols,
            rows,
            grid,
            planar_cap: None,
            min,
            max,
            want_w,
            want_h,
            min_px,
            rect: [0; 4],
        });
    }

    let (atlas_w, atlas_h) = atlas_dims(world);

    // Binary search optimal scale factor so all baked charts fit in atlas_w x atlas_h.
    let mut lo = 0.05f32;
    let mut hi = 4.0f32;
    while !try_pack(&mut patches, lo, atlas_w, atlas_h) {
        lo *= 0.5;
        assert!(lo > 1e-4, "atlas overflow for {world:?}");
    }
    for _ in 0..14 {
        let mid = 0.5 * (lo + hi);
        if try_pack(&mut patches, mid, atlas_w, atlas_h) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    assert!(
        try_pack(&mut patches, lo, atlas_w, atlas_h),
        "final pack failed"
    );

    // Compute atlas fill ratio.
    let used_area: u64 = patches
        .iter()
        .filter(|p| uses_baked_atlas(p.kind))
        .map(|p| u64::from(p.rect[2]) * u64::from(p.rect[3]))
        .sum();
    let fill_pct = used_area as f32 * 100. / (atlas_w as f32 * atlas_h as f32);

    // Group patches into clusters keyed by (layer, kind, zone, cell).
    let mut groups: BTreeMap<(u8, u8, u8, u16), Vec<usize>> = BTreeMap::new();
    for (idx, p) in patches.iter().enumerate() {
        groups
            .entry((p.layer, p.kind, p.zone, p.cell))
            .or_default()
            .push(idx);
    }

    let mut vertices: Vec<PackedVertex> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut clusters: Vec<ClusterMeta> = Vec::new();

    for ((layer, kind, zone, _cell), mut patch_ids) in groups {
        // Sort skyline towers strictly front-to-back by radial distance so nearer
        // towers write depth first and HiZ rejects occluded distant towers.
        if kind == KIND_PENTHOUSE_TOWER {
            patch_ids.sort_by(|&a, &b| {
                let pa = &patches[a];
                let pb = &patches[b];
                let ra = (0.5 * (pa.min[0] + pa.max[0])).hypot(0.5 * (pa.min[2] + pa.max[2]));
                let rb = (0.5 * (pb.min[0] + pb.max[0])).hypot(0.5 * (pb.min[2] + pb.max[2]));
                ra.total_cmp(&rb)
            });
        }
        let index_offset = indices.len() as u32;
        let mut aabb = [
            f32::INFINITY,
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];

        for pid in patch_ids {
            let p = &patches[pid];
            for a in 0..3 {
                aabb[a] = aabb[a].min(p.min[a]);
                aabb[a + 3] = aabb[a + 3].max(p.max[a]);
            }
            let base = vertices.len() as u32;
            let stride = (p.cols + 1) as u32;
            let [rx, ry, rw, rh] = p.rect;
            let u0 = if rw > 0 {
                (rx as f32 + 0.5) / atlas_w as f32
            } else {
                0.
            };
            let u1 = if rw > 0 {
                ((rx + rw) as f32 - 0.5) / atlas_w as f32
            } else {
                0.
            };
            let v0 = if rh > 0 {
                (ry as f32 + 0.5) / atlas_h as f32
            } else {
                0.
            };
            let v1 = if rh > 0 {
                ((ry + rh) as f32 - 0.5) / atlas_h as f32
            } else {
                0.
            };

            for j in 0..=p.rows {
                let fy_grid = j as f32 / p.rows as f32;
                for i in 0..=p.cols {
                    let fx_grid = i as f32 / p.cols as f32;
                    let v = p.grid[j * (p.cols + 1) + i];
                    let pos = [v[0], v[1], v[2]];
                    let (fx, fy) = if let Some([cx, cz, r]) = p.planar_cap {
                        (
                            0.5 + 0.5 * ((pos[0] - cx) / r).clamp(-1., 1.),
                            0.5 + 0.5 * ((pos[2] - cz) / r).clamp(-1., 1.),
                        )
                    } else {
                        (fx_grid, fy_grid)
                    };
                    let au = u0 + (u1 - u0) * fx;
                    let av = v0 + (v1 - v0) * fy;
                    let n = norm3([v[3], v[4], v[5]]);
                    let film_uv = compute_film_uv(pos, screen, basis, penthouse);
                    // Pack ao (0..2) into snorm16 as val * 0.5; for Tower, encode exact
                    // 32-bit fixed-point `seed` in unused `atlas_uv` so window hashes match Vulkan bit-for-bit.
                    let aux = (v[7] * 0.5).clamp(-1., 1.);
                    let packed_atlas_uv = if p.kind == KIND_PENTHOUSE_TOWER {
                        let s_u32 = (v[7].clamp(0., 1.) * 4_294_967_295.0).round() as u32;
                        [(s_u32 >> 16) as u16, (s_u32 & 0xFFFF) as u16]
                    } else {
                        [quant_unorm16(au), quant_unorm16(av)]
                    };
                    let inside_flag = u8::from(pos[2] > 4.02);
                    vertices.push(PackedVertex {
                        pos,
                        norm_aux: [
                            quant_snorm16(n[0]),
                            quant_snorm16(n[1]),
                            quant_snorm16(n[2]),
                            quant_snorm16(aux),
                        ],
                        atlas_uv: packed_atlas_uv,
                        film_uv: [quant_unorm16(film_uv[0]), quant_unorm16(film_uv[1])],
                        meta: [p.material, inside_flag, 0, 0],
                    });
                }
            }

            // Emit triangles with guaranteed CCW outward winding (inward for SkyDome).
            let mut emit_tri = |a: u32, b: u32, c: u32| {
                let pa = vertices[a as usize].pos;
                let pb = vertices[b as usize].pos;
                let pc = vertices[c as usize].pos;
                let g = crate::geom::cross(sub3(pb, pa), sub3(pc, pa));
                let area2 = crate::geom::dot(g, g);
                if area2 < 1e-16 {
                    return;
                }
                let flip = if p.material == Material::SkyDome as u8 {
                    // SkyDome faces inward toward origin.
                    let center = [
                        (pa[0] + pb[0] + pc[0]) / 3.,
                        (pa[1] + pb[1] + pc[1]) / 3.,
                        (pa[2] + pb[2] + pc[2]) / 3.,
                    ];
                    crate::geom::dot(g, center) > 0.
                } else {
                    let na = vertices[a as usize].norm_aux;
                    let nb = vertices[b as usize].norm_aux;
                    let nc = vertices[c as usize].norm_aux;
                    let avg = [
                        (na[0] as f32 + nb[0] as f32 + nc[0] as f32),
                        (na[1] as f32 + nb[1] as f32 + nc[1] as f32),
                        (na[2] as f32 + nb[2] as f32 + nc[2] as f32),
                    ];
                    crate::geom::dot(g, avg) < 0.
                };
                if flip {
                    indices.extend([a, c, b]);
                } else {
                    indices.extend([a, b, c]);
                }
                if p.double_sided {
                    if flip {
                        indices.extend([a, b, c]);
                    } else {
                        indices.extend([a, c, b]);
                    }
                }
            };

            for j in 0..p.rows {
                for i in 0..p.cols {
                    let k = base + j as u32 * stride + i as u32;
                    emit_tri(k, k + 1, k + stride);
                    emit_tri(k + stride, k + 1, k + stride + 1);
                }
            }
        }

        let index_count = indices.len() as u32 - index_offset;
        if index_count > 0 {
            clusters.push(ClusterMeta {
                index_offset,
                index_count,
                kind,
                zone,
                layer,
                flags: u8::from(uses_baked_atlas(kind)),
                aabb,
            });
        }
    }

    let use_u16 = vertices.len() <= u16::MAX as usize;
    let flags: u32 = u32::from(use_u16);
    let idx_bytes = if use_u16 {
        indices.len() * 2
    } else {
        indices.len() * 4
    };
    let v_count = vertices.len();
    let mat_padded = (v_count + 3) & !3;
    // VRM3: Header (32B) + clusters (36B each) + SoA vertex streams (29B/vert + pad) + indices.
    let mut out =
        Vec::with_capacity(32 + clusters.len() * 36 + v_count * 28 + mat_padded + idx_bytes);
    out.extend_from_slice(b"VRM3");
    out.extend_from_slice(&(v_count as u32).to_le_bytes());
    out.extend_from_slice(&(indices.len() as u32).to_le_bytes());
    out.extend_from_slice(&(clusters.len() as u32).to_le_bytes());
    out.extend_from_slice(&atlas_w.to_le_bytes());
    out.extend_from_slice(&atlas_h.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());

    for c in &clusters {
        out.extend_from_slice(&c.index_offset.to_le_bytes());
        out.extend_from_slice(&c.index_count.to_le_bytes());
        out.extend_from_slice(&[c.kind, c.zone, c.layer, c.flags]);
        for f in c.aabb {
            out.extend_from_slice(&f.to_le_bytes());
        }
    }
    // Structure-of-Arrays vertex streams (gzip/brotli compresses SoA ~3x tighter than AoS).
    for axis in 0..3 {
        for v in &vertices {
            out.extend_from_slice(&v.pos[axis].to_le_bytes());
        }
    }
    for comp in 0..4 {
        for v in &vertices {
            out.extend_from_slice(&v.norm_aux[comp].to_le_bytes());
        }
    }
    for comp in 0..2 {
        for v in &vertices {
            out.extend_from_slice(&v.atlas_uv[comp].to_le_bytes());
        }
    }
    for comp in 0..2 {
        for v in &vertices {
            out.extend_from_slice(&v.film_uv[comp].to_le_bytes());
        }
    }
    for v in &vertices {
        out.push(v.meta[0]);
    }
    out.resize(out.len() + (mat_padded - v_count), 0);
    if use_u16 {
        for &i in &indices {
            out.extend_from_slice(&(i as u16).to_le_bytes());
        }
    } else {
        for &i in &indices {
            out.extend_from_slice(&i.to_le_bytes());
        }
    }
    (
        out,
        vertices.len(),
        indices.len() / 3,
        clusters.len(),
        fill_pct,
    )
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
        let (bytes, vc, tris, clusters, fill) = encode_vrm2(world, &mesh);
        eprintln!(
            "{world:?}: {vc} verts (was {}), {tris} tris (was {}), {clusters} clusters, atlas fill {fill:.1}%, {} bytes raw",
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

// --- Vulkan Parity Reference Renderer ---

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
