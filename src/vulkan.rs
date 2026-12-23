mod figure;
mod raster;
use crate::{geom::SCALE, registry::Layer, vr::Session};
use anyhow::{Context, Result};
use ash::{
    Device, Entry, Instance,
    vk::{self, Handle},
};
pub use figure::{Figure, Shape, Skin, Wear, Worn};
#[cfg(test)]
pub use raster::ROOM_UNITS;
pub use raster::{
    Draw, Fill, Geometry, Mesh, Picture, Raster, Sheet, Sky, Vertex, View, Viewport, WorldDraw,
};
use scopeguard::{ScopeGuard, guard};
use smithay::{
    backend::{
        allocator::{Buffer as _, Format, Fourcc, Modifier, dmabuf::Dmabuf},
        renderer::utils::{Buffer, CommitCounter},
    },
    reexports::wayland_server::protocol::{wl_shm, wl_surface::WlSurface},
    wayland::{
        dmabuf::{DmabufFeedback, DmabufFeedbackBuilder, get_dmabuf},
        shm::with_buffer_contents,
    },
};
use std::{
    ffi::{CStr, CString},
    os::fd::{AsRawFd, IntoRawFd},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
};
use vk::{
    AccessFlags as Access, ImageLayout as Layout, ImageUsageFlags as Usage,
    PipelineStageFlags as Stage,
};

