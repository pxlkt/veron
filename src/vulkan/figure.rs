//! What people wear on the graphics card. A model's vertices are there once;
//! each frame brings its bones, and the vertices its face has moved.
use super::*;
use crate::avatar::{
    folder::{Look, Style},
    model::{BONES, Corner, Model, Rest},
};
use crate::geom::Matrix;

/// A picture with every smaller size of it, so that it is calm from afar.
pub struct Skin(pub(super) Image);
impl Skin {
    /// RGBA, `size` pixels.
    pub fn new(g: &Arc<Gpu>, rgba: Vec<u8>, size: [u32; 2]) -> Result<Arc<Self>> {
        let whole = size[0] as usize * size[1] as usize * 4;
        anyhow::ensure!(whole > 0 && rgba.len() == whole, "invalid skin size");
        let levels = size[0].max(size[1]).ilog2() + 1;
        let usage = Kind {
            levels,
            ..Kind::of(Usage::TRANSFER_DST | Usage::SAMPLED)
        };
        let image = Image::new(g, size, FORMAT, usage)?;
        let mut regions = vec![];
        let (mut bytes, mut last, mut at) = (rgba, 0, size);
        for level in 0..levels {
            if level > 0 {
                let (small, to) = halved(&bytes[last..], at);
                last = bytes.len();
                bytes.extend(small);
                at = to
            }
            regions.push(
                vk::BufferImageCopy::default()
                    .buffer_offset(last as u64)
                    .image_subresource(layers().mip_level(level))
                    .image_extent(vk::Extent3D {
                        width: at[0],
                        height: at[1],
                        depth: 1,
                    }),
            )
        }
        let source = vk::BufferUsageFlags::TRANSFER_SRC;
        let store = HostBuffer::new(g, bytes.len() as u64, source, Default::default())?;
        store.write(&bytes)?;
        let d = &g.device;
        unsafe {
            let cmd = guard(g.command_buffer()?, |cmd| {
                d.free_command_buffers(g.work().pool, &[cmd])
            });
            let fence = d.create_fence(&vk::FenceCreateInfo::default(), None)?;
            let fence = guard(fence, |f| d.destroy_fence(f, None));
            // The pool and the queue are everyone's, and this may be any thread.
            let work = g.work();
            let once = vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT;
            d.begin_command_buffer(*cmd, &vk::CommandBufferBeginInfo::default().flags(once))?;
            let turn = |from: State, to: State, stages: [Stage; 2]| {
                let barrier = vk::ImageMemoryBarrier::default()
                    .old_layout(from.0)
                    .new_layout(to.0)
                    .src_access_mask(from.1)
                    .dst_access_mask(to.1)
                    .src_queue_family_index(IGN)
                    .dst_queue_family_index(IGN)
                    .image(image.image)
                    .subresource_range(range().level_count(levels));
                let [a, b] = stages;
                d.cmd_pipeline_barrier(*cmd, a, b, Default::default(), &[], &[], &[barrier])
            };
            let copy = (Layout::TRANSFER_DST_OPTIMAL, Access::TRANSFER_WRITE, IGN);
            let before = (Layout::UNDEFINED, Access::empty(), IGN);
            turn(before, copy, [Stage::TOP_OF_PIPE, Stage::TRANSFER]);
            d.cmd_copy_buffer_to_image(*cmd, store.buffer, image.image, copy.0, &regions);
            turn(copy, READ, [Stage::TRANSFER, Stage::FRAGMENT_SHADER]);
            d.end_command_buffer(*cmd)?;
            let cmds = [*cmd];
            let submit = [vk::SubmitInfo::default().command_buffers(&cmds)];
            d.queue_submit(work.queue, &submit, *fence)?;
            drop(work);
            d.wait_for_fences(&[*fence], true, u64::MAX)?;
        }
        Ok(Arc::new(Self(image)))
    }
    pub fn plain(g: &Arc<Gpu>) -> Result<Arc<Self>> {
        Self::new(g, vec![255; 4], [1, 1])
    }
}
/// Half as large, each pixel the middle of four.
fn halved(rgba: &[u8], [w, h]: [u32; 2]) -> (Vec<u8>, [u32; 2]) {
    let to = [(w / 2).max(1), (h / 2).max(1)];
    let pixel = |x: u32, y: u32, k: usize| {
        let i = (y.min(h - 1) * w + x.min(w - 1)) as usize * 4 + k;
        u32::from(rgba[i])
    };
    let mut out = Vec::with_capacity(to[0] as usize * to[1] as usize * 4);
    for y in 0..to[1] {
        for x in 0..to[0] {
            let (x, y) = (x * 2, y * 2);
            out.extend((0..4).map(|k| {
                let sum = pixel(x, y, k) + pixel(x + 1, y, k) + pixel(x, y + 1, k);
                ((sum + pixel(x + 1, y + 1, k) + 2) / 4) as u8
            }))
        }
    }
    (out, to)
}
fn bytes<T: Copy>(of: &[T]) -> &[u8] {
    // Only for arrays of plain numbers without gaps.
    unsafe { std::slice::from_raw_parts(of.as_ptr().cast(), size_of_val(of)) }
}
fn stored(g: &Arc<Gpu>, bytes: &[u8], usage: vk::BufferUsageFlags) -> Result<HostBuffer> {
    // Where the card reaches it quickly, if the CPU can write there.
    let near = vk::MemoryPropertyFlags::DEVICE_LOCAL;
    let buffer = HostBuffer::new(g, bytes.len() as u64, usage, near)?;
    buffer.write(bytes)?;
    Ok(buffer)
}
/// A model's meshes, in the order of its parts.
pub struct Shape {
    parts: Vec<Mesh>,
}
struct Mesh {
    corners: Arc<HostBuffer>,
    rest: HostBuffer,
    indices: HostBuffer,
    count: u32,
    /// How many of those are what is above the waist, which come first.
    near: u32,
}
impl Shape {
    /// `left` has a part's indices where some of it is left out, and `near` says
    /// which bones are above the waist.
    pub fn new(
        g: &Arc<Gpu>,
        model: &Model,
        left: &[Option<Vec<u32>>],
        near: &[bool],
    ) -> Result<Arc<Self>> {
        let vertices = vk::BufferUsageFlags::VERTEX_BUFFER;
        let parts = model.parts.iter().zip(left).map(|(p, left)| {
            let indices = left.as_ref().unwrap_or(&p.indices);
            let with = |&i: &u32| {
                let Rest { bones, weights, .. } = p.rest[i as usize];
                let most = (0..4).max_by_key(|&k| weights[k]).unwrap_or(0);
                near.get(bones[most] as usize).is_some_and(|near| *near)
            };
            let (mut held, others): (Vec<_>, Vec<_>) =
                (indices.as_chunks::<3>().0.iter()).partition(|corners| corners.iter().all(with));
            let first = held.len() * 3;
            held.extend(others);
            // A buffer holds something, even when nothing is drawn of it.
            if held.is_empty() {
                held.push([0; 3])
            }
            Ok(Mesh {
                corners: Arc::new(stored(g, bytes(&p.corners), vertices)?),
                rest: stored(g, bytes(&p.rest), vertices)?,
                indices: stored(g, bytes(&held), vk::BufferUsageFlags::INDEX_BUFFER)?,
                count: indices.len() as u32,
                near: first as u32,
            })
        });
        let parts = parts.collect::<Result<_>>()?;
        Ok(Arc::new(Self { parts }))
    }
}
/// One model somebody wears, and what of it moves.
pub struct Wear {
    model: Arc<Model>,
    shape: Arc<Shape>,
    skins: Vec<(Arc<Skin>, Look)>,
    /// By part, what the morphs made of its corners.
    corners: Vec<Arc<HostBuffer>>,
    morphs: Vec<f32>,
    pool: Vec<Arc<HostBuffer>>,
}
/// What there is to draw of it in one frame.
pub struct Worn {
    shape: Arc<Shape>,
    skins: Vec<(Arc<Skin>, Look)>,
    corners: Vec<Arc<HostBuffer>>,
    bones: Arc<HostBuffer>,
}
impl Wear {
    /// `skins` are its parts' own, in their order.
    pub fn new(model: Arc<Model>, shape: Arc<Shape>, skins: Vec<(Arc<Skin>, Look)>) -> Self {
        Self {
            corners: shape.parts.iter().map(|p| p.corners.clone()).collect(),
            morphs: vec![0.; model.morphs.len()],
            pool: vec![],
            model,
            shape,
            skins,
        }
    }
    /// A buffer that no frame still draws from, or a new one.
    fn spare(&mut self, len: usize, usage: vk::BufferUsageFlags) -> Result<Arc<HostBuffer>> {
        let free = |b: &Arc<HostBuffer>| b.len == len && Arc::strong_count(b) == 1;
        if let Some(b) = self.pool.iter().find(|b| free(b)) {
            return Ok(b.clone());
        }
        let near = vk::MemoryPropertyFlags::DEVICE_LOCAL;
        let g = &self.skins[0].0.0.gpu;
        let made = Arc::new(HostBuffer::new(g, len as u64, usage, near)?);
        self.pool.push(made.clone());
        Ok(made)
    }
    /// As it is with these bones and this much of each morph.
    pub fn frame(&mut self, bones: &[Matrix], morphs: &[f32]) -> Result<Arc<Worn>> {
        let model = self.model.clone();
        let changed: Vec<_> = (0..morphs.len())
            .filter(|&i| morphs[i] != self.morphs[i])
            .collect();
        for (p, part) in model.parts.iter().enumerate() {
            if changed.iter().all(|&m| part.moved[m].is_empty()) {
                continue;
            }
            let mut corners = part.corners.clone();
            for (moved, &by) in part.moved.iter().zip(morphs).filter(|v| *v.1 != 0.) {
                for (i, off) in moved {
                    let corner: &mut Corner = &mut corners[*i as usize];
                    for k in 0..6 {
                        corner[k] += off[k] * by
                    }
                }
            }
            let bytes = bytes(&corners);
            let buffer = self.spare(bytes.len(), vk::BufferUsageFlags::VERTEX_BUFFER)?;
            buffer.write(bytes)?;
            self.corners[p] = buffer
        }
        self.morphs.copy_from_slice(morphs);
        anyhow::ensure!(bones.len() <= BONES, "too many bones");
        let buffer = self.spare(BONES * 48, vk::BufferUsageFlags::UNIFORM_BUFFER)?;
        buffer.write(bytes(bones))?;
        Ok(Arc::new(Worn {
            shape: self.shape.clone(),
            skins: self.skins.clone(),
            corners: self.corners.clone(),
            bones: buffer,
        }))
    }
}
/// A model someone wears as one view sees it. As in `Draw`, from where they
/// stand.
pub struct Figure {
    pub worn: Arc<Worn>,
    pub clip: [[f32; 4]; 4],
    pub view: [[f32; 3]; 3],
    pub shade: f32,
    /// Only what of them is above the waist.
    pub near: bool,
}
/// Position and normal, then what never changes.
pub(super) const STRIDES: [usize; 2] = [size_of::<Corner>(), size_of::<Rest>()];
pub(super) struct Painter<'a> {
    pub gpu: &'a Gpu,
    pub cmd: vk::CommandBuffer,
    pub layout: vk::PipelineLayout,
    pub sampler: vk::Sampler,
    /// For what is solid, and for what is see-through.
    pub pipelines: [vk::Pipeline; 2],
}
impl Painter<'_> {
    /// Everything solid, then what shows it through.
    pub unsafe fn paint(&self, figures: &[Figure], stages: vk::ShaderStageFlags) -> Result<()> {
        let Self { cmd, layout, .. } = *self;
        let d = &self.gpu.device;
        for (clear, pipeline) in self.pipelines.into_iter().enumerate() {
            let mut bound = false;
            for f in figures {
                let w = &f.worn;
                for ((mesh, corners), (skin, look)) in
                    w.shape.parts.iter().zip(&w.corners).zip(&w.skins)
                {
                    let count = if f.near { mesh.near } else { mesh.count };
                    if (look.solid < 1.) != (clear == 1) || look.solid <= 0. || count == 0 {
                        continue;
                    }
                    let mut words = f.clip.as_flattened().to_vec();
                    let style = match look.look {
                        Style::Plain => 0.,
                        Style::Toon => 1.,
                        Style::Glow => 2.,
                        Style::Fuzzy => 3.,
                        Style::Shiny => 4.,
                    };
                    let extra = [
                        style,
                        (look.holes as u8 + 2 * look.thin as u8) as f32,
                        f.shade,
                    ];
                    for (row, extra) in f.view.iter().zip(extra) {
                        words.extend(row);
                        words.push(extra)
                    }
                    words.extend(look.color);
                    words.push(look.solid);
                    let image = [vk::DescriptorImageInfo::default()
                        .image_view(skin.0.view)
                        .image_layout(READ.0)
                        .sampler(self.sampler)];
                    let bones = [vk::DescriptorBufferInfo::default()
                        .buffer(w.bones.buffer)
                        .range(vk::WHOLE_SIZE)];
                    unsafe {
                        if !std::mem::replace(&mut bound, true) {
                            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline)
                        }
                        self.gpu.push.cmd_push_descriptor_set(
                            cmd,
                            vk::PipelineBindPoint::GRAPHICS,
                            layout,
                            0,
                            &[
                                vk::WriteDescriptorSet::default()
                                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                                    .image_info(&image),
                                vk::WriteDescriptorSet::default()
                                    .dst_binding(raster::BONES)
                                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                                    .buffer_info(&bones),
                            ],
                        );
                        d.cmd_push_constants(cmd, layout, stages, 0, bytes(&words));
                        let buffers = [corners.buffer, mesh.rest.buffer];
                        d.cmd_bind_vertex_buffers(cmd, 0, &buffers, &[0, 0]);
                        let wide = vk::IndexType::UINT32;
                        d.cmd_bind_index_buffer(cmd, mesh.indices.buffer, 0, wide);
                        d.cmd_draw_indexed(cmd, count, 1, 0, 0, 0)
                    }
                }
            }
        }
        Ok(())
    }
}
