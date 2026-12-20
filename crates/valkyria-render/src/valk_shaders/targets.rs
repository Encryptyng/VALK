//! Vulkan render target allocation, samplers, mapped UBO rings, persistent descriptor
//! sets, and barrier utilities for the Native Valk Next-Gen Vulkan Shaderpack.
//!
//! Performance invariant: G-buffer color targets (`gbuf0`, `gbuf1`) strictly omit
//! `VK_IMAGE_USAGE_STORAGE_BIT` so NVIDIA Blackwell / AMD RDNA hardware delta-color
//! compression (DCC) remains 100% active during geometry rasterization and compute reads.

use ash::vk;

use crate::vk_fast::{MAX_FRAMES_IN_FLIGHT, find_memory_type};

pub(super) const BLOOM_MIPS: usize = 5;
pub(super) const DYN_SHADOW_RES: u32 = 512;

/// Owned 2D Vulkan image + device memory + primary image view + tracked layout.
pub(super) struct ValkImage {
    pub image: vk::Image,
    pub memory: vk::DeviceMemory,
    pub view: vk::ImageView,
    pub width: u32,
    pub height: u32,
    pub layout: vk::ImageLayout,
}

impl ValkImage {
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        width: u32,
        height: u32,
        format: vk::Format,
        usage: vk::ImageUsageFlags,
        is_depth: bool,
        label: &str,
    ) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        let img_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(format)
            .extent(vk::Extent3D {
                width: w,
                height: h,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(usage)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let image = unsafe {
            device
                .create_image(&img_info, None)
                .map_err(|e| format!("valk create_image {label} ({w}x{h}, {format:?}): {e:?}"))?
        };
        let req = unsafe { device.get_image_memory_requirements(image) };
        let mem_type = find_memory_type(
            mem_props,
            req.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )
        .or_else(|| {
            find_memory_type(
                mem_props,
                req.memory_type_bits,
                vk::MemoryPropertyFlags::empty(),
            )
        })
        .ok_or_else(|| format!("valk {label}: no compatible Vulkan memory type"))?;
        let memory = unsafe {
            device
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(req.size)
                        .memory_type_index(mem_type),
                    None,
                )
                .map_err(|e| {
                    device.destroy_image(image, None);
                    format!("valk alloc_memory {label}: {e:?}")
                })?
        };
        if let Err(e) = unsafe { device.bind_image_memory(image, memory, 0) } {
            unsafe {
                device.destroy_image(image, None);
                device.free_memory(memory, None);
            }
            return Err(format!("valk bind_image_memory {label}: {e:?}"));
        }
        let aspect = if is_depth {
            vk::ImageAspectFlags::DEPTH
        } else {
            vk::ImageAspectFlags::COLOR
        };
        let view = unsafe {
            device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(format)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: aspect,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                    None,
                )
                .map_err(|e| {
                    device.destroy_image(image, None);
                    device.free_memory(memory, None);
                    format!("valk create_image_view {label}: {e:?}")
                })?
        };
        Ok(Self {
            image,
            memory,
            view,
            width: w,
            height: h,
            layout: vk::ImageLayout::UNDEFINED,
        })
    }

    pub unsafe fn destroy(&mut self, device: &ash::Device) {
        unsafe {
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
}

/// Builds a clean 2D single-mip `vk::ImageMemoryBarrier`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn img_barrier(
    image: vk::Image,
    is_depth: bool,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
    src_access: vk::AccessFlags,
    dst_access: vk::AccessFlags,
) -> vk::ImageMemoryBarrier<'static> {
    vk::ImageMemoryBarrier::default()
        .src_access_mask(src_access)
        .dst_access_mask(dst_access)
        .old_layout(old_layout)
        .new_layout(new_layout)
        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
        .image(image)
        .subresource_range(vk::ImageSubresourceRange {
            aspect_mask: if is_depth {
                vk::ImageAspectFlags::DEPTH
            } else {
                vk::ImageAspectFlags::COLOR
            },
            base_mip_level: 0,
            level_count: 1,
            base_array_layer: 0,
            layer_count: 1,
        })
}

/// All viewport-sized + shadow-sized Vulkan targets owned by `VkValkShaderRuntime`.
pub(super) struct ValkTargets {
    pub width: u32,
    pub height: u32,
    pub shadow_res: u32,