/// What one thread at a time may use: the queue, and the pool that every
/// command buffer comes from. The compositor's thread and the one that
/// draws the eyes take turns, each for as long as one recording lasts.
pub struct Work {
    queue: vk::Queue,
    pool: vk::CommandPool,
}
fn unpoisoned<T>(result: Result<T, std::sync::PoisonError<T>>) -> T {
    result.unwrap_or_else(std::sync::PoisonError::into_inner)
}
/// SteamVR takes pictures over in shared memory. It names the extensions it
/// needs for that only once connected, which can be long after the device
/// was made, so everything its client library knows of that is made ready
/// from the start, as far as the driver has it. `Gpu::suits` has the last
/// word when SteamVR does connect.
const SHARED_INSTANCE: [&CStr; 5] = [
    ash::khr::surface::NAME,
    ash::khr::get_physical_device_properties2::NAME,
    ash::khr::external_memory_capabilities::NAME,
    ash::khr::external_semaphore_capabilities::NAME,
    ash::khr::external_fence_capabilities::NAME,
];
const SHARED_DEVICE: [&CStr; 11] = [
    ash::khr::external_memory::NAME,
    ash::khr::external_memory_fd::NAME,
    ash::khr::external_semaphore::NAME,
    ash::khr::external_semaphore_fd::NAME,
    ash::khr::external_fence::NAME,
    ash::khr::external_fence_fd::NAME,
    ash::khr::timeline_semaphore::NAME,
    ash::khr::dedicated_allocation::NAME,
    ash::khr::get_memory_requirements2::NAME,
    ash::khr::image_format_list::NAME,
    ash::ext::queue_family_foreign::NAME,
];
/// The names among `wanted` that a driver lists.
fn supported(listed: &[vk::ExtensionProperties], wanted: &[&'static CStr]) -> Vec<&'static CStr> {
    let has = |name: &CStr| {
        (listed.iter()).any(|p| {
            p.extension_name_as_c_str()
                .is_ok_and(|listed| listed == name)
        })
    };
    wanted.iter().copied().filter(|name| has(name)).collect()
}
pub struct Gpu {
    /// Extensions of the instance and of the device.
    enabled: [Vec<&'static CStr>; 2],
    _entry: Entry,
    instance: Instance,
    physical: vk::PhysicalDevice,
    device: Device,
    family: u32,
    work: Mutex<Work>,
    dma: bool,
    push: ash::khr::push_descriptor::Device,
    kernels: Mutex<std::collections::HashMap<Kernel, Pipeline>>,
    raster: OnceLock<raster::Pipelines>,
    sampler: vk::Sampler,
    /// For pictures that repeat, and are seen at any size.
    repeating: vk::Sampler,
}
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe {
            for (_, p) in unpoisoned(self.kernels.get_mut()).drain() {
                self.device.destroy_pipeline(p.pipeline, None);
                self.device.destroy_pipeline_layout(p.layout, None);
                self.device.destroy_descriptor_set_layout(p.set, None);
            }
            if let Some(p) = self.raster.take() {
                p.destroy(&self.device)
            }
            for sampler in [self.sampler, self.repeating] {
                self.device.destroy_sampler(sampler, None)
            }
            self.device
                .destroy_command_pool(unpoisoned(self.work.get_mut()).pool, None);
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}
impl Gpu {
    pub fn new() -> Result<Arc<Self>> {
        unsafe {
            let entry = Entry::load()?;
            let ours = supported(
                &entry.enumerate_instance_extension_properties(None)?,
                &SHARED_INSTANCE,
            );
            let names: Vec<_> = ours.iter().map(|e| e.as_ptr()).collect();
            let app = vk::ApplicationInfo::default()
                .application_name(c"veron")
                .api_version(vk::API_VERSION_1_1);
            let instance = guard(
                entry.create_instance(
                    &vk::InstanceCreateInfo::default()
                        .application_info(&app)
                        .enabled_extension_names(&names),
                    None,
                )?,
                |i| i.destroy_instance(None),
            );
            // A headset hangs on the discrete GPU where there is one.
            let physical = instance
                .enumerate_physical_devices()?
                .into_iter()
                .min_by_key(|&p| {
                    let kind = instance.get_physical_device_properties(p).device_type;
                    kind != vk::PhysicalDeviceType::DISCRETE_GPU
                })
                .context("No Vulkan device")?;
            let family = instance
                .get_physical_device_queue_family_properties(physical)
                .iter()
                .position(|q| {
                    q.queue_flags
                        .contains(vk::QueueFlags::GRAPHICS | vk::QueueFlags::COMPUTE)
                })
                .context("No graphics queue")? as u32;
            let queues = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(family)
                .queue_priorities(&[1.])];
            let available = instance.enumerate_device_extension_properties(physical)?;
            let has = |names: &[&'static CStr]| supported(&available, names).len() == names.len();
            anyhow::ensure!(
                has(&[ash::khr::push_descriptor::NAME]),
                "VK_KHR_push_descriptor required"
            );
            let dma_ext = [
                ash::ext::external_memory_dma_buf::NAME,
                ash::ext::image_drm_format_modifier::NAME,
                ash::khr::external_memory_fd::NAME,
                ash::ext::queue_family_foreign::NAME,
                ash::ext::physical_device_drm::NAME,
                ash::khr::image_format_list::NAME,
            ];
            let dma = has(&dma_ext);
            let mut extensions = supported(&available, &SHARED_DEVICE);
            extensions.push(ash::khr::push_descriptor::NAME);
            if dma {
                extensions.extend(dma_ext)
            }
            extensions.sort();
            extensions.dedup();
            let names: Vec<_> = extensions.iter().map(|e| e.as_ptr()).collect();
            // Floors are seen at a slant.
            let slanted = instance
                .get_physical_device_features(physical)
                .sampler_anisotropy;
            let features =
                vk::PhysicalDeviceFeatures::default().sampler_anisotropy(slanted == vk::TRUE);
            let device = guard(
                instance.create_device(
                    physical,
                    &vk::DeviceCreateInfo::default()
                        .queue_create_infos(&queues)
                        .enabled_features(&features)
                        .enabled_extension_names(&names),
                    None,
                )?,
                |d| d.destroy_device(None),
            );
            let queue = device.get_device_queue(family, 0);
            let pool = guard(
                device.create_command_pool(
                    &vk::CommandPoolCreateInfo::default()
                        .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                        .queue_family_index(family),
                    None,
                )?,
                |p| device.destroy_command_pool(p, None),
            );
            let push = ash::khr::push_descriptor::Device::new(&instance, &device);
            let linear = vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .max_lod(vk::LOD_CLAMP_NONE);
            let edge = vk::SamplerAddressMode::CLAMP_TO_EDGE;
            let sampler = guard(
                device.create_sampler(&linear.address_mode_u(edge).address_mode_v(edge), None)?,
                |s| device.destroy_sampler(s, None),
            );
            let repeating = device.create_sampler(
                &linear
                    .anisotropy_enable(slanted == vk::TRUE)
                    .max_anisotropy(8.),
                None,
            )?;
            let sampler = ScopeGuard::into_inner(sampler);
            let pool = ScopeGuard::into_inner(pool);
            Ok(Arc::new(Self {
                enabled: [ours, extensions],
                _entry: entry,
                instance: ScopeGuard::into_inner(instance),
                physical,
                device: ScopeGuard::into_inner(device),
                family,
                work: Mutex::new(Work { queue, pool }),
                dma,
                push,
                kernels: Default::default(),
                raster: Default::default(),
                sampler,
                repeating,
            }))
        }
    }
    /// Whether SteamVR can take pictures from this device: it is the one
    /// the headset hangs on, and has all that SteamVR asks for.
    pub fn suits(&self, vr: &Session) -> Result<()> {
        let missing = |needed: Vec<CString>, enabled: &[&CStr]| {
            let mut needed = needed.into_iter();
            match needed.find(|n| !enabled.contains(&n.as_c_str())) {
                Some(name) => anyhow::bail!("SteamVR needs {name:?}, which is not enabled"),
                None => Ok(()),
            }
        };
        missing(vr.instance_extensions()?, &self.enabled[0])?;
        anyhow::ensure!(
            vr.gpu(self.instance.handle().as_raw())? == self.physical.as_raw(),
            "the headset is on another GPU"
        );
        missing(
            vr.device_extensions(self.physical.as_raw())?,
            &self.enabled[1],
        )
    }
    fn work(&self) -> MutexGuard<'_, Work> {
        unpoisoned(self.work.lock())
    }
    fn command_buffer(&self) -> Result<vk::CommandBuffer> {
        let work = self.work();
        Ok(unsafe {
            self.device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(work.pool)
                    .command_buffer_count(1),
            )?[0]
        })
    }
    /// Have the GPU do something and wait for it, though nobody else does.
    fn once(&self, f: impl FnOnce(vk::CommandBuffer)) -> Result<()> {
        let d = &self.device;
        let cmd = self.command_buffer()?;
        let cmd = guard(cmd, |c| unsafe {
            d.free_command_buffers(self.work().pool, &[c])
        });
        unsafe {
            let fence = d.create_fence(&vk::FenceCreateInfo::default(), None)?;
            let fence = guard(fence, |f| d.destroy_fence(f, None));
            {
                let work = self.work();
                d.begin_command_buffer(
                    *cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )?;
                f(*cmd);
                d.end_command_buffer(*cmd)?;
                d.queue_submit(
                    work.queue,
                    &[vk::SubmitInfo::default().command_buffers(&[*cmd])],
                    *fence,
                )?
            }
            Ok(d.wait_for_fences(&[*fence], true, u64::MAX)?)
        }
    }
    fn allocate(
        &self,
        req: vk::MemoryRequirements,
        flags: vk::MemoryPropertyFlags,
    ) -> Result<vk::DeviceMemory> {
        unsafe {
            let props = self
                .instance
                .get_physical_device_memory_properties(self.physical);
            let index = (0..props.memory_type_count)
                .find(|i| {
                    req.memory_type_bits & (1 << i) != 0
                        && props.memory_types[*i as usize]
                            .property_flags
                            .contains(flags)
                })
                .context("no suitable Vulkan memory")?;
            Ok(self.device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(index),
                None,
            )?)
        }
    }
}
const FORMAT: vk::Format = vk::Format::R8G8B8A8_UNORM;
const BGRA: vk::Format = vk::Format::B8G8R8A8_UNORM;
const DMA: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::DMA_BUF_EXT;
const DRM: vk::ImageTiling = vk::ImageTiling::DRM_FORMAT_MODIFIER_EXT;
impl Gpu {
    pub fn feedback(&self) -> Result<Option<DmabufFeedback>> {
        if !self.dma {
            return Ok(None);
        }
        unsafe {
            let mut drm = vk::PhysicalDeviceDrmPropertiesEXT::default();
            self.instance.get_physical_device_properties2(
                self.physical,
                &mut vk::PhysicalDeviceProperties2::default().push_next(&mut drm),
            );
            if drm.has_render == 0 {
                return Ok(None);
            }
            let dev = libc::makedev(drm.render_major as _, drm.render_minor as _);
            let mut formats = vec![];
            for (format, codes) in [
                (BGRA, [Fourcc::Argb8888, Fourcc::Xrgb8888]),
                (FORMAT, [Fourcc::Abgr8888, Fourcc::Xbgr8888]),
            ] {
                let mut list = vk::DrmFormatModifierPropertiesListEXT::default();
                let query = |list: &mut vk::DrmFormatModifierPropertiesListEXT| {
                    self.instance.get_physical_device_format_properties2(
                        self.physical,
                        format,
                        &mut vk::FormatProperties2::default().push_next(list),
                    )
                };
                query(&mut list);
                let mut mods = vec![
                    vk::DrmFormatModifierPropertiesEXT::default();
                    list.drm_format_modifier_count as usize
                ];
                list.p_drm_format_modifier_properties = mods.as_mut_ptr();
                query(&mut list);
                for m in mods {
                    if m.drm_format_modifier_plane_count != 1
                        || !m.drm_format_modifier_tiling_features.contains(
                            vk::FormatFeatureFlags::SAMPLED_IMAGE_FILTER_LINEAR
                                | vk::FormatFeatureFlags::SAMPLED_IMAGE,
                        )
                    {
                        continue;
                    }
                    let mut modifier = vk::PhysicalDeviceImageDrmFormatModifierInfoEXT::default()
                        .drm_format_modifier(m.drm_format_modifier);
                    let mut ext =
                        vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(DMA);
                    let info = vk::PhysicalDeviceImageFormatInfo2::default()
                        .ty(vk::ImageType::TYPE_2D)
                        .format(format)
                        .usage(Usage::SAMPLED)
                        .tiling(DRM)
                        .push_next(&mut modifier)
                        .push_next(&mut ext);
                    let mut props = vk::ExternalImageFormatProperties::default();
                    if self
                        .instance
                        .get_physical_device_image_format_properties2(
                            self.physical,
                            &info,
                            &mut vk::ImageFormatProperties2::default().push_next(&mut props),
                        )
                        .is_ok()
                        && props
                            .external_memory_properties
                            .external_memory_features
                            .contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE)
                    {
                        formats.extend(codes.map(|code| Format {
                            code,
                            modifier: Modifier::from(m.drm_format_modifier),
                        }))
                    }
                }
            }
            eprintln!(
                "DMA-BUF renderD{}: {} format/modifier pairs",
                drm.render_minor,
                formats.len()
            );
            if formats.is_empty() {
                return Ok(None);
            }
            Ok(Some(DmabufFeedbackBuilder::new(dev, formats).build()?))
        }
    }
}
fn range() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .level_count(vk::REMAINING_MIP_LEVELS)
        .layer_count(vk::REMAINING_ARRAY_LAYERS)
}
fn layers() -> vk::ImageSubresourceLayers {
    vk::ImageSubresourceLayers::default()
        .aspect_mask(vk::ImageAspectFlags::COLOR)
        .layer_count(1)
}
pub type Imports = std::collections::HashMap<
    smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer,
    Arc<Image>,
