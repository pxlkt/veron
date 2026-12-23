//! Drawing a view of the world into a texture, antialiased and with depth:
//! the environment along each pixel's ray, triangle meshes, then sheets
//! (rectangles with a picture, flat or bent). Compute kernels cover
//! everything flat; this is for what an eye sees.
//!
//! Depth is reversed: 1 at the eye, falling to 0 infinitely far away, in
//! 32-bit floats, which keeps sheets a millimeter apart distinct at any
//! distance.
use super::*;
use crate::environment::World;

const SAMPLES: vk::SampleCountFlags = vk::SampleCountFlags::TYPE_4;
const DEPTH: vk::Format = vk::Format::D32_SFLOAT;
/// Both stages read one block of push constants, up to Vulkan's guaranteed size.
const CONSTANTS: u32 = 128;
const STAGES: vk::ShaderStageFlags = vk::ShaderStageFlags::from_raw(
    vk::ShaderStageFlags::VERTEX.as_raw() | vk::ShaderStageFlags::FRAGMENT.as_raw(),
);
/// Position, normal and texture coordinate, as SteamVR's render models come.
pub type Vertex = [f32; 8];

/// One render pass and its pipelines, made once per device.
pub(super) struct Pipelines {
    pass: vk::RenderPass,
    set: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    sky: vk::Pipeline,
    iris: vk::Pipeline,
    model: vk::Pipeline,
    /// People, in what is solid and in what is see-through.
    figure: [vk::Pipeline; 2],
    skins: vk::Sampler,
    /// One for each world, in their order.
    worlds: [vk::Pipeline; WORLDS],
    /// The cabin at the lake, which is lit as a room is.
    cabin: vk::Pipeline,
    /// How far away the lake's mesh is, before any of it is lit.
    depth: vk::Pipeline,
    /// The same for a room, whichever it is.
    hollow: vk::Pipeline,
    /// The flames there, over all of it.
    fire: vk::Pipeline,
    /// The water of a pool in each world, where one has any.
    water: [vk::Pipeline; WORLDS],
    /// And the drops that whoever splashes there throws up.
    drops: [vk::Pipeline; WORLDS],
    /// Sheets that only glow, and ones that hide what is behind them.
    sheet: [vk::Pipeline; 2],
    real: vk::Pipeline,
    resolve: vk::Pipeline,
    /// Sheets over what has been resolved.
    word: vk::Pipeline,
}
/// What a pipeline draws.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// One triangle behind everything.
    Sky,
    /// The real world behind everything, which takes alpha away as `Real` does.
    Iris,
    /// A `Vertex` mesh, opaque.
    Mesh,
    /// What people wear. `clear` is see-through.
    Figure { clear: bool },
    /// The lake, which is a `Vertex` mesh too.
    Lake,
    /// The same for its depth alone.
    Depth,
    /// What of that is see-through.
    Fire,
    /// The water of a pool in this world, a `Vertex` mesh.
    Water(i32),
    /// Drops of it, which are in a picture alone.
    Drops(i32),
    /// Where any room is.
    Hollow,
    /// A room of its own kind, with the vertices of `Geometry::room`.
    Room(i32),
    /// A strip the vertex shader lays out, blended over what is there.
    /// `solid` ones leave their depth behind.
    Sheet { solid: bool },
    /// A solid sheet that is the real world: it takes alpha away, which
    /// tells it from every other green.
    Real,
    /// The samples of each pixel, made one.
    Resolve,
    /// A sheet over that, which nothing hides.
    Word,
}
/// Pictures of its own that a world may have besides the film.
const VIEWS: usize = 8;
/// Where figure.vert has someone's bones, after those.
pub(super) const BONES: u32 = 2 + VIEWS as u32;
const WORLDS: usize = World::ALL.len();
/// The one that is drawn by shaders of its own, with a cabin that is a room.
const LAKE: usize = World::Lake as usize;
/// A picture that a world is drawn with.
#[derive(Clone)]
pub struct View {
    image: Arc<Image>,
    /// Whether it goes on beyond its edges, and is seen at any size.
    repeated: bool,
}
impl View {
    pub fn new(image: Arc<Image>) -> Self {
        Self {
            image,
            repeated: false,
        }
    }
    pub fn repeated(image: Arc<Image>) -> Self {
        Self {
            image,
            repeated: true,
        }
    }
}
/// Vertices in a sheet's strip: sheet.vert's segments, two a column.
const STRIP: u32 = 66;
impl Pipelines {
    pub(super) fn destroy(self, d: &Device) {
        unsafe {
            let Self {
                sky,
                iris,
                model,
                worlds,
                cabin,
                depth,
                hollow,
                fire,
                water,
                drops,
                real,
                resolve,
                word,
                sheet: [glow, solid],
                figure: [worn, clear],
                ..
            } = self;
            let others = [
                sky, iris, model, cabin, depth, hollow, fire, real, resolve, glow, solid, worn,
                clear, word,
            ];
            for p in others.into_iter().chain(worlds).chain(water).chain(drops) {
                d.destroy_pipeline(p, None)
            }
            d.destroy_sampler(self.skins, None);
            d.destroy_pipeline_layout(self.layout, None);
            d.destroy_descriptor_set_layout(self.set, None);
            d.destroy_render_pass(self.pass, None);
        }
    }
    fn new(d: &Device) -> Result<Self> {
        unsafe {
            let attachment = |format, samples, load, store, last| {
                vk::AttachmentDescription::default()
                    .format(format)
                    .samples(samples)
                    .load_op(load)
                    .store_op(store)
                    .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                    .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                    .final_layout(last)
            };
            use vk::{AttachmentLoadOp as Load, AttachmentStoreOp as Store};
            // Drawn multisampled, then resolved into the texture by
            // resolve.frag, which a recording leaves ready to hand to
            // SteamVR or read back.
            let attachments = [
                attachment(
                    FORMAT,
                    SAMPLES,
                    Load::CLEAR,
                    Store::DONT_CARE,
                    Layout::COLOR_ATTACHMENT_OPTIMAL,
                ),
                attachment(
                    DEPTH,
                    SAMPLES,
                    Load::CLEAR,
                    Store::DONT_CARE,
                    Layout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL,
                ),
                attachment(
                    FORMAT,
                    vk::SampleCountFlags::TYPE_1,
                    Load::DONT_CARE,
                    Store::STORE,
                    TRANSFER.0,
                ),
            ];
            let reference = |attachment, layout| {
                vk::AttachmentReference::default()
                    .attachment(attachment)
                    .layout(layout)
            };
            let color = [reference(0, Layout::COLOR_ATTACHMENT_OPTIMAL)];
            let depth = reference(1, Layout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
            let drawn = [reference(0, READ.0)];
            let resolved = [reference(2, Layout::COLOR_ATTACHMENT_OPTIMAL)];
            let subpasses = [
                vk::SubpassDescription::default()
                    .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
                    .color_attachments(&color)
                    .depth_stencil_attachment(&depth),
                vk::SubpassDescription::default()
                    .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
                    .input_attachments(&drawn)
                    .color_attachments(&resolved),
            ];
            let drawing = Stage::COLOR_ATTACHMENT_OUTPUT | Stage::EARLY_FRAGMENT_TESTS;
            let output = Stage::COLOR_ATTACHMENT_OUTPUT;
            let dependencies = [
                vk::SubpassDependency::default()
                    .src_subpass(vk::SUBPASS_EXTERNAL)
                    .src_stage_mask(drawing)
                    .dst_stage_mask(drawing)
                    .dst_access_mask(
                        Access::COLOR_ATTACHMENT_WRITE | Access::DEPTH_STENCIL_ATTACHMENT_WRITE,
                    ),
                vk::SubpassDependency::default()
                    .src_subpass(vk::SUBPASS_EXTERNAL)
                    .dst_subpass(1)
                    .src_stage_mask(output)
                    .dst_stage_mask(output)
                    .dst_access_mask(Access::COLOR_ATTACHMENT_WRITE),
                vk::SubpassDependency::default()
                    .dst_subpass(1)
                    .src_stage_mask(output)
                    .dst_stage_mask(Stage::FRAGMENT_SHADER)
                    .src_access_mask(Access::COLOR_ATTACHMENT_WRITE)
                    .dst_access_mask(Access::INPUT_ATTACHMENT_READ)
                    .dependency_flags(vk::DependencyFlags::BY_REGION),
            ];
            let pass = d.create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(&subpasses)
                    .dependencies(&dependencies),
                None,
            )?;
            let pass = guard(pass, |v| d.destroy_render_pass(v, None));
            // One picture: the film behind the sky, or a mesh's skin. Then
            // the samples to resolve, a world's own, and someone's bones.
            let (vertex, fragment) = (vk::ShaderStageFlags::VERTEX, vk::ShaderStageFlags::FRAGMENT);
            let picture = (vk::DescriptorType::COMBINED_IMAGE_SAMPLER, fragment);
            let mut bindings = [picture; 3 + VIEWS];
            bindings[1].0 = vk::DescriptorType::INPUT_ATTACHMENT;
            // What is plain is looked up at its corners: room.vert.
            // So is what stirs a pool.
            for looked in [5, 6, 9] {
                bindings[looked].1 |= vertex
            }
            bindings[BONES as usize] = (vk::DescriptorType::UNIFORM_BUFFER, vertex);
            let mut binding = 0..;
            let bindings = bindings.map(|(kind, stage)| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(binding.next().unwrap())
                    .descriptor_count(1)
                    .descriptor_type(kind)
                    .stage_flags(stage)
            });
            let set = d.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default()
                    .flags(vk::DescriptorSetLayoutCreateFlags::PUSH_DESCRIPTOR_KHR)
                    .bindings(&bindings),
                None,
            )?;
            let set = guard(set, |v| d.destroy_descriptor_set_layout(v, None));
            let layout = d.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&[*set])
                    .push_constant_ranges(&[vk::PushConstantRange::default()
                        .stage_flags(STAGES)
                        .size(CONSTANTS)]),
                None,
            )?;
            let layout = guard(layout, |v| d.destroy_pipeline_layout(v, None));
            let made = std::cell::RefCell::new(vec![]);
            let made = guard(made, |all| {
                for p in all.into_inner() {
                    d.destroy_pipeline(p, None)
                }
            });
            let pipeline = |vertex: &[u8], fragment: &[u8], shape| -> Result<vk::Pipeline> {
                let p = Self::pipeline(d, *pass, *layout, vertex, fragment, shape)?;
                made.borrow_mut().push(p);
                Ok(p)
            };
            macro_rules! spv {
                ($name:literal) => {
                    include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".spv"))
                };
            }
            let sky = pipeline(spv!("eye.vert"), spv!("eye.frag"), Shape::Sky)?;
            let iris = pipeline(spv!("eye.vert"), spv!("iris.frag"), Shape::Iris)?;
            let mut worlds = [vk::Pipeline::null(); WORLDS];
            for (i, p) in worlds.iter_mut().enumerate() {
                *p = if i != LAKE {
                    pipeline(spv!("room.vert"), spv!("room.frag"), Shape::Room(i as i32))?
                } else {
                    pipeline(spv!("lake.vert"), spv!("lake.frag"), Shape::Lake)?
                }
            }
            let cabin = Shape::Room(LAKE as i32);
            let cabin = pipeline(spv!("room.vert"), spv!("room.frag"), cabin)?;
            let depth = pipeline(spv!("lake.vert"), spv!("lake.frag"), Shape::Depth)?;
            let hollow = pipeline(spv!("room.vert"), spv!("room.frag"), Shape::Hollow)?;
            let fire = pipeline(spv!("lake.vert"), spv!("fire.frag"), Shape::Fire)?;
            let mut water = [vk::Pipeline::null(); WORLDS];
            let mut drops = water;
            for (i, world) in World::ALL.into_iter().enumerate() {
                if world.plan().ground.pool.is_some() {
                    let shape = Shape::Water(i as i32);
                    water[i] = pipeline(spv!("water.vert"), spv!("water.frag"), shape)?;
                    let shape = Shape::Drops(i as i32);
                    drops[i] = pipeline(spv!("drops.vert"), spv!("drops.frag"), shape)?
                }
            }
            let model = pipeline(spv!("model.vert"), spv!("model.frag"), Shape::Mesh)?;
            let [worn, clear] = [false, true].map(|clear| {
                pipeline(
                    spv!("figure.vert"),
                    spv!("figure.frag"),
                    Shape::Figure { clear },
                )
            });
            let figure = [worn?, clear?];
            let sheet = [false, true].map(|solid| {
                pipeline(
                    spv!("sheet.vert"),
                    spv!("sheet.frag"),
                    Shape::Sheet { solid },
                )
            });
            let [glow, solid] = sheet;
            let sheet = [glow?, solid?];
            let real = pipeline(spv!("sheet.vert"), spv!("sheet.frag"), Shape::Real)?;
            let resolve = pipeline(spv!("eye.vert"), spv!("resolve.frag"), Shape::Resolve)?;
            let word = pipeline(spv!("sheet.vert"), spv!("sheet.frag"), Shape::Word)?;
            let skins = d.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                    .max_lod(vk::LOD_CLAMP_NONE),
                None,
            )?;
            ScopeGuard::into_inner(made);
            Ok(Self {
                figure,
                skins,
                sky,
                iris,
                model,
                worlds,
                cabin,
                depth,
                hollow,
                fire,
                water,
                drops,
                sheet,
                real,
                resolve,
                word,
                layout: ScopeGuard::into_inner(layout),
                set: ScopeGuard::into_inner(set),
                pass: ScopeGuard::into_inner(pass),
            })
        }
    }
    unsafe fn pipeline(
        d: &Device,
        pass: vk::RenderPass,
        layout: vk::PipelineLayout,
        vertex: &[u8],
        fragment: &[u8],
        shape: Shape,
    ) -> Result<vk::Pipeline> {
        unsafe {
            let module = |bytes: &[u8]| -> Result<_> {
                let code = ash::util::read_spv(&mut std::io::Cursor::new(bytes))?;
                let module = d.create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&code),
                    None,
                )?;
                Ok(guard(module, |v| d.destroy_shader_module(v, None)))
            };
            let (vertex, fragment) = (module(vertex)?, module(fragment)?);
            let stage = |stage, module| {
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(stage)
                    .module(module)
                    .name(c"main")
            };
            let which = match shape {
                Shape::Room(i) | Shape::Water(i) | Shape::Drops(i) => i,
                _ => 0,
            }
            .to_ne_bytes();
            let entry = [vk::SpecializationMapEntry::default().size(which.len())];
            let which = vk::SpecializationInfo::default()
                .map_entries(&entry)
                .data(&which);
            let mut stages = [
                stage(vk::ShaderStageFlags::VERTEX, *vertex),
                stage(vk::ShaderStageFlags::FRAGMENT, *fragment),
            ];
            let room = matches!(shape, Shape::Room(_) | Shape::Hollow);
            if matches!(shape, Shape::Room(_) | Shape::Water(_) | Shape::Drops(_)) {
                stages = stages.map(|s| s.specialization_info(&which))
            }
            let stride = if room {
                ROOM_VERTEX
            } else {
                size_of::<Vertex>()
            };
            let buffer = |binding, stride: usize| {
                vk::VertexInputBindingDescription::default()
                    .binding(binding)
                    .stride(stride as u32)
            };
            let buffers = [buffer(0, stride)];
            let attribute = |location, format, offset| {
                vk::VertexInputAttributeDescription::default()
                    .location(location)
                    .format(format)
                    .offset(offset)
            };
            let attributes = if room {
                vec![
                    attribute(0, vk::Format::R32G32B32_SFLOAT, 0),
                    attribute(1, vk::Format::R32G32_SFLOAT, 12),
                    attribute(2, vk::Format::R16G16B16A16_SNORM, 20),
                    attribute(3, vk::Format::R8G8B8A8_SNORM, 32),
                    attribute(4, vk::Format::R16G16_UNORM, 28),
                    attribute(5, vk::Format::R8G8B8A8_UNORM, 36),
                    attribute(6, vk::Format::R8G8B8A8_UINT, 40),
                ]
            } else {
                vec![
                    attribute(0, vk::Format::R32G32B32_SFLOAT, 0),
                    attribute(1, vk::Format::R32G32B32_SFLOAT, 12),
                    attribute(2, vk::Format::R32G32_SFLOAT, 24),
                ]
            };
            let [corner, rest] = figure::STRIDES;
            let worn = [buffer(0, corner), buffer(1, rest)];
            let uv = attribute(2, vk::Format::R32G32_SFLOAT, 0).binding(1);
            let dressed = [
                attribute(0, vk::Format::R32G32B32_SFLOAT, 0),
                attribute(1, vk::Format::R32G32B32_SFLOAT, 12),
                uv,
                attribute(3, vk::Format::R8G8B8A8_UINT, 8).binding(1),
                attribute(4, vk::Format::R8G8B8A8_UNORM, 12).binding(1),
            ];
            let mut input = vk::PipelineVertexInputStateCreateInfo::default();
            if matches!(shape, Shape::Figure { .. }) {
                input = input
                    .vertex_binding_descriptions(&worn)
                    .vertex_attribute_descriptions(&dressed)
            }
            if room
                || matches!(
                    shape,
                    Shape::Mesh | Shape::Lake | Shape::Depth | Shape::Fire | Shape::Water(_)
                )
            {
                input = input
                    .vertex_binding_descriptions(&buffers)
                    .vertex_attribute_descriptions(&attributes)
            }
            let sheet = matches!(shape, Shape::Sheet { .. } | Shape::Real | Shape::Word);
            let behind = matches!(shape, Shape::Sky | Shape::Iris);
            let clear = matches!(
                shape,
                Shape::Fire | Shape::Water(_) | Shape::Drops(_) | Shape::Figure { clear: true }
            );
            // Pictures are premultiplied.
            let blend = [vk::PipelineColorBlendAttachmentState::default()
                .blend_enable(sheet || behind || clear)
                .src_color_blend_factor(vk::BlendFactor::ONE)
                .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(match shape {
                    Shape::Real | Shape::Iris => vk::BlendFactor::ZERO,
                    _ => vk::BlendFactor::ONE,
                })
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .alpha_blend_op(vk::BlendOp::ADD)
                .color_write_mask(match shape {
                    Shape::Depth | Shape::Hollow => vk::ColorComponentFlags::empty(),
                    _ => vk::ColorComponentFlags::RGBA,
                })];
            let dynamic = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let assembly = vk::PipelineInputAssemblyStateCreateInfo::default().topology(if sheet {
                vk::PrimitiveTopology::TRIANGLE_STRIP
            } else {
                vk::PrimitiveTopology::TRIANGLE_LIST
            });
            let viewport = vk::PipelineViewportStateCreateInfo::default()
                .viewport_count(1)
                .scissor_count(1);
            // Render models wind either way once views are flipped for
            // Vulkan, and controllers are closed shapes: depth sorts them.
            // The rooms' meshes have what is seen from behind twice.
            let raster = vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::FILL)
                // As a model winds its own, with y down. figure.frag asks.
                .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                .cull_mode(if room {
                    vk::CullModeFlags::BACK
                } else {
                    vk::CullModeFlags::NONE
                })
                .line_width(1.);
            let resolved = matches!(shape, Shape::Resolve | Shape::Word);
            let multisample = vk::PipelineMultisampleStateCreateInfo::default()
                .rasterization_samples(if resolved {
                    vk::SampleCountFlags::TYPE_1
                } else {
                    SAMPLES
                });
            let depth = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(!behind && !resolved)
                .depth_write_enable(matches!(
                    shape,
                    Shape::Room(_)
                        | Shape::Lake
                        | Shape::Depth
                        | Shape::Hollow
                        | Shape::Water(_)
                        | Shape::Mesh
                        | Shape::Figure { clear: false }
                        | Shape::Sheet { solid: true }
                        | Shape::Real
                ))
                .depth_compare_op(vk::CompareOp::GREATER_OR_EQUAL);
            let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
            let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic);
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(if matches!(shape, Shape::Depth | Shape::Hollow) {
                    &stages[..1]
                } else {
                    &stages
                })
                .vertex_input_state(&input)
                .input_assembly_state(&assembly)
                .viewport_state(&viewport)
                .rasterization_state(&raster)
                .multisample_state(&multisample)
                .depth_stencil_state(&depth)
                .color_blend_state(&blend)
                .dynamic_state(&dynamic)
                .layout(layout)
                .render_pass(pass)
                .subpass(resolved as u32);
            Ok(
                d.create_graphics_pipelines(vk::PipelineCache::null(), &[info], None)
                    .map_err(|(_, e)| e)?[0],
            )
        }
    }
}
impl Gpu {
    fn raster(&self) -> Result<&Pipelines> {
        if self.raster.get().is_none() {
            let made = Pipelines::new(&self.device)?;
            if let Err(spare) = self.raster.set(made) {
                spare.destroy(&self.device)
            }
        }
        Ok(self.raster.get().unwrap())
    }
}

