//! Native Raw Vulkan (`ash`) Hot-Path Renderer — Level 3 Zero-Overhead Pipeline.
//!
//! Bypasses `wgpu-core`'s per-frame validation, resource tracker hashmaps, staging belt copies,
//! and mutex contention on the hot gameplay path while sharing `wgpu`'s `VkDevice`, `VkQueue`,
//! VRAM terrain slabs (`VkSharedBuffer`), and textures (`vk::ImageView`) with zero duplication.
//!
//! - Persistently mapped `HOST_VISIBLE | HOST_COHERENT` per-frame linear ring arenas (3 frames in
//!   flight) for all dynamic uniforms, indirect draw commands, entity box SSBOs, nametag anchors,
//!   and dynamic vertex/index streams (`std::ptr::copy_nonoverlapping`, zero staging copies).
//! - Persistent `UNIFORM_BUFFER_DYNAMIC` / `STORAGE_BUFFER_DYNAMIC` descriptor sets + globally
//!   cached `(vk::ImageView, VkSamplerKind)` texture descriptor sets -> **0** `vkUpdateDescriptorSets`
//!   calls per steady-state gameplay frame!
//! - Exact same `.wgsl` shader sources compiled to SPIR-V via `naga 24.0` using identical
//!   `wgpu-hal` conventions (Vulkan 1.1 Maintenance1 negative viewport height -> 100% 1:1 parity).
//! - Seamless fallback to `wgpu` for non-hot passes (Main Menu Panorama, Inventory PaperDoll,
//!   Enchanting Book, F2 Screenshot, DX12/Metal).

use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ash::{ext, khr, vk};
use wgpu::hal::api::Vulkan as HalVulkan;
use winit::window::Window;

use crate::{
    CameraUniform, DrawIndexedIndirectArgs, EntityVertex, FastHashMap, GlintUniform,
    GpuDroppedBlockInstance, GpuDroppedBlockUvSet, GpuEntityBoxInstance, GpuExtrudedItemDraw,
    GpuExtrudedItemInstance, LineVertex, LitEntityBatch, NametagGlobalsUniform,
    ParticleGlobalsUniform, ParticleVertex, TerrainVertex, UiUniforms, UiVertex,
};

mod pipelines;
mod frame_arena;
mod frame_textures;
mod frame_visibility;
mod record;
mod retained;
mod swapchain;

pub(crate) use pipelines::compile_wgsl_module;
pub(crate) use record::{VkBufCopySpec, VkTexCopySpec};
pub(crate) use retained::{VkRetainedBuf, VkSharedBuffer, find_memory_type};

use self::pipelines::{
    choose_vk_depth_format, create_depth_attachment, create_render_pass, create_render_pass_ex,
    create_render_pass_world_aa, create_six_samplers, map_wgpu_format_to_vk,
};
use self::retained::{
    FrameLinearArena, align_up, alloc_host_coherent_buffer, create_tex_desc_pool,
    write_frame_slot_descriptors,
};
use self::swapchain::{
    AsyncPresentHandle, PresentMsg, apply_fullscreen_exclusive_in_place, build_swapchain_state,
    create_win32_or_platform_surface, destroy_swapchain_attachments, release_fse_if_acquired,
    resize_swapchain_in_place, unpack_extent_u64, wait_fence_safe,
};


pub(crate) const MAX_FRAMES_IN_FLIGHT: usize = 3;
pub(super) const RETAINED_RING_SLOTS: usize = MAX_FRAMES_IN_FLIGHT + 1;
pub(super) const MIN_INITIAL_ARENA_BYTES: u64 = 2 * 1024 * 1024; // 2 MiB floor (scales 4..16 MiB by HardwareTier)
pub(super) const MAX_ENTITY_BOX_SSBO_WINDOW: u64 = 4 * 1024 * 1024;
pub(super) const MAX_NAMETAG_SSBO_WINDOW: u64 = 1024 * 1024;
pub(super) const MAX_DROPPED_BLOCK_SSBO_WINDOW: u64 = 2 * 1024 * 1024;
pub(super) const MAX_DROPPED_UV_SSBO_WINDOW: u64 = 256 * 1024;

/// Opt-in flag for legacy `VK_EXT_full_screen_exclusive` (`VALKYRIA_FSE=1`).
/// Default is `false` so `F11` uses Windows 11 DXGI Independent Flip Borderless (which runs
/// ~11-12k+ FPS on RTX 5080 vs ~8.1k FPS under legacy NVIDIA FSE, with instant Alt-Tab).
#[inline]
pub(crate) fn fse_env_enabled() -> bool {
    std::env::var("VALKYRIA_FSE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

/// Resolve the Win32 `HMONITOR` hosting `window` (for `VK_EXT_full_screen_exclusive`).
#[cfg(target_os = "windows")]
pub(crate) fn window_hmonitor(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    const MONITOR_DEFAULTTONEAREST: u32 = 2;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MonitorFromWindow(hwnd: isize, dw_flags: u32) -> isize;
    }
    let Ok(handle) = window.window_handle() else {
        return 0;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return 0;
    };
    unsafe { MonitorFromWindow(win32.hwnd.get(), MONITOR_DEFAULTTONEAREST) }
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn window_hmonitor(_window: &Window) -> isize {
    0
}

/// Create a `wgpu::Instance` backed by a Vulkan instance with `VK_KHR_get_surface_capabilities2`
/// enabled (required by `VK_EXT_full_screen_exclusive` on Windows). Returns `None` to fall back
/// seamlessly to `wgpu::Instance::new` if unavailable or disabled via `VALKYRIA_FSE=0`.
#[cfg(target_os = "windows")]
pub(crate) fn try_create_vulkan_instance_with_fse() -> Option<wgpu::Instance> {
    if !fse_env_enabled() {
        return None;
    }
    try_create_vulkan_instance_with_fse_impl()
}

#[cfg(all(test, target_os = "windows"))]
pub(crate) fn try_create_vulkan_instance_with_fse_for_test() -> Option<wgpu::Instance> {
    try_create_vulkan_instance_with_fse_impl()
}

#[cfg(target_os = "windows")]
pub(super) fn try_create_vulkan_instance_with_fse_impl() -> Option<wgpu::Instance> {
    let entry = unsafe { ash::Entry::load() }.ok()?;
    let instance_api_version = match unsafe { entry.try_enumerate_instance_version() } {
        Ok(Some(v)) => v,
        Ok(None) => vk::API_VERSION_1_0,
        Err(_) => return None,
    };
    let avail = unsafe { entry.enumerate_instance_extension_properties(None) }.ok()?;
    let has_surf_caps2 = avail
        .iter()
        .any(|p| p.extension_name_as_c_str() == Ok(khr::get_surface_capabilities2::NAME));
    if !has_surf_caps2 {
        return None;
    }
    let flags = wgpu::InstanceFlags::default();
    let mut extensions =
        wgpu_hal::vulkan::Instance::desired_extensions(&entry, instance_api_version, flags).ok()?;
    if !extensions.contains(&khr::get_surface_capabilities2::NAME) {
        extensions.push(khr::get_surface_capabilities2::NAME);
    }
    let api_version = instance_api_version.min(vk::API_VERSION_1_3);
    let app_info = vk::ApplicationInfo::default()
        .application_name(c"Valkyria Muninn")
        .application_version(1)
        .engine_name(c"wgpu-hal")
        .engine_version(2)
        .api_version(api_version);
    let ext_ptrs: Vec<*const std::ffi::c_char> = extensions.iter().map(|e| e.as_ptr()).collect();
    let create_info = vk::InstanceCreateInfo::default()
        .application_info(&app_info)
        .enabled_extension_names(&ext_ptrs);
    let raw_instance = unsafe { entry.create_instance(&create_info, None) }.ok()?;
    let hal_instance = match unsafe {
        wgpu_hal::vulkan::Instance::from_raw(
            entry,
            raw_instance.clone(),
            instance_api_version,
            0,
            None,
            extensions,
            flags,
            false,
            None,
        )
    } {
        Ok(inst) => inst,
        Err(_) => {
            unsafe { raw_instance.destroy_instance(None) };
            return None;
        }
    };
    Some(unsafe { wgpu::Instance::from_hal::<HalVulkan>(hal_instance) })
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn try_create_vulkan_instance_with_fse() -> Option<wgpu::Instance> {
    None
}

#[cfg(all(test, not(target_os = "windows")))]
pub(crate) fn try_create_vulkan_instance_with_fse_for_test() -> Option<wgpu::Instance> {
    None
}

/// Create a `wgpu::Device` + `wgpu::Queue` on Vulkan with a dedicated 2nd hardware queue from
/// the graphics/present family (when `queue_count >= 2`, e.g. RTX 5080 exposes 16 queues!) so
/// `VkFastRenderer` can run `vkQueueSubmit` on Queue 0 (Thread 2) strictly in parallel with
/// `vkQueuePresentKHR` on Queue 1 (Thread 3), plus optional `VK_EXT_full_screen_exclusive`.
/// Returns `Some((device, queue, has_dual_present_queue))` or `None` to fall back cleanly.
/// Opt-in flag for Dual-Queue Vulkan submit/present (`VALKYRIA_DUAL_QUEUE=1`).
/// Default OFF on Windows WDDM due to cross-queue Monitored Fence context switches.
#[inline]
pub(crate) fn dual_queue_enabled() -> bool {
    std::env::var("VALKYRIA_DUAL_QUEUE")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
pub(crate) fn try_create_vulkan_device(
    adapter: &wgpu::Adapter,
    desc: &wgpu::DeviceDescriptor<'_>,
    enable_fse: bool,
) -> Option<(wgpu::Device, wgpu::Queue, bool)> {
    try_create_vulkan_device_impl(adapter, desc, enable_fse, dual_queue_enabled())
}

#[cfg(all(test, target_os = "windows"))]
pub(crate) fn try_create_device_with_fse_for_test(
    adapter: &wgpu::Adapter,
    desc: &wgpu::DeviceDescriptor<'_>,
) -> Option<(wgpu::Device, wgpu::Queue)> {
    try_create_vulkan_device_impl(adapter, desc, true, false).map(|(d, q, _)| (d, q))
}

#[cfg(all(test, target_os = "windows"))]
pub(crate) fn try_create_dual_queue_device_for_test(
    adapter: &wgpu::Adapter,
    desc: &wgpu::DeviceDescriptor<'_>,
) -> Option<(wgpu::Device, wgpu::Queue, bool)> {
    try_create_vulkan_device_impl(adapter, desc, false, true)
}

#[cfg(target_os = "windows")]
pub(super) fn try_create_vulkan_device_impl(
    adapter: &wgpu::Adapter,
    desc: &wgpu::DeviceDescriptor<'_>,
    enable_fse: bool,
    want_dual_queue: bool,
) -> Option<(wgpu::Device, wgpu::Queue, bool)> {
    let (open_device, has_dual_queue) = unsafe {
        adapter.as_hal::<HalVulkan, _, _>(|opt| {
            let hal_adapter = opt?;
            let raw_inst = hal_adapter.shared_instance().raw_instance();
            let raw_phd = hal_adapter.raw_physical_device();
            let q_props = raw_inst.get_physical_device_queue_family_properties(raw_phd);
            let family_index = q_props
                .iter()
                .position(|p| p.queue_flags.contains(vk::QueueFlags::GRAPHICS))?
                as u32;
            let has_dual = want_dual_queue && q_props[family_index as usize].queue_count >= 2;
            let mut enabled_extensions =
                hal_adapter.required_device_extensions(desc.required_features);
            if hal_adapter
                .physical_device_capabilities()
                .supports_extension(khr::swapchain::NAME)
                && !enabled_extensions.contains(&khr::swapchain::NAME)
            {
                enabled_extensions.push(khr::swapchain::NAME);
            }
            if enable_fse {
                if !hal_adapter
                    .shared_instance()
                    .extensions()
                    .contains(&khr::get_surface_capabilities2::NAME)
                {
                    return None;
                }
                if !hal_adapter
                    .physical_device_capabilities()
                    .supports_extension(ext::full_screen_exclusive::NAME)
                {
                    return None;
                }
                if !enabled_extensions.contains(&ext::full_screen_exclusive::NAME) {
                    enabled_extensions.push(ext::full_screen_exclusive::NAME);
                }
            }
            if !has_dual && !enable_fse {
                return None;
            }
            let mut enabled_phd_features =
                hal_adapter.physical_device_features(&enabled_extensions, desc.required_features);
            let priorities_2 = [1.0f32, 1.0f32];
            let priorities_1 = [1.0f32];
            let priorities: &[f32] = if has_dual {
                &priorities_2
            } else {
                &priorities_1
            };
            let family_infos = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(family_index)
                .queue_priorities(priorities)];
            let ext_ptrs: Vec<*const std::ffi::c_char> =
                enabled_extensions.iter().map(|s| s.as_ptr()).collect();
            let pre_info = vk::DeviceCreateInfo::default()
                .queue_create_infos(&family_infos)
                .enabled_extension_names(&ext_ptrs);
            let create_info = enabled_phd_features.add_to_device_create(pre_info);
            let raw_device = raw_inst.create_device(raw_phd, &create_info, None).ok()?;
            match hal_adapter.device_from_raw(
                raw_device.clone(),
                None,
                &enabled_extensions,
                desc.required_features,
                &desc.memory_hints,
                family_index,
                0,
            ) {
                Ok(open) => Some((open, has_dual)),
                Err(_) => {
                    raw_device.destroy_device(None);
                    None
                }
            }
        })
    }?;
    let (dev, q) =
        unsafe { adapter.create_device_from_hal::<HalVulkan>(open_device, desc, None) }.ok()?;
    Some((dev, q, has_dual_queue))
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn try_create_vulkan_device(
    _adapter: &wgpu::Adapter,
    _desc: &wgpu::DeviceDescriptor<'_>,
    _enable_fse: bool,
) -> Option<(wgpu::Device, wgpu::Queue, bool)> {
    None
}

#[cfg(all(test, not(target_os = "windows")))]
pub(crate) fn try_create_device_with_fse_for_test(
    _adapter: &wgpu::Adapter,
    _desc: &wgpu::DeviceDescriptor<'_>,
) -> Option<(wgpu::Device, wgpu::Queue)> {
    None
}

#[cfg(all(test, not(target_os = "windows")))]
pub(crate) fn try_create_dual_queue_device_for_test(
    _adapter: &wgpu::Adapter,
    _desc: &wgpu::DeviceDescriptor<'_>,
) -> Option<(wgpu::Device, wgpu::Queue, bool)> {
    None
}

/// Immutable sampler variants matching `GpuState`'s 6 `wgpu::Sampler`s 1:1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum VkSamplerKind {
    NearestClamp = 0,
    NearestRepeat = 1,
    LinearClamp = 2,
    LinearRepeat = 3,
    AtlasMipmap = 4,
    AtlasMipmapRepeat = 5,
}

/// Texture view + sampler pair handed to `VkFastRenderer` (zero overhead on non-Vulkan backends).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct VkTexHandle {
    pub view: vk::ImageView,
    pub sampler: VkSamplerKind,
}

impl VkTexHandle {
    #[inline]
    pub fn null() -> Self {
        Self {
            view: vk::ImageView::null(),
            sampler: VkSamplerKind::NearestClamp,
        }
    }
}

/// Extract raw `vk::ImageView` from a `wgpu::TextureView` (returns `null()` on DX12/Metal).
#[inline]
pub(crate) fn extract_vk_image_view(view: &wgpu::TextureView) -> vk::ImageView {
    unsafe {
        view.as_hal::<HalVulkan, _, _>(|opt| {
            opt.map(|v| v.raw_handle()).unwrap_or(vk::ImageView::null())
        })
    }
}

/// Extract raw `vk::Image` from a `wgpu::Texture` (returns `null()` on DX12/Metal).
#[inline]
pub(crate) fn extract_vk_image(tex: &wgpu::Texture) -> vk::Image {
    unsafe {
        tex.as_hal::<HalVulkan, _, _>(|opt| {
            opt.map(|t| t.raw_handle()).unwrap_or(vk::Image::null())
        })
    }
}

struct FrameSlot {
    cmd_pool: vk::CommandPool,
    cmd_buf: vk::CommandBuffer,
    async_rp_pool: vk::CommandPool,
    async_rp_cmd: vk::CommandBuffer,
    secondary_cmd_pool: vk::CommandPool,
    secondary_cmd_buf: vk::CommandBuffer,
    in_flight_fence: vk::Fence,
    image_available_sem: vk::Semaphore,
    arena: FrameLinearArena,
    camera_set: vk::DescriptorSet,
    entity_light_set: vk::DescriptorSet,
    glint_set: vk::DescriptorSet,
    entity_box_set: vk::DescriptorSet,
    dropped_block_set: vk::DescriptorSet,
    nametag_set: vk::DescriptorSet,
    particle_inst_sets: [vk::DescriptorSet; RETAINED_RING_SLOTS],
}

pub(super) struct SwapchainState {
    pub(super) surface_loader: khr::surface::Instance,
    pub(super) swapchain_loader: khr::swapchain::Device,
    pub(super) fse_loader: Option<ext::full_screen_exclusive::Device>,
    pub(super) surface: vk::SurfaceKHR,
    pub(super) swapchain: vk::SwapchainKHR,
    pub(super) images: Vec<vk::Image>,
    pub(super) views: Vec<vk::ImageView>,
    pub(super) framebuffers: Vec<vk::Framebuffer>,
    pub(super) render_finished_sems: Vec<vk::Semaphore>,
    pub(super) extent: vk::Extent2D,
    pub(super) vsync: bool,
    pub(super) fse_desired: bool,
    pub(super) fse_retry_on_resize: bool,
    pub(super) fse_hmonitor: isize,
    pub(super) fse_acquired: bool,
    pub(super) depth_images: Vec<vk::Image>,
    pub(super) depth_mems: Vec<vk::DeviceMemory>,
    pub(super) depth_views: Vec<vk::ImageView>,
    pub(super) depth_format: vk::Format,
    pub(super) depth_sampled: bool,
}

pub(super) struct OffscreenTarget {
    pub(super) image: vk::Image,
    pub(super) view: vk::ImageView,
    pub(super) framebuffer: vk::Framebuffer,
    pub(super) extent: vk::Extent2D,
    pub(super) depth_image: vk::Image,
    pub(super) depth_mem: vk::DeviceMemory,
    pub(super) depth_view: vk::ImageView,
}

pub(crate) struct VkLitDrawCmd {
    pub tex: VkTexHandle,
    pub index_range: Range<u32>,
    pub vertex_offset: i32,
    pub is_retained: bool,
    pub light_slot: u32,
    pub translucent: bool,
    pub additive: bool,
    pub enchanted: bool,
    pub is_armor_glint: bool,
    pub cull_backface: bool,
    pub crack_light_slot: Option<u32>,
}

#[derive(Clone, Copy)]
pub(crate) struct VkLitStreamBatch {
    pub batch_idx: u32,
    pub base_v: u32,
    pub light_mul: [f32; 3],
    pub untinted: bool,
}

pub(crate) struct VkUiDrawCmd {
    pub tex: VkTexHandle,
    pub index_range: Range<u32>,
    pub invert_blend: bool,
}

pub(crate) struct VkFpOverlayDrawCmd {
    pub tex: VkTexHandle,
    pub index_range: Range<u32>,
}

pub(crate) struct VkFpExtraDrawCmd {
    pub tex: VkTexHandle,
    pub index_range: Range<u32>,
}

pub(crate) struct VkNametagDrawCmd {
    pub tex: VkTexHandle,
    pub index_range: Range<u32>,
}

pub(crate) struct VkPaperDollDrawCmd {
    pub tex: VkTexHandle,
    pub index_range: Range<u32>,
    pub light_slot: u32,
    pub enchanted: bool,
    pub is_armor_glint: bool,
    pub translucent: bool,
    pub additive: bool,
}

pub(crate) struct VkPaperDollPass<'a> {
    pub camera_uniform: CameraUniform,
    pub scissor_px: [u32; 4],
    pub verts: &'a [EntityVertex],
    pub indices: &'a [u32],
    pub cmds: &'a [VkPaperDollDrawCmd],
}

pub(crate) struct VkGui3dBookPass<'a> {
    pub camera_uniform: CameraUniform,
    pub scissor_px: [u32; 4],
    pub tex: VkTexHandle,
    pub light_slot: u32,
    pub verts: &'a [EntityVertex],
    pub indices: &'a [u32],
}

