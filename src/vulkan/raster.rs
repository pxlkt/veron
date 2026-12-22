//! Drawing a view of the world into a texture, antialiased and with depth:
//! the environment along each pixel's ray, triangle meshes, then sheets
//! (rectangles with a picture, flat or bent). Compute kernels cover
//! everything flat; this is for what an eye sees.
//!
//! Depth is reversed: 1 at the eye, falling to 0 infinitely far away, in
//! 32-bit floats, which keeps sheets a millimeter apart distinct at any
//! distance.
use super::*;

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
    world: vk::Pipeline,
    /// Sheets that only glow, and ones that hide what is behind them.
    sheet: [vk::Pipeline; 2],
    real: vk::Pipeline,
    resolve: vk::Pipeline,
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
    Figure {
        clear: bool,
    },
    World,
    /// A strip the vertex shader lays out, blended over what is there.
    /// `solid` ones leave their depth behind.
    Sheet {
        solid: bool,
    },
    /// A solid sheet that is the real world: it takes alpha away, which
    /// tells it from every other green.
    Real,
    /// The samples of each pixel, made one.
    Resolve,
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
                world,
                real,
                resolve,
                sheet: [glow, solid],
                figure: [worn, clear],
                ..
            } = self;
            for p in [
                sky, iris, model, world, real, resolve, glow, solid, worn, clear,
            ] {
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
            // the samples to resolve, and someone's bones.
            let (vertex, fragment) = (vk::ShaderStageFlags::VERTEX, vk::ShaderStageFlags::FRAGMENT);
            let bindings = [
                (vk::DescriptorType::COMBINED_IMAGE_SAMPLER, fragment),
                (vk::DescriptorType::INPUT_ATTACHMENT, fragment),
                (vk::DescriptorType::UNIFORM_BUFFER, vertex),
            ];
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
            let world = pipeline(spv!("world.vert"), spv!("world.frag"), Shape::World)?;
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
                world,
                sheet,
                real,
                resolve,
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
            let stages = [
                stage(vk::ShaderStageFlags::VERTEX, *vertex),
                stage(vk::ShaderStageFlags::FRAGMENT, *fragment),
            ];
            let buffer = |binding, stride: usize| {
                vk::VertexInputBindingDescription::default()
                    .binding(binding)
                    .stride(stride as u32)
            };
            let buffers = [buffer(0, size_of::<Vertex>())];
            let attribute = |location, format, offset| {
                vk::VertexInputAttributeDescription::default()
                    .location(location)
                    .format(format)
                    .offset(offset)
            };
            let attributes = [
                attribute(0, vk::Format::R32G32B32_SFLOAT, 0),
                attribute(1, vk::Format::R32G32B32_SFLOAT, 12),
                attribute(2, vk::Format::R32G32_SFLOAT, 24),
            ];
            let [corner, rest] = figure::STRIDES;
            let worn = [buffer(0, corner), buffer(1, rest)];
            let uv = attribute(2, vk::Format::R32G32_SFLOAT, 0).binding(1);
            let dressed = [
                attributes[0],
                attributes[1],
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
            if matches!(shape, Shape::Mesh | Shape::World) {
                input = input
                    .vertex_binding_descriptions(&buffers)
                    .vertex_attribute_descriptions(&attributes)
            }
            let sheet = matches!(shape, Shape::Sheet { .. } | Shape::Real);
            let behind = matches!(shape, Shape::Sky | Shape::Iris);
            // Pictures are premultiplied.
            let blend = [vk::PipelineColorBlendAttachmentState::default()
                .blend_enable(sheet || behind || shape == Shape::Figure { clear: true })
                .src_color_blend_factor(vk::BlendFactor::ONE)
                .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .color_blend_op(vk::BlendOp::ADD)
                .src_alpha_blend_factor(match shape {
                    Shape::Real | Shape::Iris => vk::BlendFactor::ZERO,
                    _ => vk::BlendFactor::ONE,
                })
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .alpha_blend_op(vk::BlendOp::ADD)
                .color_write_mask(vk::ColorComponentFlags::RGBA)];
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
            let raster = vk::PipelineRasterizationStateCreateInfo::default()
                .polygon_mode(vk::PolygonMode::FILL)
                .cull_mode(vk::CullModeFlags::NONE)
                // As a model winds its own, with y down. figure.frag asks.
                .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                .line_width(1.);
            let resolve = shape == Shape::Resolve;
            let multisample = vk::PipelineMultisampleStateCreateInfo::default()
                .rasterization_samples(if resolve {
                    vk::SampleCountFlags::TYPE_1
                } else {
                    SAMPLES
                });
            let depth = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(!behind && !resolve)
                .depth_write_enable(matches!(
                    shape,
                    Shape::World
                        | Shape::Mesh
                        | Shape::Figure { clear: false }
                        | Shape::Sheet { solid: true }
                        | Shape::Real
                ))
                .depth_compare_op(vk::CompareOp::GREATER_OR_EQUAL);
            let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend);
            let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic);
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&stages)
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
                .subpass(resolve as u32);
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

