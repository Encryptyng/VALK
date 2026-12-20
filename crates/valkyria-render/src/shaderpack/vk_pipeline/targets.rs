//! Vulkan render targets (`OwnedImage`), memory/layout synchronization helpers,
//! descriptor set / framebuffer caches, and static shaderpack texture uploads.

use super::VkShaderPackRuntime;
use crate::shaderpack::{BufferConfig, MAX_COLORTEX, ShaderProgramId};
use ash::vk;

/// Builds a `vk::ImageMemoryBarrier` with `QUEUE_FAMILY_IGNORED` and a single array layer.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn image_barrier(
    image: vk::Image,
    aspect_mask: vk::ImageAspectFlags,
    base_mip_level: u32,
    level_count: u32,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    src_access_mask: vk::AccessFlags,
    dst_access_mask: vk::AccessFlags,
) -> vk::ImageMemoryBarrier<'static> {
    vk::ImageMemoryBarrier::default()
        .src_access_mask(src_access_mask)
        .dst_access_mask(dst_access_mask)
        .old_layout(old_layout)
        .new_layout(new_layout)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask,
            base_mip_level,
            level_count,
            base_array_layer: 0,
            layer_count: 1,
        })
}

/// Owned 2D Vulkan image + device memory + image view for shaderpack render targets & textures.
pub(super) struct OwnedImage {
    pub(super) image: vk::Image,
    pub(super) memory: vk::DeviceMemory,
    /// Sampling view (covers all `mip_levels`).
    pub(super) view: vk::ImageView,
    /// Framebuffer attachment view (covers mip 0 only; equals `view` when `mip_levels == 1`).
    pub(super) fb_view: vk::ImageView,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) mip_levels: u32,
    pub(super) is_depth: bool,
    pub(super) layout: vk::ImageLayout,
}

impl OwnedImage {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn create(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        width: u32,
        height: u32,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        is_depth: bool,
    ) -> Result<Self, String> {
        Self::create_mipmapped(device, mem_props, width, height, 1, format, usage, is_depth)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn create_mipmapped(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        width: u32,
        height: u32,
        mip_levels: u32,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        is_depth: bool,
    ) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        let mips = mip_levels.max(1);
        let img_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D {
                width: w,
                height: h,
                depth: 1,
            })
            .mip_levels(mips)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let image = unsafe {
            device
                .create_image(&img_info, None)
                .map_err(|e| format!("shaderpack create_image({w}x{h} mips={mips}, {format:?}): {e:?}"))?
        };
        let req = unsafe { device.get_image_memory_requirements(image) };
        let mem_type = find_mem_type(
            mem_props,
            req.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )
        .or_else(|| {
            find_mem_type(
                mem_props,
                req.memory_type_bits,
                vk::MemoryPropertyFlags::empty(),
            )
        })
        .ok_or_else(|| "shaderpack: no compatible memory type for image".to_string())?;
        let memory = unsafe {
            device
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(req.size)
                        .memory_type_index(mem_type),
                    None,
                )
                .map_err(|e| format!("shaderpack alloc image memory: {e:?}"))?
        };
        unsafe {
            device
                .bind_image_memory(image, memory, 0)
                .map_err(|e| format!("shaderpack bind image memory: {e:?}"))?;
        }
        let aspect = if is_depth {
            vk::ImageAspectFlags::DEPTH
        } else {
            vk::ImageAspectFlags::COLOR
        };
        let make_view = |level_count: u32, label: &str| -> Result<vk::ImageView, String> {
            unsafe {
                device
                    .create_image_view(
                        &vk::ImageViewCreateInfo::default()
                            .image(image)
                            .view_type(vk::ImageViewType::TYPE_2D)
                            .format(format)
                            .subresource_range(vk::ImageSubresourceRange {
                                aspect_mask: aspect,
                                base_mip_level: 0,
                                level_count,
                                base_array_layer: 0,
                                layer_count: 1,
                            }),
                        None,
                    )
                    .map_err(|e| format!("shaderpack {label}: {e:?}"))
            }
        };
        let view = make_view(mips, "create_image_view")?;
        let fb_view = if mips > 1 {
            make_view(1, "create_fb_image_view")?
        } else {
            view
        };
        Ok(Self {
            image,
            memory,
            view,
            fb_view,
            width: w,
            height: h,
            mip_levels: mips,
            is_depth,
            layout: vk::ImageLayout::UNDEFINED,
        })
    }

    pub(super) fn destroy(&mut self, device: &ash::Device) {
        unsafe {
            if self.fb_view != vk::ImageView::null() && self.fb_view != self.view {
                device.destroy_image_view(self.fb_view, None);
            }
            self.fb_view = vk::ImageView::null();
            if self.view != vk::ImageView::null() {
                device.destroy_image_view(self.view, None);
                self.view = vk::ImageView::null();
            }
            if self.image != vk::Image::null() {
                device.destroy_image(self.image, None);
                self.image = vk::Image::null();
            }
            if self.memory != vk::DeviceMemory::null() {
                device.free_memory(self.memory, None);
                self.memory = vk::DeviceMemory::null();
            }
        }
    }

    pub(super) fn transition(
        &mut self,
        device: &ash::Device,
        cmd: vk::CommandBuffer,
        new_layout: vk::ImageLayout,
    ) {
        if self.layout == new_layout {
            return;
        }
        let aspect = if self.is_depth {
            vk::ImageAspectFlags::DEPTH
        } else {
            vk::ImageAspectFlags::COLOR
        };
        let (src_access, src_stage) = layout_src_sync(self.layout);
        let (dst_access, dst_stage) = layout_dst_sync(new_layout);
        let barrier = image_barrier(
            self.image,
            aspect,
            0,
            self.mip_levels,
            self.layout,
            new_layout,
            src_access,
            dst_access,
        );
        unsafe {
            device.cmd_pipeline_barrier(
                cmd,
                src_stage,
                dst_stage,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &[barrier],
            );
        }
        self.layout = new_layout;
    }
}