pub(crate) struct VkTerrainSlabRef {
    pub vertex_buf: vk::Buffer,
    pub index_buf: vk::Buffer,
    pub index_type: vk::IndexType,
}

/// Complete, zero-allocation frame payload handed from `GpuState` to `VkFastRenderer`.
pub(crate) struct VkHotFrame<'a> {
    pub width: u32,
    pub height: u32,
    pub clear_rgb: [f32; 3],
    pub camera_uniform: CameraUniform,
    pub star_camera_uniform: Option<CameraUniform>,
    pub cloud_camera_uniform: Option<CameraUniform>,
    pub fp_camera_uniform: Option<CameraUniform>,
    pub fp_overlay_camera_uniform: Option<CameraUniform>,
    pub ui_uniform: UiUniforms,
    pub nametag_globals: Option<NametagGlobalsUniform>,

    // Shared textures
    pub atlas_tex: VkTexHandle,
    pub atlas_cutout_tex: VkTexHandle,
    pub atlas_array_tex: VkTexHandle,
    pub atlas_array_cutout_tex: VkTexHandle,
    pub item_atlas_tex: VkTexHandle,
    pub lightmap_tex: VkTexHandle,
    pub fullbright_lightmap_tex: VkTexHandle,
    pub entity_tex_array: VkTexHandle,
    pub entity_tex_array_image: vk::Image,
    pub particles_sheet_tex: VkTexHandle,
    pub explosion_tex: VkTexHandle,
    pub footprint_tex: VkTexHandle,
    pub shadow_tex: VkTexHandle,
    pub sun_tex: VkTexHandle,
    pub moon_tex: VkTexHandle,
    pub clouds_tex: VkTexHandle,
    pub rain_tex: VkTexHandle,
    pub snow_tex: VkTexHandle,
    pub end_sky_tex: VkTexHandle,
    pub custom_panorama: bool,
    pub forcefield_tex: VkTexHandle,
    pub glint_tex: VkTexHandle,

    // Sky dynamic slices
    pub end_sky_verts: &'a [ParticleVertex],
    pub end_sky_indices: &'a [u32],
    pub sky_backdrop_verts: &'a [LineVertex],
    pub sky_backdrop_indices: &'a [u32],
    pub sun_verts: &'a [ParticleVertex],
    pub sun_indices: &'a [u32],
    pub moon_verts: &'a [ParticleVertex],
    pub moon_indices: &'a [u32],
    pub starfield_static_vbuf: vk::Buffer,
    pub starfield_static_ibuf: vk::Buffer,
    pub starfield_static_index_count: u32,
    pub starfield_verts: &'a [LineVertex],
    pub starfield_indices: &'a [u32],
    pub sky_void_verts: &'a [LineVertex],
    pub sky_void_indices: &'a [u32],
    pub sky_world_verts: &'a [LineVertex],
    pub sky_world_indices: &'a [u32],

    // Terrain slabs + MDI
    pub terrain_slabs: &'a [VkTerrainSlabRef],
    pub quad_slabs: &'a [vk::Buffer],
    pub shared_quad_ibuf: vk::Buffer,
    pub indirect_cmds: &'a [DrawIndexedIndirectArgs],
    pub indirect_bounds: &'a [crate::hiz::GpuCullBounds],
    pub visible_tris: u64,
    pub chunks_version: u64,
    pub greedy_solid_slab_draws: &'a [(usize, u64, u32)],
    pub greedy_solid_far_slab_draws: &'a [(usize, u64, u32)],
    pub solid_slab_draws: &'a [(usize, u64, u32)],
    pub greedy_cutout_slab_draws: &'a [(usize, u64, u32)],
    pub greedy_cutout_far_slab_draws: &'a [(usize, u64, u32)],
    pub cutout_slab_draws: &'a [(usize, u64, u32)],
    pub greedy_trans_slab_draws: &'a [(usize, u64, u32, bool)],
    pub trans_slab_draws: &'a [(usize, u64, u32)],
    pub shadow_indirect_cmds: &'a [DrawIndexedIndirectArgs],
    pub shadow_solid_slab_draws: &'a [(usize, u64, u32)],
    pub shadow_cutout_slab_draws: &'a [(usize, u64, u32)],
    pub supports_mdi: bool,

    // Block cracks
    pub crack_verts: &'a [TerrainVertex],
    pub crack_indices: &'a [u32],

    // Entities (GPU instanced boxes + GPU instanced dropped blocks + lit entity batches)
    pub retained_entity_box_count: u32,
    pub retained_entity_box_glint_start: u32,
    pub retained_entity_box_glint_count: u32,
    pub entity_boxes: &'a [GpuEntityBoxInstance],
    pub entity_boxes_glint: &'a [GpuEntityBoxInstance],
    pub entity_boxes_translucent: &'a [GpuEntityBoxInstance],
    pub entity_box_resolved_layers: &'a [u32],
    pub gpu_box_opaque_count: u32,
    pub gpu_box_glint_start: u32,
    pub gpu_box_glint_count: u32,
    pub gpu_box_total_count: u32,
    pub dropped_blocks: &'a [GpuDroppedBlockInstance],
    pub dropped_blocks_glint: &'a [GpuDroppedBlockInstance],
    pub dropped_block_uvs: &'a [GpuDroppedBlockUvSet],
    pub dropped_block_glint_start: u32,
    pub dropped_block_glint_count: u32,
    pub dropped_block_total_count: u32,
    pub extruded_draws: &'a [GpuExtrudedItemDraw],
    pub extruded_instances: &'a [GpuExtrudedItemInstance],
    pub lit_entity_batches: &'a [LitEntityBatch],
    pub lit_entity_stream_plan: &'a [VkLitStreamBatch],
    pub lit_entity_total_verts: usize,
    pub lit_entity_total_indices: usize,
    pub lit_entity_cmds: &'a [VkLitDrawCmd],
    pub entity_light_bytes: &'a [u8],
    pub entity_light_stride: u32,
    pub default_entity_light_slot: u32,
    pub fullbright_unshaded_light_slot: u32,
    pub glint_item_uniform: Option<[u8; GlintUniform::BYTE_SIZE]>,
    pub glint_world_item_uniform: Option<[u8; GlintUniform::BYTE_SIZE]>,
    pub glint_armor_uniform: Option<[u8; GlintUniform::BYTE_SIZE]>,
    pub glint_paper_doll_armor_uniform: Option<[u8; GlintUniform::BYTE_SIZE]>,

    // Clouds (retained or dynamic)
    pub draw_clouds_before_water: bool,
    pub cloud_uses_gpu_cache: bool,
    pub cloud_index_count: u32,
    pub cloud_dynamic_verts: &'a [ParticleVertex],
    pub cloud_dynamic_indices: &'a [u32],

    // Particles / Shadows / Weather / WorldBorder
    pub gpu_particle_globals: Option<ParticleGlobalsUniform>,
    pub gpu_particle_layer_ranges: [(u32, u32); 5],
    pub particle_verts: &'a [ParticleVertex],
    pub particle_indices: &'a [u32],
    pub particle_sheet_verts: &'a [ParticleVertex],
    pub particle_sheet_indices: &'a [u32],
    pub particle_item_verts: &'a [ParticleVertex],
    pub particle_item_indices: &'a [u32],
    pub particle_explosion_verts: &'a [ParticleVertex],
    pub particle_explosion_indices: &'a [u32],
    pub particle_footstep_verts: &'a [ParticleVertex],
    pub particle_footstep_indices: &'a [u32],
    pub shadow_verts: &'a [ParticleVertex],
    pub shadow_indices: &'a [u32],
    pub weather_verts: &'a [ParticleVertex],
    pub weather_indices: &'a [u32],
    pub snow_verts: &'a [ParticleVertex],
    pub snow_indices: &'a [u32],
    pub world_border_verts: &'a [ParticleVertex],
    pub world_border_indices: &'a [u32],

    // Wireframes
    pub selection_lines: Option<&'a [LineVertex]>,
    pub debug_lines: &'a [LineVertex],

    // GPU Nametags (retained glyph buffers + dynamic anchors)
    pub nametag_anchors: &'a [[f32; 4]],
    pub nametag_cmds: &'a [VkNametagDrawCmd],

    // Disjoint-depth First-Person pass
    pub fp_verts: &'a [EntityVertex],
    pub fp_indices: &'a [u32],
    pub fp_tex: VkTexHandle,
    pub fp_glint: bool,
    pub fp_translucent: bool,
    pub fp_extra_verts: &'a [EntityVertex],
    pub fp_extra_indices: &'a [u32],
    pub fp_extra_cmds: &'a [VkFpExtraDrawCmd],
    pub fp_overlay_verts: &'a [EntityVertex],
    pub fp_overlay_indices: &'a [u32],
    pub fp_overlay_cmds: &'a [VkFpOverlayDrawCmd],

    // 3-Layer HUD / UI (retained OR zero-stall dynamic streaming via FrameLinearArena!)
    pub pre_hud_cmds: &'a [VkUiDrawCmd],
    pub pre_hud_dynamic_verts: &'a [UiVertex],
    pub pre_hud_dynamic_indices: &'a [u32],
    pub hud_static_cmds: &'a [VkUiDrawCmd],
    pub ui_cmds: &'a [VkUiDrawCmd],
    pub ui_dynamic_verts: &'a [UiVertex],
    pub ui_dynamic_indices: &'a [u32],

    // Pass 6b / 6b2 / 6c: Inventory Paper Doll, Enchanting 3D Book, & Post-Doll UI (dragged item + tooltip)
    pub paper_doll: Option<VkPaperDollPass<'a>>,
    pub gui_3d_book: Option<VkGui3dBookPass<'a>>,
    pub post_doll_cmds: &'a [VkUiDrawCmd],
    pub post_doll_verts: &'a [UiVertex],
    pub post_doll_indices: &'a [u32],

    // Pipelined GPU texture & buffer updates (lightmap, flipbooks, dynamic map/banner, translucent resorts)
    pub tex_copy_staging: &'a [u8],
    pub tex_copies: &'a [VkTexCopySpec],
    pub buf_copy_staging: &'a [u8],
    pub buf_copies: &'a [VkBufCopySpec],

    // Optional live OptiFine / Iris shaderpack frame state (`None` when Shaders: OFF -> 0.00 us)
    pub shader_state: Option<&'a crate::shaderpack::vk_pipeline::ShaderFrameState>,
    /// World's minimum vertical chunk-section Y (`0` for 1.8.9, `-4` for 26.4 Overworld).
    pub world_min_section_y: i32,
    /// World-only FXAA 3.11 anti-aliasing (`false` when Shaders: ON or disabled -> 0.00 us)
    pub anti_aliasing: bool,
    pub motion_retention: Option<f32>,
    pub menu_focus: bool,
    pub world_blur: u32,
    pub grade_extra:u32,
    pub hud_blurs:&'a [[u32;5]],
}