/// Bytes of a vertex of a room: its place, where that is in the material's
/// picture, the normal, the place in the light's picture, the way the
/// material runs, its dye and what it is made of.
const ROOM_VERTEX: usize = 44;
/// The same as streams, in the order of the file: how many numbers each has,
/// of how many bytes, and where those go in a vertex.
const ROOM_STREAMS: [[usize; 3]; 7] = [
    [3, 4, 0],
    [2, 4, 12],
    [4, 2, 20],
    [2, 2, 28],
    [4, 1, 32],
    [4, 1, 36],
    [4, 1, 40],
];
/// The first two of those are floats, and whole numbers of these in the file.
pub const ROOM_UNITS: [f32; 2] = [4096., 2048.];
/// Indexed geometry shared across all views and frames.
pub struct Geometry {
    vertices: HostBuffer,
    indices: HostBuffer,
    count: u32,
    /// How many of them, at the end, are of what is see-through.
    clear: u32,
    /// Triangles that are near each other, in order, where that is known.
    clusters: Vec<Cluster>,
}
struct Cluster {
    first: u32,
    count: u32,
    /// Whether it is of the city or the sky, which are behind all else.
    far: bool,
    /// The corners of a box round it.
    corners: [[f32; 3]; 2],
}
impl Cluster {
    /// Whether any of its box is within the view that `clip`, by rows, is of.
    fn seen(&self, clip: &[[f32; 4]; 4]) -> bool {
        let [min, max] = self.corners;
        // Of each side of the view, the corner that is farthest in.
        let within = |plane: [f32; 4]| {
            let far = |k: usize| (plane[k] * min[k]).max(plane[k] * max[k]);
            far(0) + far(1) + far(2) + plane[3] >= 0.
        };
        let edge = |row: usize, sign: f32| {
            within(std::array::from_fn(|k| clip[3][k] + sign * clip[row][k]))
        };
        within(clip[3]) && edge(0, 1.) && edge(0, -1.) && edge(1, 1.) && edge(1, -1.)
    }
}
impl Cluster {
    /// How far it is from `eye`.
    fn off(&self, eye: [f32; 3]) -> f32 {
        let [min, max] = self.corners;
        let apart = |k: usize| (min[k] - eye[k]).max(eye[k] - max[k]).max(0.);
        (0..3).map(|k| apart(k) * apart(k)).sum::<f32>().sqrt()
    }
}
impl Geometry {
    pub fn new(g: &Arc<Gpu>, vertices: &[Vertex], indices: &[u32]) -> Result<Self> {
        anyhow::ensure!(
            !vertices.is_empty()
                && !indices.is_empty()
                && indices.iter().all(|&i| (i as usize) < vertices.len()),
            "invalid mesh"
        );
        let bytes = |v: &[f32]| v.iter().flat_map(|x| x.to_ne_bytes()).collect::<Vec<_>>();
        let indices: Vec<_> = indices.iter().flat_map(|i| i.to_ne_bytes()).collect();
        Self::store(g, &bytes(vertices.as_flattened()), &indices)
    }
    /// As many of its last indices are of what is see-through.
    pub fn clear(self, clear: u32) -> Self {
        Self { clear, ..self }
    }
    /// A room's, as world/bake.rs writes it, gzipped. Also the materials its
    /// pictures have to be of.
    pub fn room(g: &Arc<Gpu>, file: &[u8]) -> Result<(Self, Vec<u8>)> {
        let file = zune_inflate::DeflateDecoder::new(file)
            .decode_gzip()
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let word = |at: usize| -> Result<usize> {
            let bytes = file.get(at..at + 4).context("short mesh")?;
            Ok(u32::from_le_bytes(bytes.try_into()?) as usize)
        };
        anyhow::ensure!(file.starts_with(b"VRR2"), "not a room");
        let [vertices, indices, clusters] = [word(4)?, word(8)?, word(12)?];
        let layers = file[16..40].iter().copied().filter(|&l| l != 255).collect();
        let mut from = 40 + clusters * 32;
        let packs = file.get(40..from).context("short mesh")?.as_chunks::<4>().0;
        let mut clusters: Vec<_> = (packs.as_chunks::<8>().0.iter())
            .map(|words| Cluster {
                first: u32::from_le_bytes(words[0]),
                count: u32::from_le_bytes(words[1]),
                far: false,
                corners: [2, 5].map(|at| [0, 1, 2].map(|k| f32::from_le_bytes(words[at + k]))),
            })
            .collect();
        let whole = from + vertices * ROOM_VERTEX + indices * 4;
        anyhow::ensure!(file.len() == whole, "short mesh");
        // How `each` in environment/world/bake.rs puts them down.
        let mut next = |count: usize, bytes: usize, to: &mut dyn FnMut(usize, i32)| {
            let mut last = 0i32;
            for i in 0..count {
                let step = (0..bytes)
                    .map(|b| u32::from(file[from + b * count + i]) << (8 * b))
                    .sum::<u32>();
                last = last.wrapping_add((step >> 1) as i32 ^ -((step & 1) as i32));
                to(i, last)
            }
            from += count * bytes
        };
        let mut out = vec![0; vertices * ROOM_VERTEX];
        for (k, [numbers, bytes, to]) in ROOM_STREAMS.into_iter().enumerate() {
            for i in 0..numbers {
                next(vertices, bytes, &mut |v, n| {
                    let n = match ROOM_UNITS.get(k) {
                        Some(unit) => (n as f32 / unit).to_le_bytes(),
                        None => n.to_le_bytes(),
                    };
                    let at = v * ROOM_VERTEX + to + i * bytes;
                    out[at..at + bytes].copy_from_slice(&n[..bytes])
                })
            }
        }
        let mut corners = Vec::with_capacity(indices * 4);
        let mut fits = true;
        next(indices, 4, &mut |_, n| {
            fits &= (n as u32 as usize) < vertices;
            corners.extend(n.to_le_bytes())
        });
        let mut end = 0;
        for c in &clusters {
            fits &= c.first == end && c.count > 0;
            end = c.first.saturating_add(c.count)
        }
        anyhow::ensure!(fits && end as usize == indices, "invalid mesh");
        for c in &mut clusters {
            // Sky to Beacon of Kind in world/finish.rs, without PLAIN of world/bake.rs.
            let first = corners[c.first as usize * 4..][..4].try_into()?;
            let kind = out[u32::from_le_bytes(first) as usize * ROOM_VERTEX + 41] & 127;
            c.far = (3..=6).contains(&kind)
        }
        let stored = Self::store(g, &out, &corners)?;
        Ok((Self { clusters, ..stored }, layers))
    }
    fn store(g: &Arc<Gpu>, vertices: &[u8], indices: &[u8]) -> Result<Self> {
        let store = |bytes: &[u8], usage| {
            let buffer = HostBuffer::new(g, bytes.len() as u64, usage, Default::default())?;
            buffer.write(bytes)?;
            anyhow::Ok(buffer)
        };
        Ok(Self {
            vertices: store(vertices, vk::BufferUsageFlags::VERTEX_BUFFER)?,
            indices: store(indices, vk::BufferUsageFlags::INDEX_BUFFER)?,
            count: (indices.len() / 4) as u32,
            clear: 0,
            clusters: vec![],
        })
    }
    unsafe fn draw(&self, d: &Device, cmd: vk::CommandBuffer) {
        unsafe {
            d.cmd_bind_vertex_buffers(cmd, 0, &[self.vertices.buffer], &[0]);
            d.cmd_bind_index_buffer(cmd, self.indices.buffer, 0, vk::IndexType::UINT32);
            d.cmd_draw_indexed(cmd, self.count - self.clear, 1, 0, 0, 0)
        }
    }
    /// What is see-through.
    unsafe fn draw_clear(&self, d: &Device, cmd: vk::CommandBuffer) {
        unsafe {
            d.cmd_bind_vertex_buffers(cmd, 0, &[self.vertices.buffer], &[0]);
            d.cmd_bind_index_buffer(cmd, self.indices.buffer, 0, vk::IndexType::UINT32);
            d.cmd_draw_indexed(cmd, self.clear, 1, self.count - self.clear, 0, 0)
        }
    }
    /// As much of it as is in view of `clip`, from `eye`, with the city and the sky
    /// or without.
    unsafe fn draw_seen(
        &self,
        d: &Device,
        cmd: vk::CommandBuffer,
        clip: &[[f32; 4]; 4],
        eye: [f32; 3],
        far: bool,
    ) {
        if self.clusters.is_empty() {
            return unsafe { self.draw(d, cmd) };
        }
        // What is near hides what is behind it.
        let mut seen: Vec<_> = (self.clusters.iter())
            .filter(|c| (far || !c.far) && c.seen(clip))
            .map(|c| (if c.far { f32::MAX } else { c.off(eye) }, c))
            .collect();
        seen.sort_by(|a, b| a.0.total_cmp(&b.0));
        unsafe {
            d.cmd_bind_vertex_buffers(cmd, 0, &[self.vertices.buffer], &[0]);
            d.cmd_bind_index_buffer(cmd, self.indices.buffer, 0, vk::IndexType::UINT32);
            for (_, c) in seen {
                d.cmd_draw_indexed(cmd, c.count, 1, c.first, 0, 0)
            }
        }
    }
}
/// A room lit by the screen, before the sky fades over it.
pub struct WorldDraw<'a> {
    /// Which of the worlds it is.
    pub world: usize,
    pub geometry: &'a Arc<Geometry>,
    pub film: &'a Arc<Image>,
    /// Its light and what surrounds it, as its shader takes them.
    pub views: &'a [View],
    /// A house that stands in it, with a room's vertices and views.
    pub house: Option<(&'a Arc<Geometry>, &'a [View])>,
    /// The water of its pool, as a flat net.
    pub water: Option<&'a Arc<Geometry>>,
    /// How many drops of it are in the air.
    pub drops: u32,
    pub clip: [[f32; 4]; 4],
    /// How much of the sky it has replaced.
    pub amount: f32,
    /// House lights, screen glow, visibility during a blink and time of day.
    pub light: [f32; 4],
    /// Centre and half width, then yaw, pitch, roll and half height.
    pub screen: [f32; 4],
    pub orientation: [f32; 4],
    /// Where it is seen from, and the clock of what moves in it.
    pub eye: [f32; 4],
}
/// A triangle mesh with its picture.
pub struct Mesh {
    geometry: Geometry,
    skin: Arc<Image>,
}
impl Mesh {
    /// `skin` is RGBA, `size` pixels.
    pub fn new(
        g: &Arc<Gpu>,
        vertices: &[Vertex],
        indices: &[u16],
        skin: &[u8],
        size: [u32; 2],
    ) -> Result<Arc<Self>> {
        let indices = indices.iter().copied().map(u32::from).collect::<Vec<_>>();
        let geometry = Geometry::new(g, vertices, &indices)?;
        let mut texture = Texture::new(g, size)?;
        texture.upload(skin)?;
        let skin = texture.image().context("no skin")?;
        Ok(Arc::new(Self { geometry, skin }))
    }
}
/// A mesh as one view sees it. `clip` takes model space to Vulkan clip
/// space and `view` turns its normals to face the viewer along +Z; both are
/// rows. `shade` is its brightness.
pub struct Draw {
    pub mesh: Arc<Mesh>,
    pub clip: [[f32; 4]; 4],
    pub view: [[f32; 3]; 3],
    pub shade: f32,
}
/// The environment behind everything: the push constants of eye.frag and
/// the picture its glow spills.
pub struct Sky<'a> {
    pub params: &'a [u32],
    pub film: &'a Arc<Image>,
}
/// What a sheet shows.
#[derive(Clone)]
pub enum Fill {
    /// Premultiplied, its first row along the sheet's top edge.
    Picture(Arc<Image>),
    /// A laser: soft-edged, fading from the bottom edge to the top.
    Ribbon,
    Dot,
    /// The real world: the color Steam Link shows the headset's cameras in
    /// place of, with rounded corners.
    Real,
    /// What a screenshot has there instead.
    Dark,
}
/// A rectangle as one view sees it, centered on its own origin and facing
/// its +Z. `clip` takes its space to Vulkan clip space, as rows.
pub struct Sheet {
    pub fill: Fill,
    pub clip: [[f32; 4]; 4],
    /// Width and height in meters.
    pub size: [f32; 2],
    /// The share of a full circle the width bends toward the viewer.
    pub curve: f32,
    pub alpha: f32,
    /// A step toward the eye in depth alone, as a share of the distance.
    pub nudge: f32,
    /// Whether it hides what is drawn behind it afterwards.
    pub solid: bool,
}
/// One view of the world. Meshes are opaque; sheets are drawn over them in
/// the order given, which should run from the farthest to the nearest.
#[derive(Default)]
pub struct Picture<'a> {
    pub world: Option<WorldDraw<'a>>,
    pub sky: Option<Sky<'a>>,
    /// The real world over the sky: the push constants of iris.frag.
    pub iris: Option<&'a [u32]>,
    /// Sheets the world's own things may stand in front of. The world hides
    /// nothing of what is drawn after them.
    pub fixed: &'a [Sheet],
    /// Meshes that stand among the world's own things.
    pub people: &'a [Figure],
    /// What they have on of the room's.
    pub worn: &'a [Draw],
    /// Of those, what the world hides nothing of, as of what follows.
    pub hands: &'a [Figure],
    pub meshes: &'a [Draw],
    pub sheets: &'a [Sheet],
    /// Sheets over all of that, which keep their color when `drained`.
    pub words: &'a [Sheet],
    /// Keeps all but `iris` and `Fill::Real` from being taken for the real world: how far
    /// green may be above red and blue, in linear light, or 0 for no limit.
    pub guard: f32,
    /// See-through where nothing is drawn, for a picture to put on a panel.
    pub cut: bool,
    /// How much of its color is gone, but for the real world's.
    pub drained: f32,
}

