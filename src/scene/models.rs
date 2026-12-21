//! The controllers as SteamVR models them, so a Quest controller looks like
//! one, with the parts that move under the fingers.
use super::Prop;
use crate::{
    geom::Pose,
    vr::scene::{Controller, SceneApp},
    vulkan::{Gpu, Mesh},
};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

/// Skins are shrunk to this many pixels a side: without mip levels a larger
/// one would shimmer on a hand-sized model.
const SKIN: u32 = 512;
/// A controller's model name is asked for again this often.
const REFRESH: Duration = Duration::from_secs(2);

/// One device's model: whole, or the shapes of its components.
struct Rig {
    model: String,
    /// Component and shape names. Empty for a model in one piece.
    parts: Vec<(String, String)>,
    asked: Instant,
}
#[derive(Default)]
pub struct Models {
    /// By shape name. `None` could not be loaded.
    meshes: HashMap<String, Option<Arc<Mesh>>>,
    rigs: HashMap<u32, Rig>,
}
/// Average `rgba` down by a whole factor until it fits `limit` a side.
fn shrink(rgba: &[u8], [w, h]: [u32; 2], limit: u32) -> (Vec<u8>, [u32; 2]) {
    let f = w.max(h).div_ceil(limit).max(1);
    let size = [(w / f).max(1), (h / f).max(1)];
    if f == 1 || w < f || h < f {
        return (rgba.to_vec(), [w, h]);
    }
    let mut out = Vec::with_capacity((size[0] * size[1] * 4) as usize);
    for y in 0..size[1] {
        for x in 0..size[0] {
            for channel in 0..4 {
                let sum: u32 = (0..f * f)
                    .map(|i| {
                        let at = ((y * f + i / f) * w + x * f + i % f) * 4 + channel;
                        rgba[at as usize] as u32
                    })
                    .sum();
                out.push((sum / (f * f)) as u8)
            }
        }
    }
    (out, size)
}
impl Models {
    fn mesh(&mut self, vr: &SceneApp, g: &Arc<Gpu>, shape: &str) -> Option<Arc<Mesh>> {
        if let Some(known) = self.meshes.get(shape) {
            return known.clone();
        }
        let made = match vr.load(shape) {
            // Still loading. Ask again next frame.
            Ok(None) => return None,
            Ok(Some(model)) => {
                let (skin, size) = shrink(&model.skin, model.size, SKIN);
                Mesh::new(g, &model.vertices, &model.indices, &skin, size)
            }
            Err(e) => Err(e),
        };
        let mesh = made
            .map_err(|e| eprintln!("scene: render model {shape}: {e:#}"))
            .ok();
        self.meshes.insert(shape.into(), mesh.clone());
        mesh
    }
    /// The tracked controllers, as props to draw this frame.
    pub fn props(&mut self, vr: &SceneApp, g: &Arc<Gpu>, controllers: &[Controller]) -> Vec<Prop> {
        self.rigs
            .retain(|device, _| controllers.iter().any(|c| c.device == *device));
        let mut props = vec![];
        for c in controllers {
            if self
                .rigs
                .get(&c.device)
                .is_none_or(|rig| rig.asked.elapsed() >= REFRESH)
            {
                let Some(model) = vr.model_name(c.device) else {
                    continue;
                };
                let old = self.rigs.remove(&c.device).filter(|rig| rig.model == model);
                let parts = match old {
                    Some(rig) => rig.parts,
                    None => vr
                        .components(&model)
                        .map_err(|e| eprintln!("scene: components of {model}: {e:#}"))
                        .unwrap_or_default(),
                };
                let asked = Instant::now();
                self.rigs.insert(
                    c.device,
                    Rig {
                        model,
                        parts,
                        asked,
                    },
                );
            }
            let rig = &self.rigs[&c.device];
            let (model, parts) = (rig.model.clone(), rig.parts.clone());
            if parts.is_empty()
                && let Some(mesh) = self.mesh(vr, g, &model)
            {
                props.push(Prop { mesh, pose: c.pose })
            }
            for (component, shape) in parts {
                // A hidden component, such as a scroll wheel, has no pose.
                if let Some(local) = vr.component_pose(&model, &component, c.device)
                    && let Some(mesh) = self.mesh(vr, g, &shape)
                {
                    props.push(Prop {
                        mesh,
                        pose: Pose(c.pose).then(local),
                    })
                }
            }
        }
        props
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skins_shrink_by_averaging() {
        // 4×2, left half white and right half black, to 2×1.
        let mut rgba = vec![0; 4 * 2 * 4];
        for y in 0..2 {
            rgba[y * 16..y * 16 + 8].fill(255)
        }
        assert_eq!(
            shrink(&rgba, [4, 2], 2),
            (vec![255, 255, 255, 255, 0, 0, 0, 0], [2, 1])
        );
        assert_eq!(shrink(&rgba, [4, 2], 4), (rgba.clone(), [4, 2]));
        assert_eq!(shrink(&[9, 9, 9, 9], [1, 1], 512).1, [1, 1]);
    }
}