pub(super) struct VkWorldAaTarget {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) color_image: vk::Image,
    pub(super) color_mem: vk::DeviceMemory,
    pub(super) color_view: vk::ImageView,
    pub(super) depth_image: vk::Image,
    pub(super) depth_mem: vk::DeviceMemory,
    pub(super) depth_view: vk::ImageView,
    pub(super) fb: vk::Framebuffer,
    pub(super) ds: vk::DescriptorSet,
    pub(super) depth_ds: vk::DescriptorSet,
}

pub(crate) struct VkFastTimings {
    pub wait_ns: u64,
    pub upload_ns: u64,
    pub acquire_ns: u64,
    pub encode_submit_ns: u64,
    pub present_ns: u64,
}

pub(crate) struct VkFastRenderer {
    instance: ash::Instance,
    device: ash::Device,
    physical_device: vk::PhysicalDevice,
    queue: vk::Queue,
    mem_props: vk::PhysicalDeviceMemoryProperties,
    min_ubo_align: u64,
    min_ssbo_align: u64,
    depth_format: vk::Format,
    depth_sampled: bool,
    device_supports_mdi: bool,
    device_supports_mdi_count: bool,
    max_draw_indirect_count: u32,

    // Target mode: windowed swapchain (sync or dedicated Stage-3 async present thread) OR offscreen
    swapchain: Option<SwapchainState>,
    async_present: Option<AsyncPresentHandle>,
    slot_fence_pending: Arc<[AtomicBool; MAX_FRAMES_IN_FLIGHT]>,
    device_lost: Arc<AtomicBool>,
    slot_acq_sem: [Option<usize>; MAX_FRAMES_IN_FLIGHT],
    active_sc_gen: u64,
    offscreen: Option<OffscreenTarget>,
    /// Test-only switch to exercise `VK_COMMAND_BUFFER_LEVEL_SECONDARY` + `vkCmdExecuteCommands`
    /// inside offscreen headless parity tests.
    pub(crate) test_force_secondary_offscreen: bool,
    /// Test-only switch to force Adaptive GPU Hi-Z occlusion culling even on small test worlds.
    pub(crate) test_force_hiz: bool,
    /// Test-only switch to force Adaptive GPU Hi-Z OFF for exact A/B benchmarks on heavy worlds.
    #[cfg(test)]
    pub(crate) test_disable_hiz: bool,
    /// Test-only Vulkan hardware timestamp profiler (0 bytes / 0 overhead in release binary!).
    #[cfg(test)]
    pub(crate) gpu_prof_enabled: bool,
    #[cfg(test)]
    gpu_prof_pool: vk::QueryPool,
    #[cfg(test)]
    gpu_prof_ns_per_tick: f64,
    #[cfg(test)]
    last_gpu_prof_slot: Option<usize>,
    color_format: vk::Format,
    render_pass_present: vk::RenderPass,
    render_pass_present_hiz: vk::RenderPass,
    render_pass_present_noclear: vk::RenderPass,
    render_pass_present_noclear_nodepth: vk::RenderPass,
    render_pass_offscreen: vk::RenderPass,
    render_pass_offscreen_hiz: vk::RenderPass,
    render_pass_offscreen_noclear: vk::RenderPass,
    render_pass_offscreen_noclear_nodepth: vk::RenderPass,
    render_pass_world_aa: vk::RenderPass,
    render_pass_world_aa_hiz: vk::RenderPass,
    // Two extra resolve targets are allocated lazily for temporal accumulation.
    world_aa: [Option<VkWorldAaTarget>; MAX_FRAMES_IN_FLIGHT + 2],
    pub(crate) trail_slot: Option<usize>,
    hiz: Option<Arc<std::sync::Mutex<crate::hiz::HizGpuState>>>,
    hiz_active: bool,
    hiz_has_prev_frame: bool,
    hiz_prev_vp: [[f32; 4]; 4],
    hiz_prev_cam_vp: [[f32; 4]; 4],
    hiz_prev_cam_pos: [f32; 3],
    hiz_prev_chunks_version: u64,
    hiz_prev_has_fp_pass: bool,
    hiz_backoff_frames: u32,
    slot_hiz_cull_meta: [Option<(u64, bool)>; MAX_FRAMES_IN_FLIGHT],
    last_hiz_cmds_loc: Option<(usize, u64, usize)>,

    // 6 immutable samplers
    samplers: [vk::Sampler; 6],

    pipelines: pipelines::VkBuiltPipelines,

    // Descriptor pools & cached texture descriptor sets
    frame_desc_pool: vk::DescriptorPool,
    panorama_set: vk::DescriptorSet,
    tex_desc_pool: vk::DescriptorPool,
    quad_slab_desc_pool: vk::DescriptorPool,
    quad_slab_sets: FastHashMap<vk::Buffer, vk::DescriptorSet>,
    quad_slab_cached_bufs: Vec<vk::Buffer>,
    quad_slab_sets_scratch: Vec<vk::DescriptorSet>,
    hot_tex2d_cache: [(VkTexHandle, vk::DescriptorSet); 17],
    tex2d_cache: FastHashMap<VkTexHandle, vk::DescriptorSet>,
    hot_ui_cache: [(VkTexHandle, vk::DescriptorSet); 6],
    hot_ui_cursor: usize,
    ui_tex_cache: FastHashMap<VkTexHandle, vk::DescriptorSet>,
    ui_glint_view: vk::ImageView,
    ui_glint_sampler: VkSamplerKind,
    ui_uniform_ring: VkRetainedBuf,
    ui_uniform_stride: u64,

    // 3 frames in flight
    frames: Vec<FrameSlot>,
    frame_idx: usize,
    frame_seq: u64,

    // Retained persistently mapped geometry buffers (updated ONLY on version/dirty change!)
    pub cloud_vbuf: VkRetainedBuf,
    pub cloud_ibuf: VkRetainedBuf,
    pub nametag_vbuf: VkRetainedBuf,
    pub nametag_ibuf: VkRetainedBuf,
    pub hud_static_vbuf: VkRetainedBuf,
    pub hud_static_ibuf: VkRetainedBuf,
    pub ui_vbuf: VkRetainedBuf,
    pub ui_ibuf: VkRetainedBuf,
    pub retained_lit_vbuf: VkRetainedBuf,
    pub retained_lit_ibuf: VkRetainedBuf,
    pub retained_entity_box_buf: VkRetainedBuf,
    retained_entity_box_sets: [vk::DescriptorSet; RETAINED_RING_SLOTS],
    retained_shader_box_runs: Vec<(u32, bool, u32, u32)>,
    pub particle_inst_buf: VkRetainedBuf,

    // Persistent append-only GPU mesh cache for extruded 2D item sprites (0 fence waits on append!)
    extruded_mesh_vb: FrameLinearArena,
    extruded_mesh_ib: FrameLinearArena,
    extruded_mesh_epoch: u64,
    extruded_mesh_slices: Vec<(i32, u32, u32)>,