>;
pub struct Image {
    size: [u32; 2],
    opaque: bool,
    gpu: Arc<Gpu>,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    /// The largest of its sizes alone, to be drawn into, if it has several.
    first: Option<vk::ImageView>,
    /// How many sizes there are, each half the one before, and how many
    /// pictures.
    levels: u32,
    layers: u32,
    staging: Mutex<Option<HostBuffer>>,
}
/// What an image is beyond its size and format.
#[derive(Clone, Copy)]
struct Kind<'a> {
    opaque: bool,
    usage: Usage,
    samples: vk::SampleCountFlags,
    /// Smaller and smaller sizes of it.
    levels: u32,
    /// Several pictures of one size, or one.
    layers: Option<u32>,
    dma: Option<&'a Dmabuf>,
}
/// How many sizes there are down to a single pixel.
fn levels([w, h]: [u32; 2]) -> u32 {
    w.max(h).ilog2() + 1
}
impl Kind<'_> {
    fn of(usage: Usage) -> Self {
        Self {
            opaque: false,
            usage,
            samples: vk::SampleCountFlags::TYPE_1,
            levels: 1,
            layers: None,
            dma: None,
        }
    }
}
impl Drop for Image {
    fn drop(&mut self) {
        unsafe {
            let d = &self.gpu.device;
            for view in [Some(self.view), self.first].into_iter().flatten() {
                d.destroy_image_view(view, None)
            }
            d.destroy_image(self.image, None);
            d.free_memory(self.memory, None);
        }
    }
}
impl Image {
    fn new(g: &Arc<Gpu>, size: [u32; 2], format: vk::Format, kind: Kind) -> Result<Self> {
        let Kind {
            opaque,
            usage,
            samples,
            levels,
            layers,
            dma,
        } = kind;
        let d = &g.device;
        let mut t = Self {
            size,
            opaque,
            gpu: g.clone(),
            image: Default::default(),
            memory: Default::default(),
            view: Default::default(),
            first: None,
            levels,
            layers: layers.unwrap_or(1),
            staging: Default::default(),
        };
        let info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D {
                width: size[0],
                height: size[1],
                depth: 1,
            })
            .mip_levels(levels)
            .array_layers(t.layers)
            .samples(samples)
            .usage(usage);
        unsafe {
            if let Some(b) = dma {
                anyhow::ensure!(g.dma && b.num_planes() == 1, "unsupported DMA-BUF");
                let planes = [vk::SubresourceLayout::default()
                    .row_pitch(b.strides().next().unwrap() as _)
                    .offset(b.offsets().next().unwrap() as _)];
                let mut modifier = vk::ImageDrmFormatModifierExplicitCreateInfoEXT::default()
                    .drm_format_modifier(b.format().modifier.into())
                    .plane_layouts(&planes);
                let mut ext = vk::ExternalMemoryImageCreateInfo::default().handle_types(DMA);
                t.image = d.create_image(
                    &info
                        .tiling(DRM)
                        .push_next(&mut modifier)
                        .push_next(&mut ext),
                    None,
                )?;
                let req = d.get_image_memory_requirements(t.image);
                let fd = b.handles().next().unwrap().try_clone_to_owned()?;
                let external = ash::khr::external_memory_fd::Device::new(&g.instance, d);
                let mut props = vk::MemoryFdPropertiesKHR::default();
                external.get_memory_fd_properties(DMA, fd.as_raw_fd(), &mut props)?;
                let index = (req.memory_type_bits & props.memory_type_bits).trailing_zeros();
                anyhow::ensure!(index < 32, "incompatible DMA-BUF memory");
                let mut import = vk::ImportMemoryFdInfoKHR::default()
                    .handle_type(DMA)
                    .fd(fd.as_raw_fd());
                let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(t.image);
                t.memory = d.allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(req.size)
                        .memory_type_index(index)
                        .push_next(&mut import)
                        .push_next(&mut dedicated),
                    None,
                )?;
                let _ = fd.into_raw_fd();
            } else {
                t.image = d.create_image(&info, None)?;
                t.memory = g.allocate(
                    d.get_image_memory_requirements(t.image),
                    vk::MemoryPropertyFlags::DEVICE_LOCAL,
                )?;
            }
            d.bind_image_memory(t.image, t.memory, 0)?;
            let mut components = vk::ComponentMapping::default();
            if opaque {
                components.a = vk::ComponentSwizzle::ONE
            }
            let depth = usage.contains(Usage::DEPTH_STENCIL_ATTACHMENT);
            let all = range().aspect_mask(if depth {
                vk::ImageAspectFlags::DEPTH
            } else {
                vk::ImageAspectFlags::COLOR
            });
            let view = vk::ImageViewCreateInfo::default()
                .image(t.image)
                .view_type(if layers.is_some() {
                    vk::ImageViewType::TYPE_2D_ARRAY
                } else {
                    vk::ImageViewType::TYPE_2D
                })
                .format(format)
                .components(components);
            t.view = d.create_image_view(&view.subresource_range(all), None)?;
            if levels > 1 && usage.contains(Usage::STORAGE) {
                let one = view.subresource_range(all.level_count(1));
                t.first = Some(d.create_image_view(&one, None)?)
            }
        }
        Ok(t)
    }
    pub fn import(g: &Arc<Gpu>, b: &Dmabuf) -> Result<Self> {
        let code = b.format().code;
        let format = match code {
            Fourcc::Argb8888 | Fourcc::Xrgb8888 => BGRA,
            Fourcc::Abgr8888 | Fourcc::Xbgr8888 => FORMAT,
            _ => anyhow::bail!("unsupported format"),
        };
        Self::new(
            g,
            [b.width() as _, b.height() as _],
            format,
            Kind {
                opaque: matches!(code, Fourcc::Xrgb8888 | Fourcc::Xbgr8888),
                dma: Some(b),
                ..Kind::of(Usage::SAMPLED)
            },
        )
    }
    /// Pictures of one size as RGBA, `repeated` side by side in an array, with
    /// smaller sizes to see them at. For a thread of its own: it waits.
    pub fn pictures(
        g: &Arc<Gpu>,
        size: [u32; 2],
        pictures: &[Vec<u8>],
        repeated: bool,
    ) -> Result<Arc<Self>> {
        let bytes = size[0] as usize * size[1] as usize * 4;
        anyhow::ensure!(
            !pictures.is_empty() && pictures.iter().all(|p| p.len() == bytes),
            "invalid pictures"
        );
        anyhow::ensure!(repeated || pictures.len() == 1, "one picture has no layers");
        let count = pictures.len() as u32;
        let image = Self::new(
            g,
            size,
            FORMAT,
            Kind {
                levels: if repeated { levels(size) } else { 1 },
                layers: repeated.then_some(count),
                ..Kind::of(Usage::TRANSFER_SRC | Usage::TRANSFER_DST | Usage::SAMPLED)
            },
        )?;
        let store = HostBuffer::new(
            g,
            (bytes * pictures.len()) as u64,
            vk::BufferUsageFlags::TRANSFER_SRC,
            Default::default(),
        )?;
        store.map(|to| {
            for (i, p) in pictures.iter().enumerate() {
                unsafe { std::ptr::copy_nonoverlapping(p.as_ptr(), to.add(i * bytes), bytes) }
            }
        })?;
        g.once(|cmd| {
            let copied = (Layout::TRANSFER_DST_OPTIMAL, Access::TRANSFER_WRITE, IGN);
            image.barrier(cmd, UNDEFINED, copied);
            let copy = vk::BufferImageCopy::default()
                .image_subresource(layers().layer_count(count))
                .image_extent(vk::Extent3D {
                    width: size[0],
                    height: size[1],
                    depth: 1,
                });
            unsafe {
                (g.device).cmd_copy_buffer_to_image(
                    cmd,
                    store.buffer,
                    image.image,
                    copied.0,
                    &[copy],
                )
            }
            image.shrink(cmd, copied)
        })?;
        Ok(Arc::new(image))
    }
    /// Draw every smaller size from the largest, which was left as `from`.
    /// All of it can be copied from afterwards.
    fn shrink(&self, cmd: vk::CommandBuffer, from: State) {
        let level = |k| range().base_mip_level(k).level_count(1);
        self.barrier_of(cmd, level(0), from, TRANSFER);
        let corner = |k: u32| vk::Offset3D {
            x: (self.size[0] >> k).max(1) as i32,
            y: (self.size[1] >> k).max(1) as i32,
            z: 1,
        };
        let part = |k| layers().mip_level(k).layer_count(self.layers);
        for k in 1..self.levels {
            let drawn = (Layout::TRANSFER_DST_OPTIMAL, Access::TRANSFER_WRITE, IGN);
            self.barrier_of(cmd, level(k), UNDEFINED, drawn);
            let blit = vk::ImageBlit::default()
                .src_subresource(part(k - 1))
                .src_offsets([vk::Offset3D::default(), corner(k - 1)])
                .dst_subresource(part(k))
                .dst_offsets([vk::Offset3D::default(), corner(k)]);
            unsafe {
                self.gpu.device.cmd_blit_image(
                    cmd,
                    self.image,
                    TRANSFER.0,
                    self.image,
                    drawn.0,
                    &[blit],
                    vk::Filter::LINEAR,
                )
            }
            self.barrier_of(cmd, level(k), drawn, TRANSFER)
        }
    }
    fn barrier(&self, cmd: vk::CommandBuffer, from: State, to: State) {
        self.barrier_of(cmd, range(), from, to)
    }
    fn barrier_of(
        &self,
        cmd: vk::CommandBuffer,
        part: vk::ImageSubresourceRange,
        from: State,
        to: State,
    ) {
        unsafe {
            self.gpu.device.cmd_pipeline_barrier(
                cmd,
                Stage::ALL_COMMANDS,
                Stage::ALL_COMMANDS,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[vk::ImageMemoryBarrier::default()
                    .image(self.image)
                    .subresource_range(part)
                    .old_layout(from.0)
                    .src_access_mask(from.1)
                    .src_queue_family_index(from.2)
                    .new_layout(to.0)
                    .dst_access_mask(to.1)
                    .dst_queue_family_index(to.2)],
            )
        }
    }
    fn shm(
        g: &Arc<Gpu>,
        layer: &Layer,
        cmd: vk::CommandBuffer,
        previous: Option<&Arc<Self>>,
    ) -> Result<Arc<Self>> {
        with_buffer_contents(&layer.buffer, |base, len, b| -> Result<Arc<Self>> {
            let (w, h, stride, offset) = (
                usize::try_from(b.width)?,
                usize::try_from(b.height)?,
                usize::try_from(b.stride)?,
                usize::try_from(b.offset)?,
            );
            let row = w * 4;
            anyhow::ensure!(
                matches!(
                    b.format,
                    wl_shm::Format::Argb8888 | wl_shm::Format::Xrgb8888
                ) && w > 0
                    && h > 0
                    && stride >= row
                    && offset + stride * (h - 1) + row <= len,
                "invalid shm"
            );
            let size = [w as u32, h as u32];
            let opaque = b.format == wl_shm::Format::Xrgb8888;
            unsafe {
                // The panel fence has retired. Reuse both allocations across shm swaps.
                let t = if let Some(old) = previous.filter(|i| {
                    unpoisoned(i.staging.lock()).is_some() && i.size == size && i.opaque == opaque
                }) {
                    old.clone()
                } else {
                    let image = Self::new(
                        g,
                        size,
                        BGRA,
                        Kind {
                            opaque,
                            ..Kind::of(Usage::TRANSFER_DST | Usage::SAMPLED)
                        },
                    )?;
                    Arc::new(image)
                };
                t.upload(cmd, base.add(offset), stride, READ)?;
                Ok(t)
            }
        })
        .map_err(|e| anyhow::anyhow!("{e:?}"))?
    }
}
type State = (Layout, Access, u32);
const TRANSFER: State = (Layout::TRANSFER_SRC_OPTIMAL, Access::TRANSFER_READ, IGN);
const UNDEFINED: State = (Layout::UNDEFINED, Access::empty(), IGN);
const IGN: u32 = vk::QUEUE_FAMILY_IGNORED;
const READ: (Layout, Access, u32) = (Layout::SHADER_READ_ONLY_OPTIMAL, Access::SHADER_READ, IGN);
struct Source {
    image: Arc<Image>,
    surface: WlSurface,
    commit: CommitCounter,
    buffer: Buffer,
}
pub struct Texture {
    gpu: Arc<Gpu>,
    pub size: [u32; 2],
    target: Arc<Image>,
    inputs: Vec<Arc<Image>>,
    initialized: bool,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
    copy_fence: Option<vk::Fence>,
    pending: bool,
    sources: Vec<Source>,
}
impl Drop for Texture {
    fn drop(&mut self) {
        unsafe {
            let d = &self.gpu.device;
            if self.pending {
                let _ = d.wait_for_fences(&[self.copy_fence.unwrap_or(self.fence)], true, u64::MAX);
            }
            if let Some(f) = self.copy_fence {
                d.destroy_fence(f, None)
            }
            d.destroy_fence(self.fence, None);
            d.free_command_buffers(self.gpu.work().pool, &[self.cmd]);
        }
    }
}
impl Texture {
    pub fn new(g: &Arc<Gpu>, size: [u32; 2]) -> Result<Self> {
        Self::sized(g, size, 1)
    }
    /// One of this size on the same GPU.
    pub fn another(&self, size: [u32; 2]) -> Result<Self> {
        Self::new(&self.gpu, size)
    }
    /// One that has itself in smaller sizes too, whenever it is drawn.
    pub fn shrinking(g: &Arc<Gpu>, size: [u32; 2]) -> Result<Self> {
        Self::sized(g, size, levels(size))
    }
    fn sized(g: &Arc<Gpu>, size: [u32; 2], levels: u32) -> Result<Self> {
        let usage = Usage::STORAGE
            | Usage::TRANSFER_SRC
            | Usage::TRANSFER_DST
            | Usage::SAMPLED
            | Usage::COLOR_ATTACHMENT;
        let kind = Kind {
            levels,
            ..Kind::of(usage)
        };
        let target = Image::new(g, size, FORMAT, kind)?;
        unsafe {
            let cmd = g.command_buffer()?;
            let fence = g
                .device
                .create_fence(&vk::FenceCreateInfo::default(), None)?;
            Ok(Self {
                gpu: g.clone(),
                size,
                target: Arc::new(target),
                inputs: vec![],
                initialized: false,
                cmd,
                fence,
                copy_fence: None,
                pending: false,
                sources: vec![],
            })
        }
    }
    pub fn ready(&mut self) -> Result<bool> {
        if self.pending
            && !unsafe {
                self.gpu
                    .device
                    .get_fence_status(self.copy_fence.unwrap_or(self.fence))?
            }
        {
            return Ok(false);
        }
        if let Some(f) = self.copy_fence.take() {
            unsafe { self.gpu.device.destroy_fence(f, None) }
        }
        self.pending = false;
        Ok(true)
    }
    /// Blocks until the GPU, and SteamVR's copy, are done with this texture.
    pub fn wait(&mut self) -> Result<()> {
        if self.pending {
            let fence = self.copy_fence.unwrap_or(self.fence);
            unsafe { self.gpu.device.wait_for_fences(&[fence], true, u64::MAX)? }
        }
        self.ready().map(drop)
    }
    /// Make `textures` readable by this recording's shaders, and keep their
    /// images until it has run. `sampled` hands them back.
    fn sample<'a>(
        &mut self,
        cmd: vk::CommandBuffer,
        images: impl IntoIterator<Item = &'a Arc<Image>>,
    ) -> Result<()> {
        for i in images {
            anyhow::ensure!(Arc::ptr_eq(&i.gpu, &self.gpu), "invalid texture input");
            // Bindings may alias. Only transition each distinct image once.
            if self.inputs.iter().any(|p| Arc::ptr_eq(p, i)) {
                continue;
            }
            i.barrier(cmd, TRANSFER, READ);
            self.inputs.push(i.clone())
        }
        Ok(())
    }
    /// The picture as another recording's input, which it has to have.
    fn input(&self) -> Result<&Arc<Image>> {
        anyhow::ensure!(self.initialized, "invalid texture input");
        Ok(&self.target)
    }
    fn sampled(&self, cmd: vk::CommandBuffer) {
        for i in &self.inputs {
            i.barrier(cmd, READ, TRANSFER)
        }
    }

    // A recorded texture always ends in TRANSFER_SRC. Hold sampled images
    // through our fence, even if their owning surface is retired first.
    fn record(&mut self, f: impl FnOnce(&mut Self, vk::CommandBuffer) -> Result<()>) -> Result<()> {
        anyhow::ensure!(self.ready()?, "texture still in flight");
        let g = self.gpu.clone();
        let d = &g.device;
        let cmd = self.cmd;
        self.inputs.clear();
        // Held from the first command to the submission.
        let work = g.work();
        unsafe {
            d.reset_command_buffer(cmd, Default::default())?;
            d.begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            f(self, cmd)?;
            d.end_command_buffer(cmd)?;
            d.reset_fences(&[self.fence])?;
            d.queue_submit(
                work.queue,
                &[vk::SubmitInfo::default().command_buffers(&[cmd])],
                self.fence,
            )?;
            self.pending = true;
            self.initialized = true;
        }
        Ok(())
    }
    fn dispatch(&self, k: Kernel, images: &[&Image], params: &[u32], size: [u32; 2]) -> Result<()> {
        anyhow::ensure!(
            images.len() == k.inputs as usize && std::mem::size_of_val(params) == k.bytes as usize,
            "invalid kernel arguments"
        );
        let g = &self.gpu;
        let p = g.pipeline(k)?;
        let d = &g.device;
        let cmd = self.cmd;
        let mut infos = vec![
            vk::DescriptorImageInfo::default()
                .image_view(self.target.first.unwrap_or(self.target.view))
                .image_layout(Layout::GENERAL),
        ];
        infos.extend(images.iter().map(|i| {
            vk::DescriptorImageInfo::default()
                .image_view(i.view)
                .image_layout(READ.0)
                .sampler(g.sampler)
        }));
        let writes: Vec<_> = infos
            .iter()
            .enumerate()
            .map(|(i, v)| {
                vk::WriteDescriptorSet::default()
                    .dst_binding(i as u32)
                    .descriptor_type(if i == 0 {
                        vk::DescriptorType::STORAGE_IMAGE
                    } else {
                        vk::DescriptorType::COMBINED_IMAGE_SAMPLER
                    })
                    .image_info(std::slice::from_ref(v))
            })
            .collect();
        let bytes: Vec<_> = params.iter().flat_map(|x| x.to_ne_bytes()).collect();
        unsafe {
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, p.pipeline);
            g.push.cmd_push_descriptor_set(
                cmd,
                vk::PipelineBindPoint::COMPUTE,
                p.layout,
                0,
                &writes,
            );
            if !bytes.is_empty() {
                d.cmd_push_constants(cmd, p.layout, vk::ShaderStageFlags::COMPUTE, 0, &bytes)
            }
            d.cmd_dispatch(cmd, size[0].div_ceil(8), size[1].div_ceil(8), 1);
        }
        Ok(())
    }
    pub fn run(&mut self, k: Kernel, inputs: &[&Texture], params: &[u32]) -> Result<()> {
        let images = (inputs.iter())
            .map(|i| i.input())
            .collect::<Result<Vec<_>>>()?;
        self.draw(k, &images, params)
    }
    /// The same from pictures that no texture draws.
    pub fn draw(&mut self, k: Kernel, images: &[&Arc<Image>], params: &[u32]) -> Result<()> {
        self.record(|t, cmd| {
            let output = (Layout::GENERAL, Access::SHADER_WRITE, IGN);
            t.target.barrier(cmd, UNDEFINED, output);
            t.sample(cmd, images.iter().copied())?;
            t.dispatch(
                k,
                &images.iter().map(|i| i.as_ref()).collect::<Vec<_>>(),
                params,
                t.size,
            )?;
            t.sampled(cmd);
            t.target.shrink(cmd, output);
            Ok(())
        })
    }
    /// Draw a part of the picture, which `k` is told the place of, and keep
    /// the rest of it. It has to have been drawn whole before.
    pub fn fill(&mut self, k: Kernel, params: &[u32], part: [u32; 2]) -> Result<()> {
        anyhow::ensure!(self.initialized, "nothing to add to");
        self.record(|t, cmd| {
            let state = Access::SHADER_READ | Access::SHADER_WRITE;
            let output = (Layout::GENERAL, state, IGN);
            t.target.barrier(cmd, TRANSFER, output);
            t.dispatch(k, &[], params, part)?;
            t.target.barrier(cmd, output, TRANSFER);
            Ok(())
        })
    }
    /// Black, and wholly transparent.
    pub fn clear(&mut self) -> Result<()> {
        self.record(|t, cmd| {
            let output = (Layout::TRANSFER_DST_OPTIMAL, Access::TRANSFER_WRITE, IGN);
            t.target.barrier(cmd, UNDEFINED, output);
            unsafe {
                t.gpu.device.cmd_clear_color_image(
                    cmd,
                    t.target.image,
                    output.0,
                    &Default::default(),
                    &[range()],
                )
            }
            t.target.barrier(cmd, output, TRANSFER);
            Ok(())
        })
    }
    pub fn upload(&mut self, rgba: &[u8]) -> Result<()> {
        let row = self.size[0] as usize * 4;
        anyhow::ensure!(
            rgba.len() == row * self.size[1] as usize,
            "invalid texture size"
        );
        self.record(|t, cmd| t.target.upload(cmd, rgba.as_ptr(), row, TRANSFER))
    }
    pub fn compose(
        &mut self,
        layers: &[Layer],
        origin: smithay::utils::Point<i32, smithay::utils::Logical>,
        imports: &Imports,
    ) -> Result<()> {
        self.record(|t, cmd| {
            let g = &t.gpu;
            let d = &g.device;
            unsafe {
                let output = (
                    Layout::GENERAL,
                    Access::SHADER_READ | Access::SHADER_WRITE,
                    IGN,
                );
                let clear = (Layout::TRANSFER_DST_OPTIMAL, Access::TRANSFER_WRITE, IGN);
                t.target
                    .barrier(cmd, (Layout::UNDEFINED, Access::empty(), IGN), clear);
                d.cmd_clear_color_image(
                    cmd,
                    t.target.image,
                    clear.0,
                    &vk::ClearColorValue { float32: [0.; 4] },
                    &[range()],
                );
                t.target.barrier(cmd, clear, output);
                let mut sources = vec![];
                for l in layers {
                    let r = smithay::utils::Rectangle::new(l.rect.loc - origin, l.rect.size)
                        .to_physical_precise_round::<f64, i32>(SCALE);
                    if r.size.w <= 0 || r.size.h <= 0 {
                        continue;
                    }
                    let dma = get_dmabuf(&l.buffer).ok();
                    let image = if let Some(old) = t.sources.iter().find(|s| {
                        s.surface == l.surface && s.commit == l.commit && *s.buffer == *l.buffer
                    }) {
                        old.image.clone()
                    } else if let Some(b) = dma {
                        match imports.get(&*l.buffer) {
                            Some(image) => image.clone(),
                            // A client can destroy the wl_buffer immediately after committing it.
                            None => Arc::new(Image::import(g, b)?),
                        }
                    } else {
                        Image::shm(
                            g,
                            l,
                            cmd,
                            t.sources
                                .iter()
                                .find(|s| s.surface == l.surface)
                                .map(|s| &s.image),
                        )?
                    };
                    let foreign = (
                        Layout::GENERAL,
                        Access::empty(),
                        vk::QUEUE_FAMILY_FOREIGN_EXT,
                    );
                    let local = (READ.0, READ.1, g.family);
                    if dma.is_some() {
                        image.barrier(cmd, foreign, local)
                    }
                    let params = [
                        r.loc.x as u32,
                        r.loc.y as u32,
                        r.size.w as u32,
                        r.size.h as u32,
                        (l.src.loc.x as f32).to_bits(),
                        (l.src.loc.y as f32).to_bits(),
                        (l.src.size.w as f32).to_bits(),
                        (l.src.size.h as f32).to_bits(),
                        l.transform as u32,
                    ];
                    t.dispatch(
                        Kernel::new::<9>(
                            include_bytes!(concat!(env!("OUT_DIR"), "/compose.spv")),
                            1,
                        ),
                        &[&image],
                        &params,
                        [params[2], params[3]],
                    )?;
                    if dma.is_some() {
                        image.barrier(cmd, local, foreign)
                    }
                    t.target.barrier(cmd, output, output);
                    sources.push(Source {
                        image,
                        buffer: l.buffer.clone(),
                        surface: l.surface.clone(),
                        commit: l.commit,
                    });
                }
                t.target.barrier(
                    cmd,
                    output,
                    (Layout::TRANSFER_SRC_OPTIMAL, Access::TRANSFER_READ, IGN),
                );
                t.sources = sources;
            }
            Ok(())
        })
    }
    /// Hand the picture to SteamVR, which `give` does with the description
    /// it is passed. SteamVR may enqueue a copy on our queue, so the queue
    /// is ours alone meanwhile and the copy is part of the reuse fence.
    pub fn present(
        &mut self,
        give: impl FnOnce(&mut openvr_sys::VRVulkanTextureData_t) -> Result<()>,
    ) -> Result<()> {
        let g = self.gpu.clone();
        let work = g.work();
        let mut data = openvr_sys::VRVulkanTextureData_t {
            m_nImage: self.target.image.as_raw(),
            m_pDevice: g.device.handle().as_raw() as *mut _,
            m_pPhysicalDevice: g.physical.as_raw() as *mut _,
            m_pInstance: g.instance.handle().as_raw() as *mut _,
            m_pQueue: work.queue.as_raw() as *mut _,
            m_nQueueFamilyIndex: g.family,
            m_nWidth: self.size[0],
            m_nHeight: self.size[1],
            m_nFormat: FORMAT.as_raw() as u32,
            m_nSampleCount: 1,
        };
        let given = give(&mut data);
        unsafe {
            let d = &g.device;
            let after = d.create_fence(&vk::FenceCreateInfo::default(), None)?;
            if let Err(e) = d.queue_submit(work.queue, &[], after) {
                d.destroy_fence(after, None);
                return Err(e.into());
            }
            if let Some(old) = self.copy_fence.replace(after) {
                d.destroy_fence(old, None)
            }
            self.pending = true;
        }
        given
    }
    /// The picture itself, to draw with, once there is one.
    pub fn image(&self) -> Option<Arc<Image>> {
        self.initialized.then(|| self.target.clone())
    }
}
impl Texture {
    /// Read the image back. Waits for the GPU: frame rendering never does
    /// this, only tests and finished screenshots.
    pub fn pixels(&mut self) -> Result<Vec<u8>> {
        let mut read = Readback::new(&self.gpu, self.size)?;
        read.copy(self)?;
        read.wait()
    }
}
/// Brings a texture's pixels to the CPU without waiting on the GPU: `copy`
/// or `shrink` asks, and they have landed a frame or so later.
pub struct Readback {
    gpu: Arc<Gpu>,
    pub size: [u32; 2],
    store: HostBuffer,
    cmd: vk::CommandBuffer,
    fence: vk::Fence,
    /// The image being copied, kept until the copy has run.
    source: Option<Arc<Image>>,
    /// Where `shrink` draws, as BGRA.
    small: Option<Image>,
}
impl Drop for Readback {
    fn drop(&mut self) {
        unsafe {
            let d = &self.gpu.device;
            if self.source.is_some() {
                let _ = d.wait_for_fences(&[self.fence], true, u64::MAX);
            }
            d.destroy_fence(self.fence, None);
            d.free_command_buffers(self.gpu.work().pool, &[self.cmd]);
        }
    }
}
impl Readback {
    pub fn new(g: &Arc<Gpu>, size: [u32; 2]) -> Result<Self> {
        let store = HostBuffer::new(
            g,
            u64::from(size[0]) * u64::from(size[1]) * 4,
            vk::BufferUsageFlags::TRANSFER_DST,
            // The CPU reads it, which is slow from any other memory.
            vk::MemoryPropertyFlags::HOST_CACHED,
        )?;
        unsafe {
            let cmd = g.command_buffer()?;
            let fence = g
                .device
                .create_fence(&vk::FenceCreateInfo::default(), None)
                .inspect_err(|_| g.device.free_command_buffers(g.work().pool, &[cmd]))?;
            Ok(Self {
                gpu: g.clone(),
                size,
                store,
                cmd,
                fence,
                source: None,
                small: None,
            })
        }
    }
    /// A copy is on its way and the next has to wait for `land`.
    pub fn busy(&self) -> bool {
        self.source.is_some()
    }
    /// Copy what `t` holds once everything recorded for it so far has run.
    pub fn copy(&mut self, t: &Texture) -> Result<()> {
        anyhow::ensure!(t.size == self.size, "invalid readback");
        self.ask(t, |_| Ok(t.target.image))
    }
    /// Copy the part of `t` within these left, top, right and bottom pixels,
    /// at this one's size and as BGRA, which is what other apps like best.
    pub fn shrink(&mut self, t: &Texture, part: [i32; 4]) -> Result<()> {
        let [w, h] = t.size.map(|v| v as i32);
        let [l, u, r, b] = part;
        anyhow::ensure!(
            0 <= l && l < r && r <= w && 0 <= u && u < b && b <= h,
            "invalid part"
        );
        if self.small.is_none() {
            let usage = Usage::TRANSFER_SRC | Usage::TRANSFER_DST | Usage::SAMPLED;
            self.small = Some(Image::new(&self.gpu, self.size, BGRA, Kind::of(usage))?)
        }
        self.ask(t, |read| {
            let small = read.small.as_ref().expect("just made");
            let drawn = (Layout::TRANSFER_DST_OPTIMAL, Access::TRANSFER_WRITE, IGN);
            small.barrier(read.cmd, UNDEFINED, drawn);
            let corner = |x, y, z| vk::Offset3D { x, y, z };
            let [width, height] = read.size.map(|v| v as i32);
            let blit = vk::ImageBlit::default()
                .src_subresource(layers())
                .src_offsets([corner(l, u, 0), corner(r, b, 1)])
                .dst_subresource(layers())
                .dst_offsets([corner(0, 0, 0), corner(width, height, 1)]);
            unsafe {
                read.gpu.device.cmd_blit_image(
                    read.cmd,
                    t.target.image,
                    TRANSFER.0,
                    small.image,
                    drawn.0,
                    &[blit],
                    vk::Filter::LINEAR,
                )
            }
            small.barrier(read.cmd, drawn, TRANSFER);
            Ok(small.image)
        })
    }
    /// Copy the image that `from` returns, once it has recorded what goes
    /// before that.
    fn ask(&mut self, t: &Texture, from: impl FnOnce(&Self) -> Result<vk::Image>) -> Result<()> {
        anyhow::ensure!(!self.busy() && t.initialized, "invalid readback");
        let d = &self.gpu.device;
        let work = self.gpu.work();
        unsafe {
            d.reset_command_buffer(self.cmd, Default::default())?;
            d.begin_command_buffer(
                self.cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )?;
            let image = from(self)?;
            let copy = vk::BufferImageCopy::default()
                .image_subresource(layers())
                .image_extent(vk::Extent3D {
                    width: self.size[0],
                    height: self.size[1],
                    depth: 1,
                });
            d.cmd_copy_image_to_buffer(self.cmd, image, TRANSFER.0, self.store.buffer, &[copy]);
            d.end_command_buffer(self.cmd)?;
            d.reset_fences(&[self.fence])?;
            d.queue_submit(
                work.queue,
                &[vk::SubmitInfo::default().command_buffers(&[self.cmd])],
                self.fence,
            )?;
        }
        self.source = Some(t.target.clone());
        Ok(())
    }
    fn wait(&mut self) -> Result<Vec<u8>> {
        self.land()?;
        self.store.read()
    }
    /// Wait until the GPU has made the copy. Never on the frame thread.
    pub fn land(&mut self) -> Result<()> {
        if self.busy() {
            unsafe {
                self.gpu
                    .device
                    .wait_for_fences(&[self.fence], true, u64::MAX)?
            }
            self.source = None
        }
        Ok(())
    }
    /// Read the pixels where they are, once they have landed.
    pub fn read<T>(&self, f: impl FnOnce(&[u8]) -> T) -> Result<T> {
        anyhow::ensure!(!self.busy(), "still in flight");
        (self.store).map(|p| f(unsafe { std::slice::from_raw_parts(p, self.store.len) }))
    }
}

