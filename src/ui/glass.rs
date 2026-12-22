use super::*;
use crate::vulkan::Kernel;
pub struct Backdrop<'a> {
    pub sky: &'a Texture,
    pub windows: BTreeMap<Id, &'a Texture>,
    pub generation: u64,
}
impl Backdrop<'_> {
    fn nearest(&self, r: &Registry, spec: &Spec) -> Option<Id> {
        let eye = r.desktop.layout.center;
        let direction = |m: Matrix| {
            let v: [f32; 3] = std::array::from_fn(|i| m[i][3] - eye[i]);
            let len = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(0.001);
            v.map(|x| x / len)
        };
        let ray = direction(spec.pose);
        self.windows
            .keys()
            .filter(|&&id| r.windows[&id].visible())
            .max_by(|a, b| {
                let score = |id: &Id| {
                    direction(r.windows[id].transform)
                        .iter()
                        .zip(ray)
                        .map(|(x, y)| x * y)
                        .sum::<f32>()
                };
                score(a).total_cmp(&score(b))
            })
            .copied()
    }
    pub fn paint(
        &self,
        r: &Registry,
        spec: &Spec,
        surface: &mut Surface,
        g: &Arc<Gpu>,
        dirty: bool,
    ) -> Result<()> {
        let size = surface.texture.size;
        if surface.ink.as_ref().is_none_or(|v| v.size != size) {
            surface.ink = Some(Texture::new(g, size)?)
        }
        let ink = surface.ink.as_mut().unwrap();
        if dirty {
            if !ink.ready()? {
                return Ok(());
            }
            (spec.draw)(ink, self.sky)?;
        }
        let d = &r.desktop;
        // The panorama stands on the ground, so glass looks from its frame.
        let frame = d.layout.ground();
        let mut params = [0f32; 32];
        let mut pose = |offset: usize, m: Matrix, [w, h]: [f32; 2]| {
            let m = Pose(m).within(frame);
            for i in 0..3 {
                params[offset + i] = m[i][3];
                params[offset + 4 + i] = m[i][0] * w;
                params[offset + 8 + i] = m[i][1] * h;
            }
        };
        pose(0, spec.pose, spec.size);
        let mut source = self.sky;
        if let Some(id) = self.nearest(r, spec) {
            let w = &r.windows[&id];
            source = self.windows[&id];
            let width = w.width_m();
            let height = width * source.size[1] as f32 / source.size[0] as f32;
            pose(12, w.picture_pose(), [1. / width, 1. / height]);
            params[24..27].copy_from_slice(&Pose(Pose(w.transform).within(frame)).axis(2));
            params[27] = w.opacity * d.shell.veil();
        }
        if let Material::Glass(Some(lit)) = spec.material {
            params[28..32].copy_from_slice(&lit.rect);
            params[7] = lit.amount;
            params[11] = lit.radius
        }
        surface.texture.run(
            Kernel::new::<32>(include_bytes!(concat!(env!("OUT_DIR"), "/glass.spv")), 3),
            &[ink, self.sky, source],
            &params.map(f32::to_bits),
        )?;
        surface.material = spec.material;
        surface.revision = spec.revision.clone();
        surface.background = Some((self.generation, spec.pose));
        Ok(())
    }
}