/// The multisampled color and depth that views of one size are drawn in.
/// Views share them: each drawing starts clear and ends resolved.
pub struct Raster {
    gpu: Arc<Gpu>,
    size: [u32; 2],
    color: Image,
    depth: Image,
    /// Bound where a sheet has no picture.
    blank: Arc<Image>,
}
impl Raster {
    pub fn new(g: &Arc<Gpu>, size: [u32; 2]) -> Result<Arc<Self>> {
        let image = |format, usage| {
            Image::new(
                g,
                size,
                format,
                Kind {
                    samples: SAMPLES,
                    ..Kind::of(usage | Usage::TRANSIENT_ATTACHMENT)
                },
            )
        };
        let mut blank = Texture::new(g, [1, 1])?;
        blank.upload(&[255; 4])?;
        Ok(Arc::new(Self {
            gpu: g.clone(),
            size,
            color: image(FORMAT, Usage::COLOR_ATTACHMENT | Usage::INPUT_ATTACHMENT)?,
            depth: image(DEPTH, Usage::DEPTH_STENCIL_ATTACHMENT)?,
            blank: blank.image().context("no blank")?,
        }))
    }
}
/// A texture that views of the world are drawn into.
pub struct Viewport {
    pub texture: Texture,
    raster: Arc<Raster>,
    framebuffer: vk::Framebuffer,
    /// Meshes of the last drawing, kept until it has run.
    drawn: Vec<Arc<Mesh>>,
    people: Vec<Arc<Worn>>,
    world: Vec<Arc<Geometry>>,
}
impl Drop for Viewport {
    fn drop(&mut self) {
        // The last drawing may still be using all of this.
        let _ = self.texture.wait();
        unsafe { (self.raster.gpu.device).destroy_framebuffer(self.framebuffer, None) }
    }
}
fn constants(words: &[u32]) -> Result<Vec<u8>> {
    anyhow::ensure!(
        size_of_val(words) <= CONSTANTS as usize,
        "too many constants"
    );
    Ok(words.iter().flat_map(|x| x.to_ne_bytes()).collect())
}
impl Viewport {
    pub fn new(raster: &Arc<Raster>) -> Result<Self> {
        let g = &raster.gpu;
        let texture = Texture::new(g, raster.size)?;
        let views = [raster.color.view, raster.depth.view, texture.target.view];
        let framebuffer = unsafe {
            g.device.create_framebuffer(
                &vk::FramebufferCreateInfo::default()
                    .render_pass(g.raster()?.pass)
                    .attachments(&views)
                    .width(raster.size[0])
                    .height(raster.size[1])
                    .layers(1),
                None,
            )?
        };
        Ok(Self {
            texture,
            raster: raster.clone(),
            framebuffer,
            drawn: vec![],
            people: vec![],
            world: vec![],
        })
    }
    /// Draw the sky, or black without one, and everything in front of it.
    pub fn render(&mut self, picture: &Picture) -> Result<()> {
        let Picture {
            world,
            sky,
            iris,
            fixed,
            people,
            worn,
            hands,
            meshes,
            sheets,
            words,
            guard,
            cut,
            drained,
        } = picture;
        let sky = sky
            .as_ref()
            .map(|s| Ok::<_, anyhow::Error>((constants(s.params)?, s.film)))
            .transpose()?;
        let iris = iris.map(constants).transpose()?;
        let (framebuffer, [width, height]) = (self.framebuffer, self.raster.size);
        let (blank, drawn) = (self.raster.blank.clone(), self.raster.color.view);
        self.texture.record(|t, cmd| {
            let g = t.gpu.clone();
            let (d, p) = (&g.device, g.raster()?);
            let pictures =
                fixed
                    .iter()
                    .chain(*sheets)
                    .chain(*words)
                    .filter_map(|s| match &s.fill {
                        Fill::Picture(image) => Some(image),
                        _ => None,
                    });
            t.sample(
                cmd,
                world
                    .iter()
                    .flat_map(|w| {
                        let house = w.house.map_or(&[][..], |h| h.1);
                        (w.views.iter().chain(house).map(|v| &v.image)).chain([w.film])
                    })
                    .chain(sky.iter().map(|s| s.1))
                    .chain(meshes.iter().chain(*worn).map(|v| &v.mesh.skin))
                    .chain(pictures)
                    .chain([&blank]),
            )?;
            let clear = [
                vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: [0., 0., 0., if *cut { 0. } else { 1. }],
                    },
                },
                vk::ClearValue::default(),
                vk::ClearValue::default(),
            ];
            let area = vk::Rect2D::default().extent(vk::Extent2D { width, height });
            let show_at = |binding: u32, image: &Image, sampler| unsafe {
                let info = [vk::DescriptorImageInfo::default()
                    .image_view(image.view)
                    .image_layout(READ.0)
                    .sampler(sampler)];
                g.push.cmd_push_descriptor_set(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    p.layout,
                    0,
                    &[vk::WriteDescriptorSet::default()
                        .dst_binding(binding)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .image_info(&info)],
                )
            };
            let show = |image: &Image| show_at(0, image, g.sampler);
            let bind = |pipeline| unsafe {
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::GRAPHICS, pipeline)
            };
            let bits = |values: &[f32]| values.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
            unsafe {
                d.cmd_begin_render_pass(
                    cmd,
                    &vk::RenderPassBeginInfo::default()
                        .render_pass(p.pass)
                        .framebuffer(framebuffer)
                        .render_area(area)
                        .clear_values(&clear),
                    vk::SubpassContents::INLINE,
                );
                d.cmd_set_viewport(
                    cmd,
                    0,
                    &[vk::Viewport::default()
                        .width(width as f32)
                        .height(height as f32)
                        .max_depth(1.)],
                );
                d.cmd_set_scissor(cmd, 0, &[area]);
                let look = |views: &[View]| {
                    for (i, view) in views.iter().enumerate() {
                        let sampler = if view.repeated {
                            g.repeating
                        } else {
                            g.sampler
                        };
                        show_at(2 + i as u32, &view.image, sampler)
                    }
                };
                // For a world of which so much is there.
                let place = |w: &WorldDraw, much: f32| -> Result<()> {
                    let mut words = w.clip.as_flattened().to_vec();
                    let [house, glow, seen, time] = w.light;
                    words.extend([house, glow, seen * much, time]);
                    words.extend(w.screen);
                    words.extend(w.eye);
                    words.extend(w.orientation);
                    d.cmd_push_constants(cmd, p.layout, STAGES, 0, &constants(&bits(&words))?);
                    Ok(())
                };
                if let Some(w) = world {
                    show(w.film);
                    place(w, 1.)?;
                    let [x, y, z, _] = w.eye;
                    let eye = [x, y, z];
                    // Much of a room is behind some more of it, and its light takes
                    // a while. Only what shows of it is lit.
                    let room = |geometry: &Geometry, pipeline| {
                        bind(p.hollow);
                        geometry.draw_seen(d, cmd, &w.clip, eye, false);
                        bind(pipeline);
                        geometry.draw_seen(d, cmd, &w.clip, eye, true)
                    };
                    if let Some((geometry, views)) = w.house {
                        look(views);
                        room(geometry, p.cabin)
                    }
                    look(w.views);
                    if w.world == LAKE {
                        bind(p.depth);
                        w.geometry.draw(d, cmd);
                        bind(p.worlds[LAKE]);
                        w.geometry.draw_seen(d, cmd, &w.clip, eye, true)
                    } else {
                        room(w.geometry, p.worlds[w.world])
                    }
                }
                if let Some((bytes, film)) = &sky {
                    bind(p.sky);
                    show(film);
                    d.cmd_push_constants(cmd, p.layout, STAGES, 0, bytes);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                }
                if let Some(bytes) = &iris {
                    bind(p.iris);
                    d.cmd_push_constants(cmd, p.layout, STAGES, 0, bytes);
                    d.cmd_draw(cmd, 3, 1, 0, 0);
                }
                let paint = |sheets: &[Sheet], over: bool| -> Result<()> {
                    let mut bound = None;
                    for sheet in sheets {
                        let pipeline = match sheet.fill {
                            _ if over => p.word,
                            Fill::Real => p.real,
                            _ => p.sheet[sheet.solid as usize],
                        };
                        if bound != Some(pipeline) {
                            bind(pipeline);
                            bound = Some(pipeline)
                        }
                        let (image, kind) = match &sheet.fill {
                            Fill::Picture(image) => (image, 0.),
                            Fill::Ribbon => (&blank, 1.),
                            Fill::Dot => (&blank, 2.),
                            Fill::Real => (&blank, 3.),
                            Fill::Dark => (&blank, 4.),
                        };
                        let mut words = sheet.clip.as_flattened().to_vec();
                        words.extend([sheet.size[0], sheet.size[1], sheet.curve, sheet.alpha]);
                        words.extend([kind, sheet.nudge, 0., 0.]);
                        show(image);
                        d.cmd_push_constants(cmd, p.layout, STAGES, 0, &constants(&bits(&words))?);
                        d.cmd_draw(cmd, STRIP, 1, 0, 0)
                    }
                    Ok(())
                };
                let solid = |meshes: &[Draw]| -> Result<()> {
                    if !meshes.is_empty() {
                        bind(p.model)
                    }
                    for draw in meshes {
                        let mut words = draw.clip.as_flattened().to_vec();
                        for row in draw.view {
                            words.extend(row);
                            words.push(draw.shade)
                        }
                        show(&draw.mesh.skin);
                        d.cmd_push_constants(cmd, p.layout, STAGES, 0, &constants(&bits(&words))?);
                        draw.mesh.geometry.draw(d, cmd)
                    }
                    Ok(())
                };
                paint(fixed, false)?;
                let painter = figure::Painter {
                    gpu: &g,
                    cmd,
                    layout: p.layout,
                    sampler: p.skins,
                    pipelines: p.figure,
                };
                painter.paint(people, STAGES)?;
                solid(worn)?;
                if let Some(w) = world {
                    if w.geometry.clear > 0 {
                        bind(p.fire);
                        look(w.views);
                        place(w, w.amount)?;
                        w.geometry.draw_clear(d, cmd)
                    }
                    if let Some(water) = w.water {
                        bind(p.water[w.world]);
                        look(w.views);
                        show(w.film);
                        place(w, w.amount)?;
                        water.draw(d, cmd);
                        if w.drops > 0 {
                            bind(p.drops[w.world]);
                            d.cmd_draw(cmd, 6 * w.drops, 1, 0, 0)
                        }
                    }
                    let depth = vk::ClearAttachment::default()
                        .aspect_mask(vk::ImageAspectFlags::DEPTH)
                        .clear_value(vk::ClearValue::default());
                    let all = vk::ClearRect::default().rect(area).layer_count(1);
                    d.cmd_clear_attachments(cmd, &[depth], &[all])
                }
                painter.paint(hands, STAGES)?;
                solid(meshes)?;
                paint(sheets, false)?;
                d.cmd_next_subpass(cmd, vk::SubpassContents::INLINE);
                bind(p.resolve);
                let samples = [vk::DescriptorImageInfo::default()
                    .image_view(drawn)
                    .image_layout(READ.0)];
                g.push.cmd_push_descriptor_set(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    p.layout,
                    0,
                    &[vk::WriteDescriptorSet::default()
                        .dst_binding(1)
                        .descriptor_type(vk::DescriptorType::INPUT_ATTACHMENT)
                        .image_info(&samples)],
                );
                let resolved = [*guard, *cut as u8 as f32, *drained];
                d.cmd_push_constants(cmd, p.layout, STAGES, 0, &constants(&bits(&resolved))?);
                d.cmd_draw(cmd, 3, 1, 0, 0);
                paint(words, true)?;
                d.cmd_end_render_pass(cmd);
            }
            t.sampled(cmd);
            Ok(())
        })?;
        self.world = (world.iter())
            .flat_map(|w| {
                [w.geometry]
                    .into_iter()
                    .chain(w.house.map(|h| h.0))
                    .chain(w.water)
            })
            .cloned()
            .collect();
        self.drawn = meshes.iter().chain(*worn).map(|v| v.mesh.clone()).collect();
        self.people = people.iter().map(|v| v.worn.clone()).collect();
        Ok(())
    }
}