/// Generates hardware linear mipmap levels `1..mip_levels` in lockstep across every colortex bit
/// set in `mask`, sharing ONE pre-barrier, ONE per-level `TRANSFER -> TRANSFER` barrier, and ONE
/// finalize barrier across all mipped targets (zero heap allocations!).
pub(super) fn generate_mipmaps_batch(
    colortex: &mut [[OwnedImage; 2]; MAX_COLORTEX],
    read_side: &[u8; MAX_COLORTEX],
    mask: u16,
    device: &ash::Device,
    cmd: vk::CommandBuffer,
    dst_stage: vk::PipelineStageFlags,
) {
    let mut active = [(0usize, 0usize); MAX_COLORTEX];
    let mut active_len = 0usize;
    let mut max_mips = 1u32;
    let mut m = mask;
    while m != 0 {
        let c = m.trailing_zeros() as usize;
        m &= m - 1;
        let rs = read_side[c] as usize;
        let img = &colortex[c][rs];
        if img.mip_levels > 1 && !img.is_depth {
            active[active_len] = (c, rs);
            active_len += 1;
            max_mips = max_mips.max(img.mip_levels);
        }
    }
    if active_len == 0 {
        return;
    }
    let mut pre = [vk::ImageMemoryBarrier::default(); MAX_COLORTEX * 2];
    let mut pre_len = 0usize;
    let mut all_src_stage = vk::PipelineStageFlags::FRAGMENT_SHADER;
    for &(c, rs) in &active[..active_len] {
        let img = &colortex[c][rs];
        let (src_access, src_stage) = layout_src_sync(img.layout);
        all_src_stage |= src_stage;
        pre[pre_len] = image_barrier(
            img.image,
            vk::ImageAspectFlags::COLOR,
            0,
            1,
            img.layout,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            src_access,
            vk::AccessFlags::TRANSFER_READ,
        );
        pre_len += 1;
        pre[pre_len] = image_barrier(
            img.image,
            vk::ImageAspectFlags::COLOR,
            1,
            img.mip_levels - 1,
            vk::ImageLayout::UNDEFINED,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            vk::AccessFlags::empty(),
            vk::AccessFlags::TRANSFER_WRITE,
        );
        pre_len += 1;
    }
    unsafe {
        device.cmd_pipeline_barrier(
            cmd,
            all_src_stage,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &pre[..pre_len],
        );
    }
    let mut mid = [vk::ImageMemoryBarrier::default(); MAX_COLORTEX];
    for level in 1..max_mips {
        let mut mid_len = 0usize;
        for &(c, rs) in &active[..active_len] {
            let img = &colortex[c][rs];
            if level >= img.mip_levels {
                continue;
            }
            let mw = (img.width >> (level - 1)).max(1) as i32;
            let mh = (img.height >> (level - 1)).max(1) as i32;
            let nw = (img.width >> level).max(1) as i32;
            let nh = (img.height >> level).max(1) as i32;
            let blit = vk::ImageBlit::default()
                .src_subresource(vk::ImageSubresourceLayers {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    mip_level: level - 1,
                    base_array_layer: 0,
                    layer_count: 1,
                })
                .src_offsets([
                    vk::Offset3D { x: 0, y: 0, z: 0 },
                    vk::Offset3D { x: mw, y: mh, z: 1 },
                ])
                .dst_subresource(vk::ImageSubresourceLayers {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    mip_level: level,
                    base_array_layer: 0,
                    layer_count: 1,
                })
                .dst_offsets([
                    vk::Offset3D { x: 0, y: 0, z: 0 },
                    vk::Offset3D { x: nw, y: nh, z: 1 },
                ]);
            unsafe {
                device.cmd_blit_image(
                    cmd,
                    img.image,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    img.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[blit],
                    vk::Filter::LINEAR,
                );
            }
            if level + 1 < img.mip_levels {
                mid[mid_len] = image_barrier(
                    img.image,
                    vk::ImageAspectFlags::COLOR,
                    level,
                    1,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::AccessFlags::TRANSFER_READ,
                );
                mid_len += 1;
            }
        }
        if mid_len > 0 {
            unsafe {
                device.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &mid[..mid_len],
                );
            }
        }
    }
    let mut finalize = [vk::ImageMemoryBarrier::default(); MAX_COLORTEX * 2];
    let mut fin_len = 0usize;
    for &(c, rs) in &active[..active_len] {
        let img = &mut colortex[c][rs];
        finalize[fin_len] = image_barrier(
            img.image,
            vk::ImageAspectFlags::COLOR,
            0,
            img.mip_levels - 1,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::AccessFlags::TRANSFER_READ,
            vk::AccessFlags::SHADER_READ,
        );
        fin_len += 1;
        finalize[fin_len] = image_barrier(
            img.image,
            vk::ImageAspectFlags::COLOR,
            img.mip_levels - 1,
            1,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            vk::AccessFlags::TRANSFER_WRITE,
            vk::AccessFlags::SHADER_READ,
        );
        fin_len += 1;
        img.layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
    }
    unsafe {
        device.cmd_pipeline_barrier(
            cmd,
            vk::PipelineStageFlags::TRANSFER,
            dst_stage,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &finalize[..fin_len],
        );
    }
}