#[derive(Clone, Copy, Hash, Eq, PartialEq)]
pub struct Kernel {
    code: &'static [u8],
    inputs: u32,
    bytes: u32,
}
impl Kernel {
    pub const fn new<const N: usize>(code: &'static [u8], inputs: u32) -> Self {
        Self {
            code,
            inputs,
            bytes: size_of::<[u32; N]>() as u32,
        }
    }
}
#[derive(Clone, Copy)]
struct Pipeline {
    pipeline: vk::Pipeline,
    layout: vk::PipelineLayout,
    set: vk::DescriptorSetLayout,
}
impl Gpu {
    fn pipeline(&self, k: Kernel) -> Result<Pipeline> {
        if let Some(p) = unpoisoned(self.kernels.lock()).get(&k) {
            return Ok(*p);
        }
        let device = &self.device;
        unsafe {
            let binding = |n, t| {
                vk::DescriptorSetLayoutBinding::default()
                    .binding(n)
                    .descriptor_count(1)
                    .descriptor_type(t)
                    .stage_flags(vk::ShaderStageFlags::COMPUTE)
            };
            let bindings: Vec<_> = std::iter::once(binding(0, vk::DescriptorType::STORAGE_IMAGE))
                .chain(
                    (1..=k.inputs).map(|n| binding(n, vk::DescriptorType::COMBINED_IMAGE_SAMPLER)),
                )
                .collect();
            let set = device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default()
                    .flags(vk::DescriptorSetLayoutCreateFlags::PUSH_DESCRIPTOR_KHR)
                    .bindings(&bindings),
                None,
            )?;
            let set = guard(set, |v| device.destroy_descriptor_set_layout(v, None));
            let constants = [vk::PushConstantRange::default()
                .stage_flags(vk::ShaderStageFlags::COMPUTE)
                .size(k.bytes)];
            // A kernel may take no parameters.
            let constants = &constants[..(k.bytes > 0) as usize];
            let layout = device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&[*set])
                    .push_constant_ranges(constants),
                None,
            )?;
            let layout = guard(layout, |v| device.destroy_pipeline_layout(v, None));
            let compile = |bytes: &[u8]| -> Result<vk::Pipeline> {
                let code = ash::util::read_spv(&mut std::io::Cursor::new(bytes))?;
                let shader = device.create_shader_module(
                    &vk::ShaderModuleCreateInfo::default().code(&code),
                    None,
                )?;
                let shader = guard(shader, |v| device.destroy_shader_module(v, None));
                let pipeline = device
                    .create_compute_pipelines(
                        vk::PipelineCache::null(),
                        &[vk::ComputePipelineCreateInfo::default()
                            .layout(*layout)
                            .stage(
                                vk::PipelineShaderStageCreateInfo::default()
                                    .module(*shader)
                                    .name(c"main")
                                    .stage(vk::ShaderStageFlags::COMPUTE),
                            )],
                        None,
                    )
                    .map_err(|(_, e)| e)?[0];

                Ok(pipeline)
            };

            let p = Pipeline {
                pipeline: compile(k.code)?,
                layout: ScopeGuard::into_inner(layout),
                set: ScopeGuard::into_inner(set),
            };
            unpoisoned(self.kernels.lock()).insert(k, p);
            Ok(p)
        }
    }
}