/// Indexed geometry shared across all views and frames.
pub struct Geometry {
    vertices: HostBuffer,
    indices: HostBuffer,
    count: u32,
}
impl Geometry {
    pub fn new(g: &Arc<Gpu>, vertices: &[Vertex], indices: &[u32]) -> Result<Self> {
        anyhow::ensure!(
            !vertices.is_empty()
                && !indices.is_empty()
                && indices.iter().all(|&i| (i as usize) < vertices.len()),
            "invalid mesh"
        );
        let store = |bytes: &[u8], usage| {
            let buffer = HostBuffer::new(g, bytes.len() as u64, usage, Default::default())?;
            buffer.write(bytes)?;
            anyhow::Ok(buffer)
        };
        let bytes = |v: &[f32]| v.iter().flat_map(|x| x.to_ne_bytes()).collect::<Vec<_>>();
        Ok(Self {
            vertices: store(
                &bytes(vertices.as_flattened()),
                vk::BufferUsageFlags::VERTEX_BUFFER,
            )?,
            indices: store(
                &indices
                    .iter()
                    .flat_map(|i| i.to_ne_bytes())
                    .collect::<Vec<_>>(),
                vk::BufferUsageFlags::INDEX_BUFFER,
            )?,
            count: indices.len() as u32,
        })
    }
    unsafe fn draw(&self, d: &Device, cmd: vk::CommandBuffer) {
        unsafe {
            d.cmd_bind_vertex_buffers(cmd, 0, &[self.vertices.buffer], &[0]);
            d.cmd_bind_index_buffer(cmd, self.indices.buffer, 0, vk::IndexType::UINT32);
            d.cmd_draw_indexed(cmd, self.count, 1, 0, 0, 0)
        }
    }
}
/// A room lit by the screen, before the sky fades over it.
pub struct WorldDraw<'a> {
    pub geometry: &'a Arc<Geometry>,
    pub film: &'a Arc<Image>,
    pub clip: [[f32; 4]; 4],
    /// House lights, screen glow, visibility during a blink and time of day.
    pub light: [f32; 4],
    /// Centre and half width, then yaw, pitch, roll and half height.
    pub screen: [f32; 4],
    pub orientation: [f32; 4],
    /// Where it is seen from.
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
    pub meshes: &'a [Draw],
    pub sheets: &'a [Sheet],
    /// Keeps all but `iris` and `Fill::Real` from being taken for the real world: how far
    /// green may be above red and blue, in linear light, or 0 for no limit.
    pub guard: f32,
    /// See-through where nothing is drawn, for a picture to put on a panel.
    pub cut: bool,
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
    world: Option<Arc<Geometry>>,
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
            world: None,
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
            meshes,
            sheets,
            guard,
            cut,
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
            let pictures = fixed.iter().chain(*sheets).filter_map(|s| match &s.fill {
                Fill::Picture(image) => Some(image),
                _ => None,
            });
            t.sample(
                cmd,
                world
                    .iter()
                    .map(|w| w.film)
                    .chain(sky.iter().map(|s| s.1))
                    .chain(meshes.iter().map(|v| &v.mesh.skin))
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
            let show = |image: &Image| unsafe {
                let info = [vk::DescriptorImageInfo::default()
                    .image_view(image.view)
                    .image_layout(READ.0)
                    .sampler(g.sampler)];
                g.push.cmd_push_descriptor_set(
                    cmd,
                    vk::PipelineBindPoint::GRAPHICS,
                    p.layout,
                    0,
                    &[vk::WriteDescriptorSet::default()
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .image_info(&info)],
                )
            };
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
                if let Some(w) = world {
                    bind(p.world);
                    show(w.film);
                    let mut words = w.clip.as_flattened().to_vec();
                    words.extend(w.light);
                    words.extend(w.screen);
                    words.extend(w.eye);
                    words.extend(w.orientation);
                    d.cmd_push_constants(cmd, p.layout, STAGES, 0, &constants(&bits(&words))?);
                    w.geometry.draw(d, cmd);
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
                let paint = |sheets: &[Sheet]| -> Result<()> {
                    let mut bound = None;
                    for sheet in sheets {
                        let pipeline = match sheet.fill {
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
                paint(fixed)?;
                let painter = figure::Painter {
                    gpu: &g,
                    cmd,
                    layout: p.layout,
                    sampler: p.skins,
                    pipelines: p.figure,
                };
                painter.paint(people, STAGES)?;
                if world.is_some() {
                    let depth = vk::ClearAttachment::default()
                        .aspect_mask(vk::ImageAspectFlags::DEPTH)
                        .clear_value(vk::ClearValue::default());
                    let all = vk::ClearRect::default().rect(area).layer_count(1);
                    d.cmd_clear_attachments(cmd, &[depth], &[all])
                }
                solid(meshes)?;
                paint(sheets)?;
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
                let resolved = [*guard, *cut as u8 as f32];
                d.cmd_push_constants(cmd, p.layout, STAGES, 0, &constants(&bits(&resolved))?);
                d.cmd_draw(cmd, 3, 1, 0, 0);
                d.cmd_end_render_pass(cmd);
            }
            t.sampled(cmd);
            Ok(())
        })?;
        self.world = world.as_ref().map(|w| w.geometry.clone());
        self.drawn = meshes.iter().map(|v| v.mesh.clone()).collect();
        self.people = people.iter().map(|v| v.worn.clone()).collect();
        Ok(())
    }
}