    pub static_shadow: ValkImage,
    pub dyn_shadow: ValkImage,
    pub depth_opaque: ValkImage,
    pub gbuf0: ValkImage,
    pub gbuf1: ValkImage,
    pub vol_ping: [ValkImage; 2],
    pub hdr_lit: ValkImage,
    pub bloom_mips: [ValkImage; BLOOM_MIPS],
    pub bloom_up: [ValkImage; BLOOM_MIPS - 1],
    pub taa_history: [ValkImage; 2],

    pub fb_static_shadow: vk::Framebuffer,
    pub fb_dyn_shadow: vk::Framebuffer,
    pub fb_gbuffer: vk::Framebuffer,
    pub fb_water: vk::Framebuffer,
}

impl ValkTargets {
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        width: u32,
        height: u32,
        shadow_res: u32,
        rp_shadow: vk::RenderPass,
        rp_gbuffer: vk::RenderPass,
        rp_water: vk::RenderPass,
    ) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        let hw = ((w + 1) / 2).max(1);
        let hh = ((h + 1) / 2).max(1);
        let sres = shadow_res.clamp(512, 4096);

        let depth_usage = vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
            | vk::ImageUsageFlags::SAMPLED
            | vk::ImageUsageFlags::TRANSFER_SRC;
        let gbuf_usage = vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED;
        let storage_sampled = vk::ImageUsageFlags::STORAGE
            | vk::ImageUsageFlags::SAMPLED
            | vk::ImageUsageFlags::TRANSFER_DST;
        let hdr_usage = vk::ImageUsageFlags::STORAGE
            | vk::ImageUsageFlags::COLOR_ATTACHMENT
            | vk::ImageUsageFlags::SAMPLED
            | vk::ImageUsageFlags::TRANSFER_DST;

        let static_shadow = ValkImage::create(
            device,
            mem_props,
            sres,
            sres,
            vk::Format::D32_SFLOAT,
            vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
            true,
            "static_shadow",
        )?;
        let dyn_shadow = ValkImage::create(
            device,
            mem_props,
            DYN_SHADOW_RES,
            DYN_SHADOW_RES,
            vk::Format::D32_SFLOAT,
            vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT | vk::ImageUsageFlags::SAMPLED,
            true,
            "dyn_shadow",
        )?;
        let depth_opaque = ValkImage::create(
            device,
            mem_props,
            w,
            h,
            vk::Format::D32_SFLOAT,
            depth_usage,
            true,
            "depth_opaque",
        )?;
        let gbuf0 = ValkImage::create(
            device,
            mem_props,
            w,
            h,
            vk::Format::R8G8B8A8_UNORM,
            gbuf_usage,
            false,
            "gbuf0",
        )?;
        let gbuf1 = ValkImage::create(
            device,
            mem_props,
            w,
            h,
            vk::Format::R8G8B8A8_UNORM,
            gbuf_usage,
            false,
            "gbuf1",
        )?;
        let vol_ping = [
            ValkImage::create(
                device,
                mem_props,
                hw,
                hh,
                vk::Format::R16G16B16A16_SFLOAT,
                storage_sampled,
                false,
                "vol_ping0",
            )?,
            ValkImage::create(
                device,
                mem_props,
                hw,
                hh,
                vk::Format::R16G16B16A16_SFLOAT,
                storage_sampled,
                false,
                "vol_ping1",
            )?,
        ];
        let hdr_lit = ValkImage::create(
            device,
            mem_props,
            w,
            h,
            vk::Format::R16G16B16A16_SFLOAT,
            hdr_usage,
            false,
            "hdr_lit",
        )?;
        let mut bw = hw;
        let mut bh = hh;
        let mut bloom_vec = Vec::with_capacity(BLOOM_MIPS);
        let mut bloom_up_vec = Vec::with_capacity(BLOOM_MIPS - 1);
        for i in 0..BLOOM_MIPS {
            bloom_vec.push(ValkImage::create(
                device,
                mem_props,
                bw,
                bh,
                vk::Format::R16G16B16A16_SFLOAT,
                storage_sampled,
                false,
                &format!("bloom_mip{i}"),
            )?);
            if i + 1 < BLOOM_MIPS {
                bloom_up_vec.push(ValkImage::create(
                    device,
                    mem_props,
                    bw,
                    bh,
                    vk::Format::R16G16B16A16_SFLOAT,
                    storage_sampled,
                    false,
                    &format!("bloom_up{i}"),
                )?);
            }
            bw = ((bw + 1) / 2).max(1);
            bh = ((bh + 1) / 2).max(1);
        }
        let bloom_mips: [ValkImage; BLOOM_MIPS] = bloom_vec.try_into().ok().unwrap();
        let bloom_up: [ValkImage; BLOOM_MIPS - 1] = bloom_up_vec.try_into().ok().unwrap();
        let taa_history = [
            ValkImage::create(
                device,
                mem_props,
                w,
                h,
                vk::Format::R16G16B16A16_SFLOAT,
                storage_sampled,
                false,
                "taa_hist0",
            )?,
            ValkImage::create(
                device,
                mem_props,
                w,
                h,
                vk::Format::R16G16B16A16_SFLOAT,
                storage_sampled,
                false,
                "taa_hist1",
            )?,
        ];

        let mk_fb = |rp: vk::RenderPass, atts: &[vk::ImageView], fw: u32, fh: u32, label: &str| {
            unsafe {
                device
                    .create_framebuffer(
                        &vk::FramebufferCreateInfo::default()
                            .render_pass(rp)
                            .attachments(atts)
                            .width(fw)
                            .height(fh)
                            .layers(1),
                        None,
                    )
                    .map_err(|e| format!("valk create_framebuffer {label}: {e:?}"))
            }
        };

        let fb_static_shadow = mk_fb(rp_shadow, &[static_shadow.view], sres, sres, "static_shadow")?;
        let fb_dyn_shadow = mk_fb(
            rp_shadow,
            &[dyn_shadow.view],
            DYN_SHADOW_RES,
            DYN_SHADOW_RES,
            "dyn_shadow",
        )?;
        let fb_gbuffer = mk_fb(
            rp_gbuffer,
            &[gbuf0.view, gbuf1.view, depth_opaque.view],
            w,
            h,
            "gbuffer",
        )?;
        let fb_water = mk_fb(rp_water, &[hdr_lit.view, depth_opaque.view], w, h, "water")?;

        Ok(Self {
            width: w,
            height: h,
            shadow_res: sres,
            static_shadow,
            dyn_shadow,
            depth_opaque,
            gbuf0,
            gbuf1,
            vol_ping,
            hdr_lit,
            bloom_mips,
            bloom_up,
            taa_history,
            fb_static_shadow,
            fb_dyn_shadow,
            fb_gbuffer,
            fb_water,
        })
    }

    /// Clear newly allocated history & shadow images once on creation/resize so the very first
    /// frame never samples undefined layout or uninitialized VRAM.
    pub fn initialize_layouts(
        &mut self,
        device: &ash::Device,
        queue: vk::Queue,
        cmd_pool: vk::CommandPool,
    ) -> Result<(), String> {
        let cmd = unsafe {
            device
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(cmd_pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(1),
                )
                .map_err(|e| format!("valk init cmd alloc: {e:?}"))?[0]
        };
        unsafe {
            device
                .begin_command_buffer(
                    cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|e| format!("valk init cmd begin: {e:?}"))?;

            // Transition color history/bloom targets to TRANSFER_DST, clear to 0, then SHADER_READ_ONLY
            let clear_color = vk::ClearColorValue {
                float32: [0.0, 0.0, 0.0, 1.0],
            };
            let color_range = [vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            }];
            let mut to_clear = Vec::with_capacity(2 + 2 + BLOOM_MIPS * 2);
            for img in self
                .vol_ping
                .iter()
                .chain(self.taa_history.iter())
                .chain(self.bloom_mips.iter())
                .chain(self.bloom_up.iter())
                .chain(std::iter::once(&self.hdr_lit))
            {
                to_clear.push(img_barrier(
                    img.image,
                    false,
                    vk::ImageLayout::UNDEFINED,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::AccessFlags::empty(),
                    vk::AccessFlags::TRANSFER_WRITE,
                ));
            }
            // Transition shadow depths directly to SHADER_READ_ONLY_OPTIMAL (static shadow renders
            // on frame 0; dyn_shadow stays valid for reads when has_dyn_shadow == 0)
            let depth_barriers = [
                img_barrier(
                    self.static_shadow.image,
                    true,
                    vk::ImageLayout::UNDEFINED,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::empty(),
                    vk::AccessFlags::SHADER_READ,
                ),
                img_barrier(
                    self.dyn_shadow.image,
                    true,
                    vk::ImageLayout::UNDEFINED,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::empty(),
                    vk::AccessFlags::SHADER_READ,
                ),
            ];
            device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::TRANSFER | vk::PipelineStageFlags::COMPUTE_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &to_clear,
            );
            device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TOP_OF_PIPE,
                vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &depth_barriers,
            );
            self.static_shadow.layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
            self.dyn_shadow.layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;

            for img in self
                .vol_ping
                .iter()
                .chain(self.taa_history.iter())
                .chain(self.bloom_mips.iter())
                .chain(self.bloom_up.iter())
                .chain(std::iter::once(&self.hdr_lit))
            {
                device.cmd_clear_color_image(
                    cmd,
                    img.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &clear_color,
                    &color_range,
                );
            }

            let mut to_read = Vec::with_capacity(to_clear.len());
            for img in self
                .vol_ping
                .iter_mut()
                .chain(self.taa_history.iter_mut())
                .chain(self.bloom_mips.iter_mut())
                .chain(self.bloom_up.iter_mut())
                .chain(std::iter::once(&mut self.hdr_lit))
            {
                to_read.push(img_barrier(
                    img.image,
                    false,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::AccessFlags::SHADER_READ,
                ));
                img.layout = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
            }
            device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::COMPUTE_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER,
                vk::DependencyFlags::empty(),
                &[],
                &[],
                &to_read,
            );
            device
                .end_command_buffer(cmd)
                .map_err(|e| format!("valk init cmd end: {e:?}"))?;
            let cmds = [cmd];
            let submit = vk::SubmitInfo::default().command_buffers(&cmds);
            device
                .queue_submit(queue, &[submit], vk::Fence::null())
                .map_err(|e| format!("valk init submit: {e:?}"))?;
            let _ = device.queue_wait_idle(queue);
            device.free_command_buffers(cmd_pool, &cmds);
        }
        Ok(())
    }

    pub unsafe fn destroy(&mut self, device: &ash::Device) {
        unsafe {
            for fb in [
                self.fb_static_shadow,
                self.fb_dyn_shadow,
                self.fb_gbuffer,
                self.fb_water,
            ] {
                if fb != vk::Framebuffer::null() {
                    device.destroy_framebuffer(fb, None);
                }
            }
            self.static_shadow.destroy(device);
            self.dyn_shadow.destroy(device);
            self.depth_opaque.destroy(device);
            self.gbuf0.destroy(device);
            self.gbuf1.destroy(device);
            for img in &mut self.vol_ping {
                img.destroy(device);
            }
            self.hdr_lit.destroy(device);
            for img in &mut self.bloom_mips {
                img.destroy(device);
            }
            for img in &mut self.bloom_up {
                img.destroy(device);
            }
            for img in &mut self.taa_history {
                img.destroy(device);
            }
        }
    }
}