pub(super) fn layout_src_sync(
    layout: vk::ImageLayout,
) -> (vk::AccessFlags, vk::PipelineStageFlags) {
    match layout {
        vk::ImageLayout::UNDEFINED => (
            vk::AccessFlags::empty(),
            vk::PipelineStageFlags::TOP_OF_PIPE,
        ),
        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL => (
            vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
        ),
        vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL => (
            vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
        ),
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL => (
            vk::AccessFlags::SHADER_READ,
            vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::VERTEX_SHADER,
        ),
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL => (
            vk::AccessFlags::TRANSFER_READ,
            vk::PipelineStageFlags::TRANSFER,
        ),
        vk::ImageLayout::TRANSFER_DST_OPTIMAL => (
            vk::AccessFlags::TRANSFER_WRITE,
            vk::PipelineStageFlags::TRANSFER,
        ),
        _ => (
            vk::AccessFlags::MEMORY_WRITE,
            vk::PipelineStageFlags::ALL_COMMANDS,
        ),
    }
}

pub(super) fn layout_dst_sync(
    layout: vk::ImageLayout,
) -> (vk::AccessFlags, vk::PipelineStageFlags) {
    match layout {
        vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL => (
            vk::AccessFlags::COLOR_ATTACHMENT_READ | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
            vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
        ),
        vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL => (
            vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ
                | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
        ),
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL => (
            vk::AccessFlags::SHADER_READ,
            vk::PipelineStageFlags::FRAGMENT_SHADER | vk::PipelineStageFlags::VERTEX_SHADER,
        ),
        vk::ImageLayout::TRANSFER_SRC_OPTIMAL => (
            vk::AccessFlags::TRANSFER_READ,
            vk::PipelineStageFlags::TRANSFER,
        ),
        vk::ImageLayout::TRANSFER_DST_OPTIMAL => (
            vk::AccessFlags::TRANSFER_WRITE,
            vk::PipelineStageFlags::TRANSFER,
        ),
        _ => (
            vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE,
            vk::PipelineStageFlags::ALL_COMMANDS,
        ),
    }
}

pub(super) fn find_mem_type(
    props: &vk::PhysicalDeviceMemoryProperties,
    type_bits: u32,
    required: vk::MemoryPropertyFlags,
) -> Option<u32> {
    for i in 0..props.memory_type_count {
        if (type_bits & (1 << i)) != 0
            && props.memory_types[i as usize]
                .property_flags
                .contains(required)
        {
            return Some(i);
        }
    }
    None
}