    // Optional active shaderpack runtime (`None` = Shaders: OFF!)
    shader_pack: Option<ActiveShaderRuntime>,
    // Reusable zero-allocation scratch buffers for bucketing GPU-instanced entity boxes by texture layer
    shader_box_scratch: Vec<GpuEntityBoxInstance>,
    shader_opaque_box_runs: Vec<(u32, bool, u32, u32)>,
    shader_trans_box_runs: Vec<(u32, bool, u32, u32)>,
    shader_box_buckets: Vec<((u32, bool), u32, u32)>,
    shader_box_lut: Vec<u16>,
    shader_box_keys: Vec<u16>,
}

/// Active Vulkan shaderpack runtime: either third-party OptiFine/Iris `.zip` or Native Valk Next-Gen.
pub(super) enum ActiveShaderRuntime {
    OptiFine(Box<crate::shaderpack::vk_pipeline::VkShaderPackRuntime>),
    ValkNative(Box<crate::valk_shaders::VkValkShaderRuntime>),
}

impl ActiveShaderRuntime {
    #[inline]
    pub(super) fn needs_resize(&self, w: u32, h: u32, rp: vk::RenderPass) -> bool {
        match self {
            Self::OptiFine(sp) => sp.needs_resize(w, h, rp),
            Self::ValkNative(vk) => vk.needs_resize(w, h, rp),
        }
    }

    pub(super) fn resize(&mut self, w: u32, h: u32, rp: vk::RenderPass) -> Result<(), String> {
        match self {
            Self::OptiFine(sp) => sp.resize(w, h, rp),
            Self::ValkNative(vk) => vk.resize(w, h, rp),
        }
    }

    #[inline]
    pub(super) fn shadow_params_if_enabled(&self) -> Option<(f32, f32)> {
        match self {
            Self::OptiFine(sp) => sp.shadow_params_if_enabled(),
            Self::ValkNative(vk) => vk.shadow_params_if_enabled(),
        }
    }

    #[inline]
    pub(super) fn pack_name(&self) -> &str {
        match self {
            Self::OptiFine(sp) => sp.pack.entry.name.as_str(),
            Self::ValkNative(vk) => vk.pack_name.as_str(),
        }
    }

    #[inline]
    pub(super) fn has_heavy_gbuffer(&self) -> bool {
        match self {
            Self::OptiFine(sp) => sp.has_heavy_gbuffer(),
            Self::ValkNative(_) => false,
        }
    }

    #[cfg(test)]
    #[inline]
    pub(super) fn last_subpass_labels(&self) -> &[String] {
        match self {
            Self::OptiFine(sp) => &sp.last_subpass_labels,
            Self::ValkNative(vk) => &vk.last_subpass_labels,
        }
    }
}