/// Persistently mapped per-frame UBO ring (4 dynamic slots × `MAX_FRAMES_IN_FLIGHT`).
pub(super) struct ValkUboRing {
    pub buffer: vk::Buffer,
    pub memory: vk::DeviceMemory,
    pub ptr: *mut u8,
    pub slot_stride: u64,
}

unsafe impl Send for ValkUboRing {}

impl ValkUboRing {
    pub const SLOTS_PER_FRAME: u64 = 4;

    pub fn create(
        device: &ash::Device,
        mem_props: &vk::PhysicalDeviceMemoryProperties,
        min_ubo_align: u64,
        ubo_size: u64,
    ) -> Result<Self, String> {
        let align = min_ubo_align.max(64);
        let slot_stride = (ubo_size + align - 1) & !(align - 1);
        let total_size = slot_stride * Self::SLOTS_PER_FRAME * (MAX_FRAMES_IN_FLIGHT as u64);
        let buffer = unsafe {
            device
                .create_buffer(
                    &vk::BufferCreateInfo::default()
                        .size(total_size)
                        .usage(vk::BufferUsageFlags::UNIFORM_BUFFER)
                        .sharing_mode(vk::SharingMode::EXCLUSIVE),
                    None,
                )
                .map_err(|e| format!("valk create UBO buffer: {e:?}"))?
        };
        let req = unsafe { device.get_buffer_memory_requirements(buffer) };
        let mem_type = find_memory_type(
            mem_props,
            req.memory_type_bits,
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )
        .ok_or_else(|| "valk UBO: no HOST_VISIBLE|HOST_COHERENT memory type".to_string())?;
        let memory = unsafe {
            device
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(req.size)
                        .memory_type_index(mem_type),
                    None,
                )
                .map_err(|e| format!("valk alloc UBO mem: {e:?}"))?
        };
        let ptr = unsafe {
            device
                .bind_buffer_memory(buffer, memory, 0)
                .map_err(|e| format!("valk bind UBO mem: {e:?}"))?;
            device
                .map_memory(memory, 0, total_size, vk::MemoryMapFlags::empty())
                .map_err(|e| format!("valk map UBO mem: {e:?}"))? as *mut u8
        };
        Ok(Self {
            buffer,
            memory,
            ptr,
            slot_stride,
        })
    }

    #[inline]
    pub fn write<T: bytemuck::Pod>(&self, frame_slot: usize, sub_slot: u32, data: &T) -> u32 {
        let base = (frame_slot as u64) * Self::SLOTS_PER_FRAME * self.slot_stride;
        let off = base + (sub_slot as u64) * self.slot_stride;
        let bytes = bytemuck::bytes_of(data);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.ptr.add(off as usize), bytes.len());
        }
        off as u32
    }

    pub unsafe fn destroy(&mut self, device: &ash::Device) {
        unsafe {
            if self.memory != vk::DeviceMemory::null() {
                device.unmap_memory(self.memory);
            }
            if self.buffer != vk::Buffer::null() {
                device.destroy_buffer(self.buffer, None);
                self.buffer = vk::Buffer::null();
            }
            if self.memory != vk::DeviceMemory::null() {
                device.free_memory(self.memory, None);
                self.memory = vk::DeviceMemory::null();
            }
        }
    }
}