pub(super) fn copy_image_2d(
    dev: &ash::Device,
    cmd: vk::CommandBuffer,
    src: &OwnedImage,
    dst: &OwnedImage,
) {
    let aspect = if src.is_depth {
        vk::ImageAspectFlags::DEPTH
    } else {
        vk::ImageAspectFlags::COLOR
    };
    let region = vk::ImageCopy::default()
        .src_subresource(vk::ImageSubresourceLayers {
            aspect_mask: aspect,
            mip_level: 0,
            base_array_layer: 0,
            layer_count: 1,
        })
        .dst_subresource(vk::ImageSubresourceLayers {
            aspect_mask: aspect,
            mip_level: 0,
            base_array_layer: 0,
            layer_count: 1,
        })
        .extent(vk::Extent3D {
            width: src.width.min(dst.width),
            height: src.height.min(dst.height),
            depth: 1,
        });
    unsafe {
        dev.cmd_copy_image(
            cmd,
            src.image,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            dst.image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[region],
        );
    }
}

pub(super) fn create_screen_depths(
    device: &ash::Device,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    w: u32,
    h: u32,
    cfg: &BufferConfig,
) -> Result<[OwnedImage; 3], String> {
    let usage = vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
        | vk::ImageUsageFlags::SAMPLED
        | vk::ImageUsageFlags::TRANSFER_SRC
        | vk::ImageUsageFlags::TRANSFER_DST;
    let (w1, h1) = if cfg.uses_depthtex1 { (w, h) } else { (1, 1) };
    let (w2, h2) = if cfg.uses_depthtex2 { (w, h) } else { (1, 1) };
    Ok([
        OwnedImage::create(device, mem_props, w, h, vk::Format::D32_SFLOAT, usage, true)?,
        OwnedImage::create(device, mem_props, w1, h1, vk::Format::D32_SFLOAT, usage, true)?,
        OwnedImage::create(device, mem_props, w2, h2, vk::Format::D32_SFLOAT, usage, true)?,
    ])
}

pub(super) fn create_screen_colortex(
    device: &ash::Device,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    w: u32,
    h: u32,
    cfg: &BufferConfig,
) -> Result<[[OwnedImage; 2]; MAX_COLORTEX], String> {
    let base_usage = vk::ImageUsageFlags::COLOR_ATTACHMENT
        | vk::ImageUsageFlags::SAMPLED
        | vk::ImageUsageFlags::TRANSFER_DST;
    let mut pairs = Vec::with_capacity(MAX_COLORTEX);
    for i in 0..MAX_COLORTEX {
        let active = i == 0 || ((cfg.colortex_active_mask >> i) & 1) != 0;
        let (sx, sy) = cfg.colortex_scale[i];
        let (iw, ih) = if active {
            (
                ((w as f32) * sx).round().max(1.0) as u32,
                ((h as f32) * sy).round().max(1.0) as u32,
            )
        } else {
            (1, 1)
        };
        let fmt_enum = cfg.colortex_formats[i];
        let fmt = fmt_enum.to_vk_format();
        let want_mips = active
            && ((cfg.colortex_mip_alloc_mask >> i) & 1) != 0
            && fmt_enum.supports_linear_blit_mips()
            && iw.max(ih) > 1;
        let mips = if want_mips {
            ((iw.max(ih) as f32).log2().floor() as u32 + 1).clamp(1, 5)
        } else {
            1
        };
        let usage = if mips > 1 {
            base_usage | vk::ImageUsageFlags::TRANSFER_SRC
        } else {
            base_usage
        };
        let a = OwnedImage::create_mipmapped(device, mem_props, iw, ih, mips, fmt, usage, false)?;
        let b = OwnedImage::create_mipmapped(device, mem_props, iw, ih, mips, fmt, usage, false)?;
        pairs.push([a, b]);
    }
    Ok(pairs.try_into().ok().expect("16 colortex pairs"))
}

pub(super) fn create_mapped_buffer(
    device: &ash::Device,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    size: u64,
    usage: vk::BufferUsageFlags,
) -> Result<(vk::Buffer, vk::DeviceMemory, *mut u8), String> {
    let buf = unsafe {
        device
            .create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(size.max(256))
                    .usage(usage)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )
            .map_err(|e| format!("shaderpack create_buffer: {e:?}"))?
    };
    let req = unsafe { device.get_buffer_memory_requirements(buf) };
    let mt = find_mem_type(
        mem_props,
        req.memory_type_bits,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
    )
    .ok_or_else(|| "shaderpack: no HOST_VISIBLE memory type".to_string())?;
    let mem = unsafe {
        device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(req.size)
                    .memory_type_index(mt),
                None,
            )
            .map_err(|e| format!("shaderpack alloc buffer memory: {e:?}"))?
    };
    unsafe {
        device
            .bind_buffer_memory(buf, mem, 0)
            .map_err(|e| format!("shaderpack bind buffer memory: {e:?}"))?;
        let ptr = device
            .map_memory(mem, 0, req.size, vk::MemoryMapFlags::empty())
            .map_err(|e| format!("shaderpack map_memory: {e:?}"))? as *mut u8;
        Ok((buf, mem, ptr))
    }
}