impl VkFastRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn try_new(
        wgpu_device: &wgpu::Device,
        window: Option<&Arc<Window>>,
        width: u32,
        height: u32,
        wgpu_format: wgpu::TextureFormat,
        vsync: bool,
        ui_glint_view: vk::ImageView,
        ui_glint_sampler: VkSamplerKind,
        has_dual_present_queue: bool,
        initial_arena_bytes: u64,
    ) -> Result<Self, String> {
        let (
            instance,
            device,
            physical_device,
            queue,
            queue_family_index,
            has_swapchain_ext,
            has_fse_ext,
        ) = unsafe {
            wgpu_device.as_hal::<HalVulkan, _, _>(|opt| {
                let hal_dev = opt.ok_or_else(|| "not a Vulkan device".to_string())?;
                let exts = hal_dev.enabled_device_extensions();
                let has_sc = exts.iter().any(|e| *e == khr::swapchain::NAME);
                let has_fse = exts.iter().any(|e| *e == ext::full_screen_exclusive::NAME);
                Ok::<_, String>((
                    hal_dev.shared_instance().raw_instance().clone(),
                    hal_dev.raw_device().clone(),
                    hal_dev.raw_physical_device(),
                    hal_dev.raw_queue(),
                    hal_dev.queue_family_index(),
                    has_sc,
                    has_fse,
                ))
            })?
        };
        if window.is_some() && !has_swapchain_ext {
            return Err("VK_KHR_swapchain not enabled on device".to_string());
        }

        let mem_props = unsafe { instance.get_physical_device_memory_properties(physical_device) };
        let dev_props = unsafe { instance.get_physical_device_properties(physical_device) };
        let dev_features = unsafe { instance.get_physical_device_features(physical_device) };
        let min_ubo_align = dev_props.limits.min_uniform_buffer_offset_alignment.max(64);
        let min_ssbo_align = dev_props.limits.min_storage_buffer_offset_alignment.max(64);
        let max_draw_indirect_count = dev_props.limits.max_draw_indirect_count.max(1);
        let device_supports_mdi = dev_features.multi_draw_indirect != 0
            && dev_features.draw_indirect_first_instance != 0;
        let device_supports_mdi_count = device_supports_mdi
            && dev_props.api_version >= vk::API_VERSION_1_2
            && wgpu_device
                .features()
                .contains(wgpu::Features::MULTI_DRAW_INDIRECT_COUNT);

        let color_format = map_wgpu_format_to_vk(wgpu_format)
            .ok_or_else(|| format!("unsupported format {:?}", wgpu_format))?;
        let (depth_format, depth_sampled, hiz_format_ok) =
            choose_vk_depth_format(&instance, physical_device)?;

        let render_pass_present = create_render_pass(
            &device,
            color_format,
            depth_format,
            vk::ImageLayout::PRESENT_SRC_KHR,
            false,
        )?;
        let render_pass_present_hiz = create_render_pass(
            &device,
            color_format,
            depth_format,
            vk::ImageLayout::PRESENT_SRC_KHR,
            depth_sampled,
        )?;
        let render_pass_present_noclear = create_render_pass_ex(
            &device,
            color_format,
            depth_format,
            vk::ImageLayout::PRESENT_SRC_KHR,
            false,
            false,
            true,
        )?;
        let render_pass_present_noclear_nodepth = create_render_pass_ex(
            &device,
            color_format,
            depth_format,
            vk::ImageLayout::PRESENT_SRC_KHR,
            false,
            false,
            false,
        )?;
        let render_pass_offscreen = create_render_pass(
            &device,
            color_format,
            depth_format,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            false,
        )?;
        let render_pass_offscreen_hiz = create_render_pass(
            &device,
            color_format,
            depth_format,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            depth_sampled,
        )?;
        let render_pass_offscreen_noclear = create_render_pass_ex(
            &device,
            color_format,
            depth_format,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            false,
            false,
            true,
        )?;
        let render_pass_offscreen_noclear_nodepth = create_render_pass_ex(
            &device,
            color_format,
            depth_format,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            false,
            false,
            false,
        )?;
        let render_pass_world_aa = create_render_pass_world_aa(
            &device,
            color_format,
            depth_format,
            false,
        )?;
        let render_pass_world_aa_hiz = create_render_pass_world_aa(
            &device,
            color_format,
            depth_format,
            depth_sampled,
        )?;
        let hiz = if hiz_format_ok {
            match crate::hiz::HizGpuState::new(&device, mem_props) {
                Ok(state) => Some(Arc::new(std::sync::Mutex::new(state))),
                Err(e) => {
                    log::warn!("VkFast Hi-Z occlusion culling unavailable ({e}); continuing without Hi-Z");
                    None
                }
            }
        } else {
            log::info!(
                "VkFast Hi-Z disabled (depth_format={depth_format:?}, depth_sampled={depth_sampled})"
            );
            None
        };

        let swapchain = if let Some(win) = window {
            let entry = unsafe {
                wgpu_device.as_hal::<HalVulkan, _, _>(|opt| {
                    opt.unwrap().shared_instance().entry().clone()
                })
            };
            let surface = create_win32_or_platform_surface(&entry, &instance, win)?;
            let surface_loader = khr::surface::Instance::new(&entry, &instance);
            let swapchain_loader = khr::swapchain::Device::new(&instance, &device);
            let fse_loader = if has_fse_ext && fse_env_enabled() {
                Some(ext::full_screen_exclusive::Device::new(&instance, &device))
            } else {
                None
            };
            let sc = build_swapchain_state(
                &device,
                physical_device,
                &mem_props,
                surface_loader,
                swapchain_loader,
                fse_loader,
                surface,
                vk::SwapchainKHR::null(),
                render_pass_present,
                width.max(1),
                height.max(1),
                color_format,
                depth_format,
                depth_sampled,
                vsync,
                false,
                false,
                0,
            )?;
            Some(sc)
        } else {
            None
        };

        let max_anisotropy = if dev_features.sampler_anisotropy != 0 {
            let limit = f32::from(crate::hardware::terrain_anisotropy_limit());
            dev_props.limits.max_sampler_anisotropy.clamp(1.0, limit)
        } else {
            1.0
        };
        let samplers = create_six_samplers(&device, max_anisotropy)?;


        let pipelines = pipelines::build_all_vk_pipelines(&device, render_pass_present)?;

        // The resolve targets survive texture cache resets. Their color/depth sets and
        // the custom sky must never be recycled as skin or UI descriptors.
        let persistent_textures = (2 * (MAX_FRAMES_IN_FLIGHT + 2) + 1) as u32;
        let frame_pool_sizes = [
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::SAMPLED_IMAGE)
                .descriptor_count(persistent_textures),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::SAMPLER)
                .descriptor_count(persistent_textures),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                .descriptor_count((MAX_FRAMES_IN_FLIGHT * (4 + RETAINED_RING_SLOTS)) as u32),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                .descriptor_count((MAX_FRAMES_IN_FLIGHT * 4 + RETAINED_RING_SLOTS) as u32),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::STORAGE_BUFFER)
                .descriptor_count((MAX_FRAMES_IN_FLIGHT * RETAINED_RING_SLOTS) as u32),
        ];
        let frame_desc_pool = unsafe {
            device
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(
                            (MAX_FRAMES_IN_FLIGHT * (6 + RETAINED_RING_SLOTS) + RETAINED_RING_SLOTS) as u32
                                + persistent_textures,
                        )
                        .pool_sizes(&frame_pool_sizes),
                    None,
                )
                .map_err(|e| format!("create frame desc pool: {e:?}"))?
        };

        let panorama_set = unsafe {
            device.allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(frame_desc_pool)
                    .set_layouts(&[pipelines.tex2d_dsl]),
            ).map_err(|e| format!("alloc panorama set: {e:?}"))?[0]
        };

        let is_high_tier = initial_arena_bytes >= 12 * 1024 * 1024;
        let is_med_tier = initial_arena_bytes >= 8 * 1024 * 1024;
        let particle_inst_cap = if is_med_tier { 256 * 1024 } else { 128 * 1024 };
        let particle_inst_buf = VkRetainedBuf::new(
            &device,
            &mem_props,
            particle_inst_cap,
            vk::BufferUsageFlags::STORAGE_BUFFER,
        )?;

        // Cached texture descriptor pool (resettable on resource reload / overflow)
        let tex_desc_pool = create_tex_desc_pool(&device)?;
        let quad_slab_pool_sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::STORAGE_BUFFER)
            .descriptor_count(64)];
        let quad_slab_desc_pool = unsafe {
            device
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(64)
                        .pool_sizes(&quad_slab_pool_sizes),
                    None,
                )
                .map_err(|e| format!("create quad slab desc pool: {e:?}"))?
        };

        let ui_uniform_stride =
            align_up(std::mem::size_of::<UiUniforms>() as u64, min_ubo_align);
        let ui_uniform_ring = VkRetainedBuf::new(
            &device,
            &mem_props,
            ui_uniform_stride * MAX_FRAMES_IN_FLIGHT as u64,
            vk::BufferUsageFlags::UNIFORM_BUFFER,
        )?;

        // Allocate 3 frame slots
        let mut frames = Vec::with_capacity(MAX_FRAMES_IN_FLIGHT);
        for _ in 0..MAX_FRAMES_IN_FLIGHT {
            let cmd_pool = unsafe {
                device
                    .create_command_pool(
                        &vk::CommandPoolCreateInfo::default()
                            .queue_family_index(queue_family_index)
                            .flags(vk::CommandPoolCreateFlags::TRANSIENT),
                        None,
                    )
                    .map_err(|e| format!("create cmd pool: {e:?}"))?
            };
            let cmd_buf = unsafe {
                device
                    .allocate_command_buffers(
                        &vk::CommandBufferAllocateInfo::default()
                            .command_pool(cmd_pool)
                            .level(vk::CommandBufferLevel::PRIMARY)
                            .command_buffer_count(1),
                    )
                    .map_err(|e| format!("alloc cmd buf: {e:?}"))?[0]
            };
            let async_rp_pool = unsafe {
                device
                    .create_command_pool(
                        &vk::CommandPoolCreateInfo::default()
                            .queue_family_index(queue_family_index)
                            .flags(vk::CommandPoolCreateFlags::TRANSIENT),
                        None,
                    )
                    .map_err(|e| format!("create async rp pool: {e:?}"))?
            };
            let async_rp_cmd = unsafe {
                device
                    .allocate_command_buffers(
                        &vk::CommandBufferAllocateInfo::default()
                            .command_pool(async_rp_pool)
                            .level(vk::CommandBufferLevel::PRIMARY)
                            .command_buffer_count(1),
                    )
                    .map_err(|e| format!("alloc async rp cmd: {e:?}"))?[0]
            };
            let secondary_cmd_pool = unsafe {
                device
                    .create_command_pool(
                        &vk::CommandPoolCreateInfo::default()
                            .queue_family_index(queue_family_index)
                            .flags(vk::CommandPoolCreateFlags::TRANSIENT),
                        None,
                    )
                    .map_err(|e| format!("create secondary cmd pool: {e:?}"))?
            };
            let secondary_cmd_buf = unsafe {
                device
                    .allocate_command_buffers(
                        &vk::CommandBufferAllocateInfo::default()
                            .command_pool(secondary_cmd_pool)
                            .level(vk::CommandBufferLevel::SECONDARY)
                            .command_buffer_count(1),
                    )
                    .map_err(|e| format!("alloc secondary cmd buf: {e:?}"))?[0]
            };
            let in_flight_fence = unsafe {
                device
                    .create_fence(
                        &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                        None,
                    )
                    .map_err(|e| format!("create fence: {e:?}"))?
            };
            let image_available_sem = unsafe {
                device
                    .create_semaphore(&vk::SemaphoreCreateInfo::default(), None)
                    .map_err(|e| format!("create sem: {e:?}"))?
            };
            let arena_bytes = initial_arena_bytes.max(MIN_INITIAL_ARENA_BYTES);
            let arena = FrameLinearArena::new(&device, &mem_props, arena_bytes)?;
            let layouts = [
                pipelines.camera_dsl,
                pipelines.entity_light_dsl,
                pipelines.glint_ubo_dsl,
                pipelines.entity_box_ssbo_dsl,
                pipelines.dropped_block_ssbo_dsl,
                pipelines.nametag_dsl,
            ];
            let sets = unsafe {
                device
                    .allocate_descriptor_sets(
                        &vk::DescriptorSetAllocateInfo::default()
                            .descriptor_pool(frame_desc_pool)
                            .set_layouts(&layouts),
                    )
                    .map_err(|e| format!("alloc frame sets: {e:?}"))?
            };
            let p_layouts = [pipelines.particle_inst_dsl; RETAINED_RING_SLOTS];
            let p_sets_vec = unsafe {
                device
                    .allocate_descriptor_sets(
                        &vk::DescriptorSetAllocateInfo::default()
                            .descriptor_pool(frame_desc_pool)
                            .set_layouts(&p_layouts),
                    )
                    .map_err(|e| format!("alloc particle inst sets: {e:?}"))?
            };
            let particle_inst_sets: [vk::DescriptorSet; RETAINED_RING_SLOTS] =
                std::array::from_fn(|r| p_sets_vec[r]);
            let (
                camera_set,
                entity_light_set,
                glint_set,
                entity_box_set,
                dropped_block_set,
                nametag_set,
            ) = (sets[0], sets[1], sets[2], sets[3], sets[4], sets[5]);
            write_frame_slot_descriptors(
                &device,
                arena.buffer,
                camera_set,
                entity_light_set,
                glint_set,
                entity_box_set,
                dropped_block_set,
                nametag_set,
            );
            for (r, &pset) in particle_inst_sets.iter().enumerate() {
                let g_info = [vk::DescriptorBufferInfo::default()
                    .buffer(arena.buffer)
                    .offset(0)
                    .range(std::mem::size_of::<ParticleGlobalsUniform>() as u64)];
                let s_info = [vk::DescriptorBufferInfo::default()
                    .buffer(particle_inst_buf.slot_buffer(r))
                    .offset(0)
                    .range(vk::WHOLE_SIZE)];
                let p_writes = [
                    vk::WriteDescriptorSet::default()
                        .dst_set(pset)
                        .dst_binding(0)
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER_DYNAMIC)
                        .buffer_info(&g_info),
                    vk::WriteDescriptorSet::default()
                        .dst_set(pset)
                        .dst_binding(1)
                        .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                        .buffer_info(&s_info),
                ];
                unsafe {
                    device.update_descriptor_sets(&p_writes, &[]);
                }
            }
            frames.push(FrameSlot {
                cmd_pool,
                cmd_buf,
                async_rp_pool,
                async_rp_cmd,
                secondary_cmd_pool,
                secondary_cmd_buf,
                in_flight_fence,
                image_available_sem,
                arena,
                camera_set,
                entity_light_set,
                glint_set,
                entity_box_set,
                dropped_block_set,
                nametag_set,
                particle_inst_sets,
            });
        }

        let (ui_vb_cap, ui_ib_cap) = if is_med_tier {
            (256 * 1024, 128 * 1024)
        } else {
            (128 * 1024, 64 * 1024)
        };
        let (nametag_vb_cap, nametag_ib_cap) = if is_med_tier {
            (256 * 1024, 128 * 1024)
        } else {
            (64 * 1024, 32 * 1024)
        };
        let (retained_lit_vb_cap, retained_lit_ib_cap) = if is_high_tier {
            (2 * 1024 * 1024, 512 * 1024)
        } else if is_med_tier {
            (1024 * 1024, 256 * 1024)
        } else {
            (256 * 1024, 64 * 1024)
        };
        let cloud_vbuf = VkRetainedBuf::new(&device, &mem_props, 64 * 1024, vk::BufferUsageFlags::VERTEX_BUFFER)?;
        let cloud_ibuf = VkRetainedBuf::new(&device, &mem_props, 32 * 1024, vk::BufferUsageFlags::INDEX_BUFFER)?;
        let nametag_vbuf = VkRetainedBuf::new(&device, &mem_props, nametag_vb_cap, vk::BufferUsageFlags::VERTEX_BUFFER)?;
        let nametag_ibuf = VkRetainedBuf::new(&device, &mem_props, nametag_ib_cap, vk::BufferUsageFlags::INDEX_BUFFER)?;
        let hud_static_vbuf = VkRetainedBuf::new(&device, &mem_props, 64 * 1024, vk::BufferUsageFlags::VERTEX_BUFFER)?;
        let hud_static_ibuf = VkRetainedBuf::new(&device, &mem_props, 32 * 1024, vk::BufferUsageFlags::INDEX_BUFFER)?;
        let ui_vbuf = VkRetainedBuf::new(&device, &mem_props, ui_vb_cap, vk::BufferUsageFlags::VERTEX_BUFFER)?;
        let ui_ibuf = VkRetainedBuf::new(&device, &mem_props, ui_ib_cap, vk::BufferUsageFlags::INDEX_BUFFER)?;
        let retained_lit_vbuf = VkRetainedBuf::new(&device, &mem_props, retained_lit_vb_cap, vk::BufferUsageFlags::VERTEX_BUFFER)?;
        let retained_lit_ibuf = VkRetainedBuf::new(&device, &mem_props, retained_lit_ib_cap, vk::BufferUsageFlags::INDEX_BUFFER)?;
        let retained_box_cap = if is_med_tier { 256 * 1024 } else { 64 * 1024 };
        let retained_entity_box_buf = VkRetainedBuf::new(
            &device,
            &mem_props,
            retained_box_cap,
            vk::BufferUsageFlags::STORAGE_BUFFER | vk::BufferUsageFlags::VERTEX_BUFFER,
        )?;
        let ret_box_layouts = [pipelines.entity_box_ssbo_dsl; RETAINED_RING_SLOTS];
        let ret_box_sets_vec = unsafe {
            device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(frame_desc_pool)
                        .set_layouts(&ret_box_layouts),
                )
                .map_err(|e| format!("alloc retained entity box sets: {e:?}"))?
        };
        let retained_entity_box_sets: [vk::DescriptorSet; RETAINED_RING_SLOTS] =
            std::array::from_fn(|r| ret_box_sets_vec[r]);
        for (r, &rset) in retained_entity_box_sets.iter().enumerate() {
            let b_info = [vk::DescriptorBufferInfo::default()
                .buffer(retained_entity_box_buf.slot_buffer(r))
                .offset(0)
                .range(vk::WHOLE_SIZE)];
            let write = [vk::WriteDescriptorSet::default()
                .dst_set(rset)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::STORAGE_BUFFER_DYNAMIC)
                .buffer_info(&b_info)];
            unsafe {
                device.update_descriptor_sets(&write, &[]);
            }
        }
        let extruded_mesh_vb = FrameLinearArena::new(&device, &mem_props, 2 * 1024 * 1024)?;
        let extruded_mesh_ib = FrameLinearArena::new(&device, &mem_props, 1024 * 1024)?;

        let want_async_present = swapchain.is_some()
            && std::env::var("VALKYRIA_ASYNC_PRESENT")
                .map(|v| v != "0" && !v.eq_ignore_ascii_case("false"))
                .unwrap_or(true);
        let present_queue = if has_dual_present_queue {
            Some(unsafe { device.get_device_queue(queue_family_index, 1) })
        } else {
            None
        };
        let slot_fence_pending: Arc<[AtomicBool; MAX_FRAMES_IN_FLIGHT]> = Arc::new([
            AtomicBool::new(false),
            AtomicBool::new(false),
            AtomicBool::new(false),
        ]);
        let device_lost = Arc::new(AtomicBool::new(false));
        let (swapchain, async_present) = if want_async_present
            && let Some(sc) = swapchain
        {
            let fences = [
                frames[0].in_flight_fence,
                frames[1].in_flight_fence,
                frames[2].in_flight_fence,
            ];
            let sems = [
                frames[0].image_available_sem,
                frames[1].image_available_sem,
                frames[2].image_available_sem,
            ];
            let handle = AsyncPresentHandle::spawn(
                device.clone(),
                physical_device,
                queue,
                present_queue,
                queue_family_index,
                mem_props,
                render_pass_present,
                render_pass_present_hiz,
                hiz.as_ref().map(Arc::clone),
                color_format,
                sc,
                fences,
                sems,
                Arc::clone(&slot_fence_pending),
                Arc::clone(&device_lost),
            )?;
            (None, Some(handle))
        } else {
            (swapchain, None)
        };

        #[cfg(test)]
        let gpu_prof_ns_per_tick = dev_props.limits.timestamp_period as f64;
        #[cfg(test)]
        let gpu_prof_pool = unsafe {
            device
                .create_query_pool(
                    &vk::QueryPoolCreateInfo::default()
                        .query_type(vk::QueryType::TIMESTAMP)
                        .query_count((32 * MAX_FRAMES_IN_FLIGHT) as u32),
                    None,
                )
                .unwrap_or(vk::QueryPool::null())
        };

        Ok(Self {
            pipelines,
            instance,
            device,
            physical_device,
            queue,
            mem_props,
            min_ubo_align,
            min_ssbo_align,
            depth_format,
            depth_sampled,
            device_supports_mdi,
            device_supports_mdi_count,
            max_draw_indirect_count,
            swapchain,
            async_present,
            slot_fence_pending,
            device_lost,
            slot_acq_sem: [None; MAX_FRAMES_IN_FLIGHT],
            active_sc_gen: 1,
            offscreen: None,
            test_force_secondary_offscreen: false,
            test_force_hiz: false,
            #[cfg(test)]
            test_disable_hiz: false,
            #[cfg(test)]
            gpu_prof_enabled: false,
            #[cfg(test)]
            gpu_prof_pool,
            #[cfg(test)]
            gpu_prof_ns_per_tick,
            #[cfg(test)]
            last_gpu_prof_slot: None,
            color_format,
            render_pass_present,
            render_pass_present_hiz,
            render_pass_present_noclear,
            render_pass_present_noclear_nodepth,
            render_pass_offscreen,
            render_pass_offscreen_hiz,
            render_pass_offscreen_noclear,
            render_pass_offscreen_noclear_nodepth,
            render_pass_world_aa,
            render_pass_world_aa_hiz,
            world_aa: std::array::from_fn(|_| None),
            trail_slot: None,
            hiz,
            hiz_active: false,
            hiz_has_prev_frame: false,
            hiz_prev_vp: [[0.0; 4]; 4],
            hiz_prev_cam_vp: [[0.0; 4]; 4],
            hiz_prev_cam_pos: [0.0; 3],
            hiz_prev_chunks_version: 0,
            hiz_prev_has_fp_pass: false,
            hiz_backoff_frames: 0,
            slot_hiz_cull_meta: [None; MAX_FRAMES_IN_FLIGHT],
            last_hiz_cmds_loc: None,
            samplers,
            frame_desc_pool,
            panorama_set,
            tex_desc_pool,
            quad_slab_desc_pool,
            quad_slab_sets: FastHashMap::with_capacity_and_hasher(8, Default::default()),
            quad_slab_cached_bufs: Vec::with_capacity(8),
            quad_slab_sets_scratch: Vec::with_capacity(8),
            hot_tex2d_cache: [(VkTexHandle::null(), vk::DescriptorSet::null()); 17],
            tex2d_cache: FastHashMap::with_capacity_and_hasher(256, Default::default()),
            hot_ui_cache: [(VkTexHandle::null(), vk::DescriptorSet::null()); 6],
            hot_ui_cursor: 0,
            ui_tex_cache: FastHashMap::with_capacity_and_hasher(64, Default::default()),
            ui_glint_view,
            ui_glint_sampler,
            ui_uniform_ring,
            ui_uniform_stride,
            frames,
            frame_idx: 0,
            frame_seq: 0,
            cloud_vbuf,
            cloud_ibuf,
            nametag_vbuf,
            nametag_ibuf,
            hud_static_vbuf,
            hud_static_ibuf,
            ui_vbuf,
            ui_ibuf,
            retained_lit_vbuf,
            retained_lit_ibuf,
            retained_entity_box_buf,
            retained_entity_box_sets,
            retained_shader_box_runs: Vec::new(),
            particle_inst_buf,
            extruded_mesh_vb,
            extruded_mesh_ib,
            extruded_mesh_epoch: 0,
            extruded_mesh_slices: Vec::new(),
            shader_pack: None,
            shader_box_scratch: Vec::new(),
            shader_opaque_box_runs: Vec::new(),
            shader_trans_box_runs: Vec::new(),
            shader_box_buckets: Vec::new(),
            shader_box_lut: Vec::new(),
            shader_box_keys: Vec::new(),
        })
    }


    /// Loads or disables (`None`) a compiled OptiFine / Iris shaderpack cleanly on the live Vulkan device.
    pub(crate) fn set_shader_pack(
        &mut self,
        pack: Option<crate::shaderpack::CompiledShaderPack>,
    ) -> Result<(), String> {
        if let Some(ref ap) = self.async_present {
            ap.drain();
        }
        self.wait_idle();
        let Some(mut compiled) = pack else {
            self.shader_pack = None;
            self.hiz_has_prev_frame = false;
            self.hiz_active = false;
            self.hiz_backoff_frames = 0;
            if let Some(ref hiz_arc) = self.hiz
                && let Ok(mut h) = hiz_arc.lock()
            {
                h.invalidate();
            }
            return Ok(());
        };
        // Keep the installed runtime alive through all validation and pipeline
        // creation. A rejected switch must leave it available for the next frame.
        // Hardware capability guard for older GPUs: verify MRT attachment limits, clamp shadow
        // resolution to `maxImageDimension2D`, and downgrade unsupported HDR colortex formats
        // (e.g. R11G11B10F / Rgba32F on legacy Intel/GCN) to Rgba16F or Rgba8 cleanly.
        let dev_props = unsafe {
            self.instance
                .get_physical_device_properties(self.physical_device)
        };
        if compiled.native_valk.is_some() {
            let max_dim = dev_props.limits.max_image_dimension2_d.clamp(512, 4096);
            if let Some(ref mut vcfg) = compiled.native_valk {
                if vcfg.shadow_resolution > max_dim {
                    vcfg.shadow_resolution = max_dim;
                }
            }
            let d32_features = unsafe {
                self.instance
                    .get_physical_device_format_properties(self.physical_device, vk::Format::D32_SFLOAT)
                    .optimal_tiling_features
            };
            if !d32_features.contains(
                vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT | vk::FormatFeatureFlags::SAMPLED_IMAGE,
            ) {
                return Err("GPU lacks sampled D32_SFLOAT depth required by Valk Next-Gen Shaders".to_string());
            }
            let hdr_features = unsafe {
                self.instance
                    .get_physical_device_format_properties(
                        self.physical_device,
                        vk::Format::R16G16B16A16_SFLOAT,
                    )
                    .optimal_tiling_features
            };
            let req_hdr = vk::FormatFeatureFlags::COLOR_ATTACHMENT
                | vk::FormatFeatureFlags::SAMPLED_IMAGE
                | vk::FormatFeatureFlags::STORAGE_IMAGE;
            if !hdr_features.contains(req_hdr) {
                return Err("GPU lacks RGBA16F storage/color support required by Valk Next-Gen Shaders".to_string());
            }
            let (w, h, final_rp) = if let Some(ref ap) = self.async_present {
                let ext = unpack_extent_u64(ap.shared.swapchain_extent_wh.load(Ordering::Acquire));
                (ext.width.max(1), ext.height.max(1), self.render_pass_present)
            } else if let Some(ref sc) = self.swapchain {
                (sc.extent.width.max(1), sc.extent.height.max(1), self.render_pass_present)
            } else if let Some(ref off) = self.offscreen {
                (off.extent.width.max(1), off.extent.height.max(1), self.render_pass_offscreen)
            } else {
                (1280, 720, self.render_pass_offscreen)
            };
            let max_aniso = dev_props.limits.max_sampler_anisotropy;
            let rt = crate::valk_shaders::VkValkShaderRuntime::new(
                &self.device,
                self.queue,
                self.frames[0].cmd_pool,
                &self.mem_props,
                self.min_ubo_align,
                max_aniso,
                w,
                h,
                final_rp,
                self.pipelines.dropped_block_ssbo_dsl,
                self.pipelines.particle_inst_dsl,
                &compiled,
            )?;
            self.shader_pack = Some(ActiveShaderRuntime::ValkNative(Box::new(rt)));
            self.hiz_has_prev_frame = false;
            self.hiz_active = false;
            self.hiz_backoff_frames = 0;
            if let Some(ref hiz_arc) = self.hiz
                && let Ok(mut h) = hiz_arc.lock()
            {
                h.invalidate();
            }
            return Ok(());
        }
        let max_color_atts = dev_props.limits.max_color_attachments as usize;
        let max_pack_mrts = compiled
            .programs
            .values()
            .map(|p| p.draw_buffers.len())
            .max()
            .unwrap_or(1)
            .max(compiled.config.unified_opaque_dbs.len())
            .max(compiled.config.unified_pass4_dbs.len());
        if max_pack_mrts > max_color_atts {
            return Err(format!(
                "Shaderpack '{}' requires {} color attachments, but this GPU only supports {}",
                compiled.report.pack_name, max_pack_mrts, max_color_atts
            ));
        }
        let max_dim = dev_props.limits.max_image_dimension2_d.clamp(256, 4096);
        if compiled.config.shadow_map_resolution > max_dim {
            log::warn!(
                "Clamping shaderpack '{}' shadow resolution from {} to GPU max {}",
                compiled.report.pack_name,
                compiled.config.shadow_map_resolution,
                max_dim
            );
            compiled.config.shadow_map_resolution = max_dim;
        }
        let d32_features = unsafe {
            self.instance
                .get_physical_device_format_properties(self.physical_device, vk::Format::D32_SFLOAT)
                .optimal_tiling_features
        };
        if !d32_features.contains(
            vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT | vk::FormatFeatureFlags::SAMPLED_IMAGE,
        ) {
            return Err(format!(
                "GPU does not support sampled D32_SFLOAT depth required by shaderpack '{}'",
                compiled.report.pack_name
            ));
        }
        let req_color_feats = vk::FormatFeatureFlags::COLOR_ATTACHMENT | vk::FormatFeatureFlags::SAMPLED_IMAGE;
        let rgba16f_ok = unsafe {
            self.instance
                .get_physical_device_format_properties(
                    self.physical_device,
                    vk::Format::R16G16B16A16_SFLOAT,
                )
                .optimal_tiling_features
                .contains(req_color_feats)
        };
        for slot in 0..crate::shaderpack::MAX_COLORTEX {
            if (compiled.config.colortex_active_mask & (1u16 << slot)) == 0 {
                continue;
            }
            let fmt = compiled.config.colortex_formats[slot];
            let vk_fmt = fmt.to_vk_format();
            let feats = unsafe {
                self.instance
                    .get_physical_device_format_properties(self.physical_device, vk_fmt)
                    .optimal_tiling_features
            };
            if !feats.contains(req_color_feats) {
                let fallback = if rgba16f_ok {
                    crate::shaderpack::ColortexFormat::Rgba16F
                } else {
                    crate::shaderpack::ColortexFormat::Rgba8
                };
                log::warn!(
                    "GPU lacks COLOR_ATTACHMENT|SAMPLED for colortex{slot} ({fmt:?}); falling back to {fallback:?}"
                );
                compiled.config.colortex_formats[slot] = fallback;
            }
        }
        let (w, h, final_rp) = if let Some(ref ap) = self.async_present {
            let ext = unpack_extent_u64(ap.shared.swapchain_extent_wh.load(Ordering::Acquire));
            (ext.width.max(1), ext.height.max(1), self.render_pass_present)
        } else if let Some(ref sc) = self.swapchain {
            (
                sc.extent.width.max(1),
                sc.extent.height.max(1),
                self.render_pass_present,
            )
        } else if let Some(ref off) = self.offscreen {
            (
                off.extent.width.max(1),
                off.extent.height.max(1),
                self.render_pass_offscreen,
            )
        } else {
            (1280, 720, self.render_pass_offscreen)
        };
        let rt = crate::shaderpack::vk_pipeline::VkShaderPackRuntime::new(
            &self.device,
            self.queue,
            self.frames[0].cmd_pool,
            &self.mem_props,
            self.min_ubo_align,
            w,
            h,
            final_rp,
            self.pipelines.dropped_block_ssbo_dsl,
            self.pipelines.particle_inst_dsl,
            compiled,
        )?;
        self.shader_pack = Some(ActiveShaderRuntime::OptiFine(Box::new(rt)));
        self.hiz_has_prev_frame = false;
        self.hiz_active = false;
        self.hiz_backoff_frames = 0;
        if let Some(ref hiz_arc) = self.hiz
            && let Ok(mut h) = hiz_arc.lock()
        {
            h.invalidate();
        }
        Ok(())
    }

    #[inline]
    pub(crate) fn has_shader_pack(&self) -> bool {
        self.shader_pack.is_some()
    }

    #[inline]
    pub(crate) fn shader_shadow_params(&self) -> Option<(f32, f32)> {
        self.shader_pack
            .as_ref()
            .and_then(|sp| sp.shadow_params_if_enabled())
    }

    pub(crate) fn active_shader_pack_name(&self) -> Option<&str> {
        self.shader_pack.as_ref().map(|sp| sp.pack_name())
    }


    pub(crate) fn has_swapchain(&self) -> bool {
        self.swapchain.is_some() || self.async_present.is_some()
    }

    pub(crate) fn present_mode_label(&self) -> &'static str {
        if let Some(ref ap) = self.async_present {
            if ap.dual_queue {
                if ap.shared.vsync_flag.load(Ordering::Relaxed) {
                    "VkFast-DualQ-Fifo"
                } else if ap.shared.exclusive_active.load(Ordering::Relaxed) {
                    "VkFast-DualQ-FSE"
                } else {
                    "VkFast-DualQ-Imm"
                }
            } else if ap.shared.vsync_flag.load(Ordering::Relaxed) {
                "VkFast-Async-Fifo"
            } else if ap.shared.exclusive_active.load(Ordering::Relaxed) {
                "VkFast-Async-FSE"
            } else {
                "VkFast-Async-Imm"
            }
        } else {
            match self.swapchain.as_ref() {
                Some(sc) if sc.vsync => "VkFast-Fifo",
                Some(sc) if sc.fse_acquired => "VkFast-FSE",
                Some(_) => "VkFast-Immediate",
                None => "VkFast-Offscreen",
            }
        }
    }

    /// Toggle `VK_EXT_full_screen_exclusive` on the active Vulkan swapchain (for `F11` fullscreen
    /// and Alt-Tab focus transitions). Returns `true` if true exclusive scanout is currently active.
    pub(crate) fn set_fullscreen_exclusive(
        &mut self,
        enabled: bool,
        hmonitor: isize,
        width: u32,
        height: u32,
    ) -> bool {
        if let Some(ref ap) = self.async_present {
            if ap.dual_queue {
                unsafe {
                    let _ = self.device.queue_wait_idle(self.queue);
                }
                self.slot_acq_sem = [None; MAX_FRAMES_IN_FLIGHT];
            }
            if let Some(ref tx) = ap.tx {
                let (ack_tx, ack_rx) = std::sync::mpsc::channel();
                if tx
                    .send(PresentMsg::SetFullscreenExclusive {
                        enabled,
                        hmonitor,
                        width,
                        height,
                        ack: ack_tx,
                    })
                    .is_ok()
                {
                    if let Ok((active, new_gen)) = ack_rx.recv() {
                        self.active_sc_gen = new_gen;
                        return active;
                    }
                    return false;
                }
            }
            return false;
        }
        if let Some(ref mut sc) = self.swapchain {
            return apply_fullscreen_exclusive_in_place(
                &self.device,
                self.physical_device,
                self.queue,
                &self.mem_props,
                self.render_pass_present,
                self.color_format,
                sc,
                enabled,
                hmonitor,
                width,
                height,
            );
        }
        false
    }

    /// Synchronously drain the Stage-3 async Submit/Present thread and wait for `VkQueue` idle
    /// before `wgpu::Queue` submits, fallback rendering, resource reload, or swapchain destruction.
    #[inline]
    pub(crate) fn drain_async_present(&self) {
        if let Some(ref ap) = self.async_present {
            if ap.dual_queue {
                unsafe {
                    let _ = self.device.queue_wait_idle(self.queue);
                }
            }
            ap.drain();
        }
    }

    /// Read back an offscreen image (already in `TRANSFER_SRC_OPTIMAL` after `render_hot_frame`)
    /// directly via `ash` for zero-interference pixel-parity verification.
    pub(crate) fn readback_offscreen_rgba(
        &mut self,
        image: vk::Image,
        width: u32,
        height: u32,
    ) -> Result<Vec<u8>, String> {
        let byte_len = (width as u64) * (height as u64) * 4;
        let (buf, mem, mapped) = alloc_host_coherent_buffer(
            &self.device,
            &self.mem_props,
            byte_len.max(256),
            vk::BufferUsageFlags::TRANSFER_DST,
        )?;
        let slot_idx = self.frame_idx % MAX_FRAMES_IN_FLIGHT;
        let slot = &self.frames[slot_idx];
        let cmd = slot.cmd_buf;
        let fence = slot.in_flight_fence;
        unsafe {
            if self.slot_fence_pending[slot_idx].load(Ordering::Acquire) {
                wait_fence_safe(&self.device, fence, &self.device_lost)?;
                self.slot_fence_pending[slot_idx].store(false, Ordering::Release);
            }
            self.device
                .reset_command_pool(slot.cmd_pool, vk::CommandPoolResetFlags::empty())
                .map_err(|e| format!("reset cmd pool readback: {e:?}"))?;
            self.device
                .begin_command_buffer(
                    cmd,
                    &vk::CommandBufferBeginInfo::default()
                        .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
                )
                .map_err(|e| format!("begin readback cmd: {e:?}"))?;
            let region = vk::BufferImageCopy::default()
                .buffer_offset(0)
                .buffer_row_length(0)
                .buffer_image_height(0)
                .image_subresource(vk::ImageSubresourceLayers {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    mip_level: 0,
                    base_array_layer: 0,
                    layer_count: 1,
                })
                .image_offset(vk::Offset3D { x: 0, y: 0, z: 0 })
                .image_extent(vk::Extent3D {
                    width,
                    height,
                    depth: 1,
                });
            let pre_copy_barrier = [vk::MemoryBarrier::default()
                .src_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)
                .dst_access_mask(vk::AccessFlags::TRANSFER_READ)];
            self.device.cmd_pipeline_barrier(
                cmd,
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT,
                vk::PipelineStageFlags::TRANSFER,
                vk::DependencyFlags::empty(),
                &pre_copy_barrier,
                &[],
                &[],
            );
            self.device.cmd_copy_image_to_buffer(
                cmd,
                image,
                vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                buf,
                &[region],
            );
            self.device
                .end_command_buffer(cmd)
                .map_err(|e| format!("end readback cmd: {e:?}"))?;
            self.device
                .reset_fences(&[fence])
                .map_err(|e| format!("reset readback fence: {e:?}"))?;
            let cmd_bufs = [cmd];
            let submit = vk::SubmitInfo::default().command_buffers(&cmd_bufs);
            self.device
                .queue_submit(self.queue, &[submit], fence)
                .map_err(|e| format!("submit readback: {e:?}"))?;
            wait_fence_safe(&self.device, fence, &self.device_lost)?;
            self.slot_fence_pending[slot_idx].store(false, Ordering::Release);
            let mut out = vec![0u8; byte_len as usize];
            std::ptr::copy_nonoverlapping(mapped.0, out.as_mut_ptr(), byte_len as usize);
            self.device.unmap_memory(mem);
            self.device.destroy_buffer(buf, None);
            self.device.free_memory(mem, None);
            Ok(out)
        }
    }

    pub(crate) fn is_lost(&self) -> bool {
        self.device_lost.load(Ordering::Acquire)
    }

    pub(crate) fn mark_lost(&self) {
        self.device_lost.store(true, Ordering::Release);
    }

    pub(crate) fn reset_world(&mut self) {
        self.wait_idle();
        self.hiz_has_prev_frame = false;
        self.hiz_active = false;
        self.hiz_backoff_frames = 0;
        self.last_hiz_cmds_loc = None;
        self.slot_hiz_cull_meta.fill(None);
        if let Some(hiz) = &self.hiz && let Ok(mut h) = hiz.lock() {
            h.invalidate();
        }
    }

    pub(crate) fn reset_hiz_backoff(&mut self) {
        self.hiz_has_prev_frame = false;
        self.hiz_active = false;
        self.hiz_backoff_frames = 0;
        self.slot_hiz_cull_meta.fill(None);
        if let Some(hiz) = &self.hiz && let Ok(mut h) = hiz.lock() {
            h.invalidate();
        }
    }

    /// Resolve & cache a persistent `@group(3)` storage-buffer descriptor set for each `QuadAtomSlab`.
    pub(super) fn prepare_quad_slab_sets(&mut self, slabs: &[vk::Buffer]) -> Result<(), String> {
        if self.quad_slab_cached_bufs.as_slice() == slabs {
            return Ok(());
        }
        self.quad_slab_cached_bufs.clear();
        self.quad_slab_cached_bufs.extend_from_slice(slabs);
        self.quad_slab_sets_scratch.clear();
        for &buf in slabs {
            let ds = if let Some(&cached) = self.quad_slab_sets.get(&buf) {
                cached
            } else {
                let layouts = [self.pipelines.quad_ssbo_dsl];
                let set = unsafe {
                    self.device
                        .allocate_descriptor_sets(
                            &vk::DescriptorSetAllocateInfo::default()
                                .descriptor_pool(self.quad_slab_desc_pool)
                                .set_layouts(&layouts),
                        )
                        .map_err(|e| format!("alloc quad slab ds: {e:?}"))?[0]
                };
                let b_info = [vk::DescriptorBufferInfo::default()
                    .buffer(buf)
                    .offset(0)
                    .range(vk::WHOLE_SIZE)];
                let write = [vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
                    .buffer_info(&b_info)];
                unsafe {
                    self.device.update_descriptor_sets(&write, &[]);
                }
                self.quad_slab_sets.insert(buf, set);
                set
            };
            self.quad_slab_sets_scratch.push(ds);
        }
        Ok(())
    }

    pub(crate) fn wait_idle(&self) {
        if let Some(ref ap) = self.async_present {
            if ap.dual_queue {
                unsafe {
                    let _ = self.device.queue_wait_idle(self.queue);
                }
            }
            ap.drain();
        } else {
            unsafe {
                let _ = self.device.queue_wait_idle(self.queue);
            }
        }
    }

    /// Reads the 10 hardware GPU timestamps (`T0..T9`) for the most recently profiled primary frame
    /// and returns `[hiz_cull, rp_clear, solid, cutout, opaque_ents, sky_water_part, nametag_fp, hud_end_rp, hiz_build, total_gpu]` in µs.
    #[cfg(test)]
    pub(crate) fn read_gpu_timestamps_us(&self) -> Option<[f64; 10]> {
        self.wait_idle();
        let slot = self.last_gpu_prof_slot?;
        if self.gpu_prof_pool == vk::QueryPool::null() || self.gpu_prof_ns_per_tick <= 0.0 {
            return None;
        }
        let mut raw = [0u64; 10];
        let qbase = (slot as u32) * 32;
        unsafe {
            self.device
                .get_query_pool_results(
                    self.gpu_prof_pool,
                    qbase,
                    &mut raw,
                    vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WAIT,
                )
                .ok()?;
        }
        let scale_us = self.gpu_prof_ns_per_tick * 1e-3;
        let mut out = [0.0f64; 10];
        for i in 0..9 {
            out[i] = raw[i + 1].saturating_sub(raw[i]) as f64 * scale_us;
        }
        out[9] = raw[9].saturating_sub(raw[0]) as f64 * scale_us;
        Some(out)
    }

    #[cfg(test)]
    pub(crate) fn read_shader_subpass_timestamps_us(&self) -> Vec<(String, f64)> {
        self.wait_idle();
        let Some(slot) = self.last_gpu_prof_slot else {
            return Vec::new();
        };
        let Some(ref sp) = self.shader_pack else {
            return Vec::new();
        };
        if self.gpu_prof_pool == vk::QueryPool::null() || self.gpu_prof_ns_per_tick <= 0.0 {
            return Vec::new();
        }
        let labels = sp.last_subpass_labels();
        let n = labels.len().min(11);
        if n == 0 {
            return Vec::new();
        }
        let mut raw = [0u64; 22];
        let qbase = (slot as u32) * 32 + 10;
        unsafe {
            if self
                .device
                .get_query_pool_results(
                    self.gpu_prof_pool,
                    qbase,
                    &mut raw[..n * 2],
                    vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WAIT,
                )
                .is_err()
            {
                return Vec::new();
            }
        }
        let scale_us = self.gpu_prof_ns_per_tick * 1e-3;
        (0..n)
            .map(|i| {
                let dt = raw[i * 2 + 1].saturating_sub(raw[i * 2]) as f64 * scale_us;
                (labels[i].clone(), dt)
            })
            .collect()
    }

    /// Diagnostic readback for tests: waits for GPU idle and returns `(total_cmds, culled_cmds)`
    /// from the most recent Hi-Z cull pass via `HOST_CACHED` atomic cull stats.
    #[cfg(test)]
    pub(crate) fn last_hiz_culled_counts(&self) -> (u32, u32) {
        self.wait_idle();
        let Some((slot_idx, _off, len)) = self.last_hiz_cmds_loc else {
            return (0, 0);
        };
        let culled = self
            .hiz
            .as_ref()
            .and_then(|h| h.lock().ok().map(|g| g.read_slot_cull_stats(slot_idx).0))
            .unwrap_or(0);
        (len as u32, culled)
    }

    pub(crate) fn resize(&mut self, width: u32, height: u32, vsync: bool) {
        self.resize_inner(width, height, vsync, false);
    }

    pub(super) fn resize_inner(&mut self, width: u32, height: u32, vsync: bool, force: bool) {
        if width == 0 || height == 0 {
            return;
        }
        if let Some(ref ap) = self.async_present {
            if ap.dual_queue {
                unsafe {
                    let _ = self.device.queue_wait_idle(self.queue);
                }
                self.slot_acq_sem = [None; MAX_FRAMES_IN_FLIGHT];
            }
            if let Some(ref tx) = ap.tx {
                let (ack_tx, ack_rx) = std::sync::mpsc::channel();
                if tx
                    .send(PresentMsg::Resize {
                        width,
                        height,
                        vsync,
                        force,
                        ack: ack_tx,
                    })
                    .is_ok()
                {
                    if let Ok(new_gen) = ack_rx.recv() {
                        self.active_sc_gen = new_gen;
                    }
                }
            }
            return;
        }
        if let Some(ref mut sc) = self.swapchain {
            resize_swapchain_in_place(
                &self.device,
                self.physical_device,
                self.queue,
                &self.mem_props,
                self.render_pass_present,
                self.color_format,
                sc,
                width,
                height,
                vsync,
                force,
            );
        }
    }

    /// Ensure cached offscreen framebuffer matches `(vk_image, vk_view, width, height)`.
    pub(super) fn ensure_offscreen_target(
        &mut self,
        image: vk::Image,
        view: vk::ImageView,
        width: u32,
        height: u32,
    ) -> Result<vk::Framebuffer, String> {
        let extent = vk::Extent2D {
            width: width.max(1),
            height: height.max(1),
        };
        if let Some(ref off) = self.offscreen
            && off.image == image
            && off.view == view
            && off.extent == extent
        {
            return Ok(off.framebuffer);
        }
        if let Some(old) = self.offscreen.take() {
            self.wait_idle();
            unsafe {
                self.device.destroy_framebuffer(old.framebuffer, None);
                self.device.destroy_image_view(old.depth_view, None);
                self.device.destroy_image(old.depth_image, None);
                self.device.free_memory(old.depth_mem, None);
            }
        }
        let (depth_image, depth_mem, depth_view) = create_depth_attachment(
            &self.device,
            &self.mem_props,
            extent.width,
            extent.height,
            self.depth_format,
            self.depth_sampled,
        )?;
        let attachments = [view, depth_view];
        let fb = unsafe {
            self.device
                .create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(self.render_pass_offscreen)
                        .attachments(&attachments)
                        .width(extent.width)
                        .height(extent.height)
                        .layers(1),
                    None,
                )
                .map_err(|e| format!("create offscreen fb: {e:?}"))?
        };
        self.offscreen = Some(OffscreenTarget {
            image,
            view,
            framebuffer: fb,
            extent,
            depth_image,
            depth_mem,
            depth_view,
        });
        Ok(fb)
    }
}