/// Shared Vulkan samplers owned by `VkValkShaderRuntime`.
pub(super) struct ValkSamplers {
    pub nearest_clamp: vk::Sampler,
    pub linear_clamp: vk::Sampler,
    pub atlas_aniso: vk::Sampler,
    pub shadow_cmp: vk::Sampler,
}

impl ValkSamplers {
    pub fn create(device: &ash::Device, max_aniso: f32) -> Result<Self, String> {
        let mk = |info: &vk::SamplerCreateInfo, label: &str| unsafe {
            device
                .create_sampler(info, None)
                .map_err(|e| format!("valk create_sampler {label}: {e:?}"))
        };
        let nearest_clamp = mk(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::NEAREST)
                .min_filter(vk::Filter::NEAREST)
                .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .max_lod(12.0),
            "nearest_clamp",
        )?;
        let linear_clamp = mk(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .max_lod(12.0),
            "linear_clamp",
        )?;
        let use_aniso = max_aniso >= 2.0;
        let atlas_aniso = mk(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::NEAREST)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                .anisotropy_enable(use_aniso)
                .max_anisotropy(max_aniso.clamp(1.0, f32::from(crate::hardware::terrain_anisotropy_limit())))
                .max_lod(12.0),
            "atlas_aniso",
        )?;
        // Hardware 2×2 PCF comparison sampler (`LESS_OR_EQUAL` with white border outside frustum!)
        let shadow_cmp = mk(
            &vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::LINEAR)
                .min_filter(vk::Filter::LINEAR)
                .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_BORDER)
                .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_BORDER)
                .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_BORDER)
                .border_color(vk::BorderColor::FLOAT_OPAQUE_WHITE)
                .compare_enable(true)
                .compare_op(vk::CompareOp::LESS_OR_EQUAL)
                .max_lod(0.0),
            "shadow_cmp",
        )?;
        Ok(Self {
            nearest_clamp,
            linear_clamp,
            atlas_aniso,
            shadow_cmp,
        })
    }

    pub unsafe fn destroy(&mut self, device: &ash::Device) {
        unsafe {
            for s in [
                self.nearest_clamp,
                self.linear_clamp,
                self.atlas_aniso,
                self.shadow_cmp,
            ] {
                if s != vk::Sampler::null() {
                    device.destroy_sampler(s, None);
                }
            }
        }
    }
}