pub(super) fn upload_static_rgba_image(
    device: &ash::Device,
    queue: vk::Queue,
    cmd_pool: vk::CommandPool,
    mem_props: &vk::PhysicalDeviceMemoryProperties,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<OwnedImage, String> {
    let mut img = OwnedImage::create(
        device,
        mem_props,
        width,
        height,
        vk::Format::R8G8B8A8_UNORM,
        vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED,
        false,
    )?;
    let byte_len = (width as usize * height as usize * 4) as u64;
    let (staging, st_mem, st_ptr) = create_mapped_buffer(
        device,
        mem_props,
        byte_len,
        vk::BufferUsageFlags::TRANSFER_SRC,
    )?;
    unsafe {
        std::ptr::copy_nonoverlapping(rgba.as_ptr(), st_ptr, rgba.len().min(byte_len as usize));
    }

    let cmds = unsafe {
        device
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(cmd_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )
            .map_err(|e| format!("shaderpack upload cmd alloc: {e:?}"))?
    };
    let cmd = cmds[0];
    unsafe {
        device
            .begin_command_buffer(
                cmd,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .map_err(|e| format!("shaderpack upload begin cmd: {e:?}"))?;
    }
    img.transition(device, cmd, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
    let region = vk::BufferImageCopy::default()
        .image_subresource(vk::ImageSubresourceLayers {
            aspect_mask: vk::ImageAspectFlags::COLOR,
            mip_level: 0,
            base_array_layer: 0,
            layer_count: 1,
        })
        .image_extent(vk::Extent3D {
            width,
            height,
            depth: 1,
        });
    unsafe {
        device.cmd_copy_buffer_to_image(
            cmd,
            staging,
            img.image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[region],
        );
    }
    img.transition(device, cmd, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
    unsafe {
        device
            .end_command_buffer(cmd)
            .map_err(|e| format!("shaderpack upload end cmd: {e:?}"))?;
        let submit = [vk::SubmitInfo::default().command_buffers(&cmds)];
        let fence = device
            .create_fence(&vk::FenceCreateInfo::default(), None)
            .map_err(|e| format!("shaderpack upload fence: {e:?}"))?;
        device
            .queue_submit(queue, &submit, fence)
            .map_err(|e| format!("shaderpack upload submit: {e:?}"))?;
        let _ = device.wait_for_fences(&[fence], true, u64::MAX);
        device.destroy_fence(fence, None);
        device.free_command_buffers(cmd_pool, &cmds);
        device.destroy_buffer(staging, None);
        device.unmap_memory(st_mem);
        device.free_memory(st_mem, None);
    }
    Ok(img)
}

pub(super) fn generate_procedural_noisetex(res: u32) -> Vec<u8> {
    let mut out = vec![0u8; (res as usize) * (res as usize) * 4];
    let mut state: u64 = 0x517c_c1b7_2722_0a95;
    for px in out.chunks_exact_mut(4) {
        for ch in px.iter_mut() {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            *ch = (state >> 56) as u8;
        }
    }
    out
}

impl VkShaderPackRuntime {
    pub(super) fn destroy_screen_targets(&mut self) {
        unsafe {
            for (_, fb) in self.gbuf_unified_fb_cache.drain() {
                if fb != vk::Framebuffer::null() {
                    self.device.destroy_framebuffer(fb, None);
                }
            }
            for (_, fb) in self.pass4_fb_cache.drain() {
                if fb != vk::Framebuffer::null() {
                    self.device.destroy_framebuffer(fb, None);
                }
            }
            for (_, fb) in self.fb_cache.drain() {
                if fb != vk::Framebuffer::null() {
                    self.device.destroy_framebuffer(fb, None);
                }
            }
        }
        self.hot_gbuf_fb = (0, vk::Framebuffer::null());
        self.hot_pass4_fb = (0, vk::Framebuffer::null());
        self.hot_stage_fb.fill((0, false, vk::Framebuffer::null()));
        for d in &mut self.depthtex {
            d.destroy(&self.device);
        }
        for pair in &mut self.colortex {
            pair[0].destroy(&self.device);
            pair[1].destroy(&self.device);
        }
    }

    pub(super) fn get_or_create_fb(
        &mut self,
        stage: ShaderProgramId,
        write_mask: u16,
        with_depth: bool,
    ) -> Result<vk::Framebuffer, String> {
        self.get_or_create_fb_ex(stage, write_mask, with_depth, false)
    }

    pub(super) fn get_or_create_fb_ex(
        &mut self,
        stage: ShaderProgramId,
        write_mask: u16,
        with_depth: bool,
        use_clear_rp: bool,
    ) -> Result<vk::Framebuffer, String> {
        let sidx = stage.index();
        let hot = self.hot_stage_fb[sidx];
        if hot.2 != vk::Framebuffer::null() && hot.0 == write_mask && hot.1 == use_clear_rp {
            return Ok(hot.2);
        }
        let key = (stage, write_mask, use_clear_rp);
        if let Some(&fb) = self.fb_cache.get(&key) {
            self.hot_stage_fb[sidx] = (write_mask, use_clear_rp, fb);
            return Ok(fb);
        }
        let prog = self
            .program(stage)
            .ok_or_else(|| format!("missing shader stage {stage:?}"))?;
        let rp = if use_clear_rp && prog.clear_render_pass != vk::RenderPass::null() {
            prog.clear_render_pass
        } else {
            prog.render_pass
        };
        let mut views = Vec::with_capacity(prog.draw_buffers.len() + 1);
        let mut fb_w = self.width;
        let mut fb_h = self.height;
        let mut first_att = true;
        for &buf_idx in &prog.draw_buffers {
            let side = ((write_mask >> buf_idx) & 1) as usize;
            let img = &self.colortex[buf_idx as usize][side];
            views.push(img.fb_view);
            if first_att {
                fb_w = img.width;
                fb_h = img.height;
                first_att = false;
            } else {
                fb_w = fb_w.min(img.width);
                fb_h = fb_h.min(img.height);
            }
        }
        if with_depth {
            views.push(self.depthtex[0].fb_view);
            fb_w = fb_w.min(self.depthtex[0].width);
            fb_h = fb_h.min(self.depthtex[0].height);
        }
        let fb = unsafe {
            self.device
                .create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(rp)
                        .attachments(&views)
                        .width(fb_w.max(1))
                        .height(fb_h.max(1))
                        .layers(1),
                    None,
                )
                .map_err(|e| format!("shaderpack create_fb({stage:?}): {e:?}"))?
        };
        self.fb_cache.insert(key, fb);
        self.hot_stage_fb[sidx] = (write_mask, use_clear_rp, fb);
        Ok(fb)
    }

    pub(super) fn get_or_create_entity_layer_view(
        &mut self,
        array_image: vk::Image,
        layer: u32,
    ) -> Result<vk::ImageView, String> {
        if self.entity_layer_image != array_image {
            unsafe {
                for (_, view) in self.entity_layer_views.drain() {
                    if view != vk::ImageView::null() {
                        self.device.destroy_image_view(view, None);
                    }
                }
            }
            self.entity_layer_image = array_image;
        }
        if let Some(&view) = self.entity_layer_views.get(&layer) {
            return Ok(view);
        }
        let view = unsafe {
            self.device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(array_image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(vk::Format::R8G8B8A8_UNORM)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: layer,
                            layer_count: 1,
                        }),
                    None,
                )
                .map_err(|e| format!("shaderpack entity layer view({layer}): {e:?}"))?
        };
        self.entity_layer_views.insert(layer, view);
        Ok(view)
    }

    /// Returns a cached Set 1 texture descriptor set (0 allocations & 0 `vkUpdateDescriptorSets`
    /// per frame in steady state!).
    /// `mask_bits`: bits `0..16` mask `colortex[c]`, bit `16` masks shadow views, bit `17` masks `depthtex0`.
    /// `stage_group`: `0=shadow, 1=gbuffers, 2=deferred, 3=composite, 4=final` (selects stage custom textures).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn get_or_alloc_tex_set(
        &mut self,
        frame_slot: usize,
        gtexture: vk::ImageView,
        lightmap: vk::ImageView,
        read_side: &[u8; MAX_COLORTEX],
        read_mask: u16,
        mask_bits: u32,
        stage_group: u8,
    ) -> Result<vk::DescriptorSet, String> {
        let sg = stage_group.min(4);
        let h_slot = ((((ash::vk::Handle::as_raw(gtexture) >> 4)
            ^ (ash::vk::Handle::as_raw(lightmap) >> 4)
            ^ u64::from(read_mask)
            ^ (u64::from(mask_bits) << 5)
            ^ (u64::from(sg) << 11))
            .wrapping_mul(0x9e37_79b9_7f4a_7c15))
            >> 59) as usize;
        let hot = self.hot_tex_cache[h_slot];
        if hot.5 != vk::DescriptorSet::null()
            && hot.0 == gtexture
            && hot.1 == lightmap
            && hot.2 == read_mask
            && hot.3 == mask_bits
            && hot.4 == sg
        {
            return Ok(hot.5);
        }
        let key = (gtexture, lightmap, read_mask, mask_bits, sg);
        if let Some(&ds) = self.tex_set_cache.get(&key) {
            self.hot_tex_cache[h_slot] = (gtexture, lightmap, read_mask, mask_bits, sg, ds);
            return Ok(ds);
        }

        let use_cache_pool = self.tex_set_cache.len() < 960;
        let pool = if use_cache_pool {
            self.tex_cache_pool
        } else {
            self.tex_pools_used[frame_slot] = true;
            self.tex_pools[frame_slot]
        };
        let layouts = [self.tex_dsl];
        let sets = unsafe {
            self.device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(pool)
                        .set_layouts(&layouts),
                )
                .map_err(|e| format!("shaderpack alloc tex_set: {e:?}"))?
        };
        let ds = sets[0];

        let samplers = [
            vk::DescriptorImageInfo::default().sampler(self.s_linear),
            vk::DescriptorImageInfo::default().sampler(self.s_nearest),
            vk::DescriptorImageInfo::default().sampler(self.s_repeat),
            vk::DescriptorImageInfo::default().sampler(self.s_shadow),
        ];
        let mask_shadow = (mask_bits & (1 << 16)) != 0;
        let mask_depth0 = (mask_bits & (1 << 17)) != 0;
        let alias_depth1_to_0 = (mask_bits & (1 << 18)) != 0;
        let (st0, st1, sc0, sc1) = if mask_shadow {
            (
                self.default_normal.view,
                self.default_normal.view,
                self.default_normal.view,
                self.default_normal.view,
            )
        } else {
            // `shadowtex1` is zero-copy aliased directly to `shadowtex0` (identical opaque/cutout shadow map!).
            (
                self.shadowtex0.view,
                self.shadowtex0.view,
                self.shadowcolor[0].view,
                self.shadowcolor[1].view,
            )
        };
        let dt0_v = if mask_depth0 {
            self.default_normal.view
        } else {
            self.depthtex[0].view
        };
        let dt1_v = if self.pack.config.uses_depthtex1 && !alias_depth1_to_0 {
            self.depthtex[1].view
        } else {
            dt0_v
        };
        let ct_view = |idx: usize| -> vk::ImageView {
            if let Some(custom_v) = self.stage_custom_views[sg as usize][idx] {
                custom_v
            } else if (mask_bits & (1 << idx)) != 0 {
                self.default_normal.view
            } else {
                self.colortex[idx][read_side[idx] as usize].view
            }
        };
        let views: [vk::ImageView; 28] = [
            gtexture,
            lightmap,
            self.default_normal.view,
            self.default_specular.view,
            self.noisetex.view,
            st0,
            st1,
            sc0,
            sc1,
            dt0_v,
            dt1_v,
            self.depthtex[2].view,
            ct_view(0),
            ct_view(1),
            ct_view(2),
            ct_view(3),
            ct_view(4),
            ct_view(5),
            ct_view(6),
            ct_view(7),
            ct_view(8),
            ct_view(9),
            ct_view(10),
            ct_view(11),
            ct_view(12),
            ct_view(13),
            ct_view(14),
            ct_view(15),
        ];
        let img_infos: [vk::DescriptorImageInfo; 28] = views.map(|v| {
            vk::DescriptorImageInfo::default()
                .image_view(v)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
        });
        let mut writes = Vec::with_capacity(32);
        for (b, s) in samplers.iter().enumerate() {
            writes.push(
                vk::WriteDescriptorSet::default()
                    .dst_set(ds)
                    .dst_binding(b as u32)
                    .descriptor_type(vk::DescriptorType::SAMPLER)
                    .image_info(std::slice::from_ref(s)),
            );
        }
        for (i, ii) in img_infos.iter().enumerate() {
            writes.push(
                vk::WriteDescriptorSet::default()
                    .dst_set(ds)
                    .dst_binding((4 + i) as u32)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .image_info(std::slice::from_ref(ii)),
            );
        }
        unsafe {
            self.device.update_descriptor_sets(&writes, &[]);
        }
        if use_cache_pool {
            self.tex_set_cache.insert(key, ds);
            self.hot_tex_cache[h_slot] = (gtexture, lightmap, read_mask, mask_bits, sg, ds);
        }
        Ok(ds)
    }

    /// First-frame / post-resize batched zero-clear of all colortex images + transition of any
    /// UNDEFINED images to `SHADER_READ_ONLY_OPTIMAL` so persistent (`colortexNClear = false`)
    /// temporal buffers (TAA `colortex2`, temporal SSR `colortex7`, bloom `colortex14`) start clean!
    pub(super) fn init_targets_if_needed(&mut self, dev: &ash::Device, cmd: vk::CommandBuffer) {
        if self.targets_initialized {
            return;
        }
        self.targets_initialized = true;
        let mut to_clear: Vec<vk::ImageMemoryBarrier> = Vec::with_capacity(MAX_COLORTEX * 2 + 7);
        let mut push_clear_barrier = |img: &mut OwnedImage| {
            if img.layout == vk::ImageLayout::UNDEFINED {
                let aspect = if img.is_depth {
                    vk::ImageAspectFlags::DEPTH
                } else {
                    vk::ImageAspectFlags::COLOR
                };
                to_clear.push(image_barrier(
                    img.image,
                    aspect,
                    0,
                    img.mip_levels,
                    vk::ImageLayout::UNDEFINED,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::AccessFlags::empty(),
                    vk::AccessFlags::TRANSFER_WRITE,
                ));
                img.layout = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
            }
        };
        push_clear_barrier(&mut self.shadowtex0);
        push_clear_barrier(&mut self.shadowtex1);
        for sc in &mut self.shadowcolor {
            push_clear_barrier(sc);
        }
        self.hot_gbuf_fb = (0, vk::Framebuffer::null());
        self.hot_pass4_fb = (0, vk::Framebuffer::null());
        self.hot_stage_fb.fill((0, false, vk::Framebuffer::null()));
        for d in &mut self.depthtex {
            push_clear_barrier(d);
        }
        for pair in &mut self.colortex {
            for img in pair.iter_mut() {
                push_clear_barrier(img);
            }
        }
        if !to_clear.is_empty() {
            unsafe {
                dev.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &to_clear,
                );
            }
            let depth_clr = vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 };
            let zero_clr = vk::ClearColorValue { float32: [0.0, 0.0, 0.0, 0.0] };
            for d in [&self.shadowtex0, &self.shadowtex1, &self.depthtex[0], &self.depthtex[1], &self.depthtex[2]] {
                if d.layout == vk::ImageLayout::TRANSFER_DST_OPTIMAL {
                    let range = [vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::DEPTH,
                        base_mip_level: 0,
                        level_count: d.mip_levels,
                        base_array_layer: 0,
                        layer_count: 1,
                    }];
                    unsafe {
                        dev.cmd_clear_depth_stencil_image(
                            cmd,
                            d.image,
                            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                            &depth_clr,
                            &range,
                        );
                    }
                }
            }
            for sc in &self.shadowcolor {
                if sc.layout == vk::ImageLayout::TRANSFER_DST_OPTIMAL {
                    let range = [vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        base_mip_level: 0,
                        level_count: sc.mip_levels,
                        base_array_layer: 0,
                        layer_count: 1,
                    }];
                    unsafe {
                        dev.cmd_clear_color_image(
                            cmd,
                            sc.image,
                            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                            &zero_clr,
                            &range,
                        );
                    }
                }
            }
            for (c, pair) in self.colortex.iter().enumerate() {
                let clr = vk::ClearColorValue {
                    float32: self.pack.config.colortex_clear_color[c],
                };
                for img in pair {
                    if img.layout != vk::ImageLayout::TRANSFER_DST_OPTIMAL {
                        continue;
                    }
                    let range = [vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        base_mip_level: 0,
                        level_count: img.mip_levels,
                        base_array_layer: 0,
                        layer_count: 1,
                    }];
                    unsafe {
                        dev.cmd_clear_color_image(
                            cmd,
                            img.image,
                            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                            &clr,
                            &range,
                        );
                    }
                }
            }
        }
        let mut init_barriers: Vec<vk::ImageMemoryBarrier> = Vec::new();
        let mut push_to_read = |img: &mut OwnedImage| {
            if img.layout != vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL {
                let aspect = if img.is_depth {
                    vk::ImageAspectFlags::DEPTH
                } else {
                    vk::ImageAspectFlags::COLOR
                };
                let (sa, _) = layout_src_sync(img.layout);
                init_barriers.push(image_barrier(
                    img.image,
                    aspect,
                    0,
                    img.mip_levels,
                    img.layout,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    sa,
                    vk::AccessFlags::SHADER_READ,
                ));
                img.layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
            }
        };
        push_to_read(&mut self.shadowtex0);
        push_to_read(&mut self.shadowtex1);
        for sc in &mut self.shadowcolor {
            push_to_read(sc);
        }
        self.hot_gbuf_fb = (0, vk::Framebuffer::null());
        self.hot_pass4_fb = (0, vk::Framebuffer::null());
        self.hot_stage_fb.fill((0, false, vk::Framebuffer::null()));
        for d in &mut self.depthtex {
            push_to_read(d);
        }
        for pair in &mut self.colortex {
            push_to_read(&mut pair[0]);
            push_to_read(&mut pair[1]);
        }
        if !init_barriers.is_empty() {
            unsafe {
                dev.cmd_pipeline_barrier(
                    cmd,
                    vk::PipelineStageFlags::TOP_OF_PIPE | vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::FRAGMENT_SHADER
                        | vk::PipelineStageFlags::VERTEX_SHADER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &init_barriers,
                );
            }
        }
    }
}