impl Drop for VkFastRenderer {
    fn drop(&mut self) {
        if let Some(mut ap) = self.async_present.take() {
            if ap.dual_queue {
                unsafe {
                    let _ = self.device.queue_wait_idle(self.queue);
                }
            }
            ap.shutdown();
        } else {
            self.wait_idle();
        }
        // Destroy active OptiFine/Iris shaderpack Vulkan resources before tearing down device!
        self.shader_pack = None;
        unsafe {
            if let Some(off) = self.offscreen.take() {
                self.device.destroy_framebuffer(off.framebuffer, None);
                self.device.destroy_image_view(off.depth_view, None);
                self.device.destroy_image(off.depth_image, None);
                self.device.free_memory(off.depth_mem, None);
            }
            for aa_slot in &mut self.world_aa {
                if let Some(aa) = aa_slot.take() {
                    self.device.destroy_framebuffer(aa.fb, None);
                    self.device.destroy_image_view(aa.color_view, None);
                    self.device.destroy_image(aa.color_image, None);
                    self.device.free_memory(aa.color_mem, None);
                    self.device.destroy_image_view(aa.depth_view, None);
                    self.device.destroy_image(aa.depth_image, None);
                    self.device.free_memory(aa.depth_mem, None);
                }
            }
            if let Some(mut sc) = self.swapchain.take() {
                release_fse_if_acquired(&mut sc);
                destroy_swapchain_attachments(&self.device, &mut sc);
                sc.swapchain_loader.destroy_swapchain(sc.swapchain, None);
                sc.surface_loader.destroy_surface(sc.surface, None);
            }
            for slot in self.frames.drain(..) {
                self.device.destroy_fence(slot.in_flight_fence, None);
                self.device.destroy_semaphore(slot.image_available_sem, None);
                self.device.destroy_command_pool(slot.cmd_pool, None);
                self.device.destroy_command_pool(slot.async_rp_pool, None);
                self.device.destroy_command_pool(slot.secondary_cmd_pool, None);
                drop(slot.arena);
            }
            self.device.destroy_descriptor_pool(self.frame_desc_pool, None);
            self.device.destroy_descriptor_pool(self.tex_desc_pool, None);
            self.device.destroy_descriptor_pool(self.quad_slab_desc_pool, None);
            #[cfg(test)]
            if self.gpu_prof_pool != vk::QueryPool::null() {
                self.device.destroy_query_pool(self.gpu_prof_pool, None);
            }

            for p in [
                self.pipelines.p_solid,
                self.pipelines.p_solid_exp,
                self.pipelines.p_cutout,
                self.pipelines.p_cutout_exp,
                self.pipelines.p_solid_greedy,
                self.pipelines.p_solid_greedy_grade,
                self.pipelines.p_solid_greedy_far,
                self.pipelines.p_solid_greedy_far_grade,
                self.pipelines.p_solid_greedy_exp,
                self.pipelines.p_solid_greedy_far_exp,
                self.pipelines.p_cutout_greedy,
                self.pipelines.p_cutout_greedy_grade,
                self.pipelines.p_cutout_greedy_far,
                self.pipelines.p_cutout_greedy_far_grade,
                self.pipelines.p_cutout_greedy_exp,
                self.pipelines.p_cutout_greedy_far_exp,
                self.pipelines.p_translucent_greedy,
                self.pipelines.p_translucent_greedy_grade,
                self.pipelines.p_translucent_greedy_far,
                self.pipelines.p_translucent_greedy_far_grade,
                self.pipelines.p_translucent_greedy_exp,
                self.pipelines.p_translucent_greedy_far_exp,
                self.pipelines.p_translucent,
                self.pipelines.p_translucent_exp,
                self.pipelines.p_crack,
                self.pipelines.p_particle,
                self.pipelines.p_particle_inst,
                self.pipelines.p_entity,
                self.pipelines.p_entity_culled,
                self.pipelines.p_paper_doll,
                self.pipelines.p_entity_translucent,
                self.pipelines.p_entity_additive,
                self.pipelines.p_entity_crack,
                self.pipelines.p_fp_overlay,
                self.pipelines.p_entity_box_opaque,
                self.pipelines.p_entity_box_glint,
                self.pipelines.p_entity_box_translucent,
                self.pipelines.p_dropped_block,
                self.pipelines.p_dropped_block_glint,
                self.pipelines.p_extruded_item,
                self.pipelines.p_extruded_item_glint,
                self.pipelines.p_glint,
                self.pipelines.p_line,
                self.pipelines.p_sky_backdrop,
                self.pipelines.p_sky_star,
                self.pipelines.p_sky_star_static,
                self.pipelines.p_sky_world,
                self.pipelines.p_sky_celestial,
                self.pipelines.p_sky_end,
                self.pipelines.p_sky_tex_world,
                self.pipelines.p_cloud_depth,
                self.pipelines.p_cloud_color,
                self.pipelines.p_shadow,
                self.pipelines.p_world_border,
                self.pipelines.p_ui_depth,
                self.pipelines.p_crosshair_invert_depth,
                self.pipelines.p_nametag,
                self.pipelines.p_fallback_blit,
                self.pipelines.p_fxaa,
                self.pipelines.p_trails,
                self.pipelines.p_copy_world,
                self.pipelines.p_menu_focus,
            ] {
                self.device.destroy_pipeline(p, None);
            }
            for pl in [
                self.pipelines.terrain_pl,
                self.pipelines.terrain_array_pl,
                self.pipelines.sky_tex_pl,
                self.pipelines.line_pl,
                self.pipelines.entity_pl,
                self.pipelines.entity_box_pl,
                self.pipelines.entity_box_glint_pl,
                self.pipelines.dropped_block_pl,
                self.pipelines.dropped_block_glint_pl,
                self.pipelines.glint_pl,
                self.pipelines.ui_pl,
                self.pipelines.nametag_pl,
                self.pipelines.particle_inst_pl,
                self.pipelines.fallback_blit_pl,
                self.pipelines.menu_focus_pl,
            ] {
                self.device.destroy_pipeline_layout(pl, None);
            }
            for dsl in [
                self.pipelines.camera_dsl,
                self.pipelines.tex2d_dsl,
                self.pipelines.entity_light_dsl,
                self.pipelines.glint_ubo_dsl,
                self.pipelines.entity_box_ssbo_dsl,
                self.pipelines.dropped_block_ssbo_dsl,
                self.pipelines.ui_dsl,
                self.pipelines.nametag_dsl,
                self.pipelines.particle_inst_dsl,
                self.pipelines.quad_ssbo_dsl,
            ] {
                self.device.destroy_descriptor_set_layout(dsl, None);
            }
            for s in self.samplers {
                self.device.destroy_sampler(s, None);
            }
            self.device.destroy_render_pass(self.render_pass_present, None);
            self.device.destroy_render_pass(self.render_pass_present_hiz, None);
            self.device.destroy_render_pass(self.render_pass_present_noclear, None);
            self.device
                .destroy_render_pass(self.render_pass_present_noclear_nodepth, None);
            self.device.destroy_render_pass(self.render_pass_offscreen, None);
            self.device.destroy_render_pass(self.render_pass_offscreen_hiz, None);
            self.device.destroy_render_pass(self.render_pass_offscreen_noclear, None);
            self.device
                .destroy_render_pass(self.render_pass_offscreen_noclear_nodepth, None);
            self.device.destroy_render_pass(self.render_pass_world_aa, None);
            self.device.destroy_render_pass(self.render_pass_world_aa_hiz, None);
        }
    }
}