/// A buffer the CPU can read and write.
struct HostBuffer {
    gpu: Arc<Gpu>,
    buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    len: usize,
}
impl Drop for HostBuffer {
    fn drop(&mut self) {
        unsafe {
            self.gpu.device.destroy_buffer(self.buffer, None);
            self.gpu.device.free_memory(self.memory, None)
        }
    }
}
impl HostBuffer {
    /// In memory of a kind that `better` names, where there is such.
    fn new(
        g: &Arc<Gpu>,
        len: u64,
        usage: vk::BufferUsageFlags,
        better: vk::MemoryPropertyFlags,
    ) -> Result<Self> {
        let d = &g.device;
        unsafe {
            let mut b = Self {
                gpu: g.clone(),
                buffer: d.create_buffer(
                    &vk::BufferCreateInfo::default().size(len).usage(usage),
                    None,
                )?,
                memory: Default::default(),
                len: len as usize,
            };
            let needs = d.get_buffer_memory_requirements(b.buffer);
            let must =
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
            b.memory = g
                .allocate(needs, must | better)
                .or_else(|_| g.allocate(needs, must))?;
            d.bind_buffer_memory(b.buffer, b.memory, 0)?;
            Ok(b)
        }
    }
    /// Run `f` on the mapped bytes.
    fn map<T>(&self, f: impl FnOnce(*mut u8) -> T) -> Result<T> {
        let d = &self.gpu.device;
        unsafe {
            let ptr = d.map_memory(self.memory, 0, vk::WHOLE_SIZE, Default::default())?;
            let out = f(ptr.cast());
            d.unmap_memory(self.memory);
            Ok(out)
        }
    }
    fn read(&self) -> Result<Vec<u8>> {
        self.map(|p| unsafe { std::slice::from_raw_parts(p, self.len).to_vec() })
    }
    fn write(&self, bytes: &[u8]) -> Result<()> {
        anyhow::ensure!(bytes.len() <= self.len, "buffer too small");
        self.map(|p| unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len()) })
    }
}
impl Image {
    // Caller supplies height readable rows and retires the previous upload.
    fn upload(
        &self,
        cmd: vk::CommandBuffer,
        base: *const u8,
        stride: usize,
        end: State,
    ) -> Result<()> {
        let t = self;
        let g = &self.gpu;
        let d = &g.device;
        let [w, h] = self.size.map(|n| n as usize);
        let row = w * 4;
        let mut slot = unpoisoned(self.staging.lock());
        unsafe {
            if slot.is_none() {
                *slot = Some(HostBuffer::new(
                    g,
                    (row * h) as _,
                    vk::BufferUsageFlags::TRANSFER_SRC,
                    Default::default(),
                )?);
            }
            let stage = slot.as_ref().unwrap();
            stage.map(|ptr| {
                for y in 0..h {
                    std::ptr::copy_nonoverlapping(base.add(y * stride), ptr.add(y * row), row)
                }
            })?;
            let copy = (Layout::TRANSFER_DST_OPTIMAL, Access::TRANSFER_WRITE, IGN);
            t.barrier(cmd, (Layout::UNDEFINED, Access::empty(), IGN), copy);
            d.cmd_copy_buffer_to_image(
                cmd,
                stage.buffer,
                t.image,
                copy.0,
                &[vk::BufferImageCopy::default()
                    .image_subresource(layers())
                    .image_extent(vk::Extent3D {
                        width: w as _,
                        height: h as _,
                        depth: 1,
                    })],
            );
            t.barrier(cmd, copy, end);
            Ok(())
        }
    }
}