impl VkFastRenderer {
    pub(super) fn ensure_world_aa_target(
        &mut self,
        slot_idx: usize,
        extent: vk::Extent2D,
    ) -> Result<(vk::Framebuffer, vk::ImageView, vk::DescriptorSet), String> {
        let w = extent.width.max(1);
        let h = extent.height.max(1);
        if let Some(ref aa) = self.world_aa[slot_idx]
            && aa.width == w
            && aa.height == h
        {
            return Ok((aa.fb, aa.depth_view, aa.ds));
        }

        // Reuse both persistent sets on resize, one pair per frame slot.
        // Slot `slot_idx`'s in-flight fence has already been waited on by the caller!
        let reused_ds = if let Some(old) = self.world_aa[slot_idx].take() {
            unsafe {
                self.device.destroy_framebuffer(old.fb, None);
                self.device.destroy_image_view(old.color_view, None);
                self.device.destroy_image(old.color_image, None);
                self.device.free_memory(old.color_mem, None);
                self.device.destroy_image_view(old.depth_view, None);
                self.device.destroy_image(old.depth_image, None);
                self.device.free_memory(old.depth_mem, None);
            }
            Some((old.ds, old.depth_ds))
        } else {
            None
        };

        let color_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(self.color_format)
            .extent(vk::Extent3D { width: w, height: h, depth: 1 })
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::SAMPLED)
            .sharing_mode(vk::SharingMode::EXCLUSIVE)
            .initial_layout(vk::ImageLayout::UNDEFINED);
        let color_image = unsafe {
            self.device
                .create_image(&color_info, None)
                .map_err(|e| format!("create world_aa color image: {e:?}"))?
        };
        let req = unsafe { self.device.get_image_memory_requirements(color_image) };
        let mem_type = find_memory_type(
            &self.mem_props,
            req.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )
        .or_else(|| find_memory_type(&self.mem_props, req.memory_type_bits, vk::MemoryPropertyFlags::empty()))
        .ok_or_else(|| "no compatible memory type for world_aa color".to_string())?;
        let color_mem = unsafe {
            self.device
                .allocate_memory(
                    &vk::MemoryAllocateInfo::default()
                        .allocation_size(req.size)
                        .memory_type_index(mem_type),
                    None,
                )
                .map_err(|e| format!("alloc world_aa color mem: {e:?}"))?
        };
        unsafe {
            self.device
                .bind_image_memory(color_image, color_mem, 0)
                .map_err(|e| format!("bind world_aa color mem: {e:?}"))?;
        }
        let color_view = unsafe {
            self.device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(color_image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(self.color_format)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                    None,
                )
                .map_err(|e| format!("create world_aa color view: {e:?}"))?
        };

        let (depth_image, depth_mem, depth_view) = create_depth_attachment(
            &self.device,
            &self.mem_props,
            w,
            h,
            self.depth_format,
            self.depth_sampled,
        )?;

        let atts = [color_view, depth_view];
        let fb = unsafe {
            self.device
                .create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(self.render_pass_world_aa)
                        .attachments(&atts)
                        .width(w)
                        .height(h)
                        .layers(1),
                    None,
                )
                .map_err(|e| format!("create world_aa fb: {e:?}"))?
        };

        let (ds, depth_ds) = if let Some(existing) = reused_ds {
            existing
        } else {
            let layouts = [self.pipelines.tex2d_dsl; 2];
            unsafe {
                let sets = self.device
                    .allocate_descriptor_sets(
                        &vk::DescriptorSetAllocateInfo::default()
                            .descriptor_pool(self.frame_desc_pool)
                            .set_layouts(&layouts),
                    )
                    .map_err(|e| format!("alloc world_aa ds: {e:?}"))?;
                (sets[0], sets[1])
            }
        };
        let img_info = [vk::DescriptorImageInfo::default()
            .image_view(color_view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let samp_info = [vk::DescriptorImageInfo::default()
            .sampler(self.samplers[VkSamplerKind::LinearClamp as usize])];
        let writes = [
            vk::WriteDescriptorSet::default()
                .dst_set(ds)
                .dst_binding(0)
                .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                .image_info(&img_info),
            vk::WriteDescriptorSet::default()
                .dst_set(ds)
                .dst_binding(1)
                .descriptor_type(vk::DescriptorType::SAMPLER)
                .image_info(&samp_info),
        ];
        unsafe {
            self.device.update_descriptor_sets(&writes, &[]);
        }

        if self.depth_sampled {
            let depth_info = [vk::DescriptorImageInfo::default()
                .image_view(depth_view)
                .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
            let bindings = [
                vk::WriteDescriptorSet::default()
                    .dst_set(depth_ds)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .image_info(&depth_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(depth_ds)
                    .dst_binding(1)
                    .descriptor_type(vk::DescriptorType::SAMPLER)
                    .image_info(&samp_info),
            ];
            unsafe { self.device.update_descriptor_sets(&bindings, &[]) };
        }
        self.world_aa[slot_idx] = Some(VkWorldAaTarget {
            width: w,
            height: h,
            color_image,
            color_mem,
            color_view,
            depth_image,
            depth_mem,
            depth_view,
            fb,
            ds,
            depth_ds,
        });
        Ok((fb, depth_view, ds))
    }
}

// ============================================================================
// Vulkan Helper Builders
// ============================================================================
