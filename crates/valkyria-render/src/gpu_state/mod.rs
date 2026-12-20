//! Core `GpuState` struct, device/pipeline initialization, lifecycle, and texture bind-group dispatch.

mod culling;
mod device;
mod frame_buffers;
mod frame_effects;
mod frame_entities;
mod frame_first_person;
mod frame_instances;
mod frame_render;
mod frame_textures;
mod frame_ui;
mod headless;
mod init;
mod pipelines;
mod screen_textures;
mod uploads;
mod visibility_grid;
mod wgpu_passes;

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

use glam::{Mat4, Vec3};
use valkyria_assets::{
    RgbaTexture, TextureMcmeta,
    extra_textures::{UnicodeFontAssets, load_texture_mcmeta_from_assets},
};
use valkyria_core::ChunkPos;
use valkyria_models::{
    EntityVertex, GpuDroppedBlockInstance, GpuDroppedBlockUvSet, GpuEntityBoxInstance, GpuExtrudedItemInstance,
    GpuExtrudedSpriteVertex, MobTextureKey,
};
use valkyria_particles::{GpuParticleInstance, ParticleVertex};
use valkyria_ui::{UiUniforms, UiVertex, VanillaHudBatches, VanillaHudState};
use valkyria_world::FastHashMap;
use wgpu::util::DeviceExt;
use winit::dpi::PhysicalSize;
use winit::window::Window;

use crate::camera::{CameraUniform, LineVertex};
use crate::glint_and_fb_capture::{
    ENCHANTED_ITEM_GLINT_TEXTURE_PATH, GlintUniform, LIGHTMAP_SIZE, LightmapTexture189, TorchFlickerState,
};
use crate::gpu_buffers::{
    ChunkGpuMesh, DrawIndexedIndirectArgs, FpOverlayTex, GpuTerrainVertex, QuadAtomGpuArena,
    TerrainGpuArena, TexBindGroup, VisibilityCacheKey, VkTexLayoutSyncer, classify_sampler,
    compute_block_mip_count, create_shared_quad_index_buffer,
};
use crate::mesher::{AtlasArrayLut, TerrainVertex};
use crate::perf_capture::LiveGpuPerfSample;
use crate::shaderpack;
use crate::sky_mesh::build_main_menu_panorama_mesh;
use crate::texture_caches::{
    DynamicTextureCache, DynamicUiIconCache, EntityLightUniformBuffer, EntityTextureArrayAtlas, ExtraEntityDrawCmd,
    LitEntityDrawCmd,
};
use crate::texture_upload::{
    build_block_atlas_array_resources, fit_rgba_to_size, load_archive_or_fallback, resolve_custom_skin_init,
    resolve_extra_entity_texture, resolve_mob_skin_texture, resolve_unicode_page_04_texture, select_sampler_for_mcmeta,
    transparent_cape_64x32, try_open_vanilla_archive, upload_rgba_texture, upload_rgba_texture_with_handle,
    upload_rgba_texture_with_mipmaps, vignette_luminance_to_alpha, white_1x1,
};
use crate::types::{
    DEFAULT_FOG_COLOR, DynamicTextureSlot, EntityBatchTexture, ExtraEntityTexture, GpuNametagCmd, GpuNametagVertex,
    MAX_BANNER_CACHE_ENTRIES, MAX_CAPE_CACHE_ENTRIES, MAX_MAP_CACHE_ENTRIES, MAX_SKIN_CACHE_ENTRIES,
    MAX_UI_ICON_CACHE_ENTRIES, NametagGlobalsUniform, ParticleGlobalsUniform, RenderResources, is_christmas_season,
    resolve_seasonal_chest_texture,
};
use crate::ui_batcher::{EntityDrawCmd, ScreenDrawCmd, mob_texture_key_index, mob_texture_key_name};
use crate::{hardware, hiz, vk_fast};

pub(crate) enum GpuTargetInit {
    Windowed(Arc<Window>),
    Offscreen { width: u32, height: u32 },
}

struct PanoramaResources {
    bg_custom: Option<(Arc<valkyria_assets::RgbaTexture>, TexBindGroup)>,
    bgs: [TexBindGroup; 6],
    cam_buf: wgpu::Buffer,
    cam_bg: wgpu::BindGroup,
    vbuf: wgpu::Buffer,
    ibuf: wgpu::Buffer,
    rt_a_view: wgpu::TextureView,
    rt_a_bg: wgpu::BindGroup,
    rt_b_view: wgpu::TextureView,
    rt_b_bg: wgpu::BindGroup,
    blur_h_bg: wgpu::BindGroup,
    blur_v_bg: wgpu::BindGroup,
    present_buf: wgpu::Buffer,
    present_bg: wgpu::BindGroup,
}

struct WorldTarget {
    size: [u32; 2],
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
}

pub(crate) struct GpuState {
    /// Declared FIRST so raw Vulkan pipelines, swapchain, fences, and ring buffers always wait
    /// idle and destroy strictly BEFORE `wgpu::Device`, terrain slabs, and the OS `Window` drop!
    pub(crate) vk_fast: Option<vk_fast::VkFastRenderer>,
    pub(crate) surface: Option<wgpu::Surface<'static>>,
    /// Held AFTER `vk_fast` and `surface` so swapchains always drop before the OS `Window` handle.
    pub(crate) _window: Option<Arc<Window>>,
    pub(crate) offscreen_color: Option<(wgpu::Texture, wgpu::TextureView, ash::vk::Image, ash::vk::ImageView)>,
    /// Lazy offscreen color target for rare `wgpu` fallback frames (Panorama/PaperDoll/Book/F2)
    /// when `vk_fast` owns the Vulkan swapchain directly.
    pub(crate) vk_fallback_color: Option<(wgpu::Texture, wgpu::TextureView, ash::vk::Image, ash::vk::ImageView)>,
    pub(crate) vk_tex_sync: Option<VkTexLayoutSyncer>,
    pub(crate) pending_vk_sync_2d: Vec<wgpu::BindGroup>,
    pub(crate) pending_vk_sync_array: Vec<wgpu::BindGroup>,
    pub(crate) pending_vk_sync_ui: Vec<wgpu::BindGroup>,
    pub(crate) pending_vk_wgpu_queue_flush: bool,
    pub(crate) wgpu_retained_stale: u8,
    pub(crate) vk_slab_refs_scratch: Vec<vk_fast::VkTerrainSlabRef>,
    pub(crate) vk_quad_slabs_scratch: Vec<ash::vk::Buffer>,
    pub(crate) vk_slab_refs_version: u64,
    pub(crate) vk_nametag_cmds_key: (u64, usize),
    pub(crate) vk_hud_static_cmds_valid: bool,
    pub(crate) vk_lit_cmds_scratch: Vec<vk_fast::VkLitDrawCmd>,
    pub(crate) vk_fp_extra_cmds_scratch: Vec<vk_fast::VkFpExtraDrawCmd>,
    pub(crate) vk_fp_overlay_cmds_scratch: Vec<vk_fast::VkFpOverlayDrawCmd>,
    pub(crate) vk_nametag_cmds_scratch: Vec<vk_fast::VkNametagDrawCmd>,
    pub(crate) vk_pre_hud_cmds_scratch: Vec<vk_fast::VkUiDrawCmd>,
    pub(crate) vk_hud_static_cmds_scratch: Vec<vk_fast::VkUiDrawCmd>,
    pub(crate) vk_ui_cmds_scratch: Vec<vk_fast::VkUiDrawCmd>,
    pub(crate) vk_paper_doll_verts_scratch: Vec<EntityVertex>,
    pub(crate) vk_paper_doll_indices_scratch: Vec<u32>,
    pub(crate) vk_paper_doll_cmds_scratch: Vec<vk_fast::VkPaperDollDrawCmd>,
    pub(crate) vk_post_doll_cmds_scratch: Vec<vk_fast::VkUiDrawCmd>,
    pub(crate) vk_tex_copy_staging: Vec<u8>,
    pub(crate) vk_tex_copy_ops: Vec<vk_fast::VkTexCopySpec>,
    pub(crate) vk_buf_copy_staging: Vec<u8>,
    pub(crate) vk_buf_copy_ops: Vec<vk_fast::VkBufCopySpec>,
    pub(crate) trans_sort_order_scratch: Vec<(f32, u32)>,
    pub(crate) trans_sort_reorder_scratch: Vec<([f32; 3], [u32; 6])>,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) config: wgpu::SurfaceConfiguration,
    pub(crate) depth_view: wgpu::TextureView,
    pipelines: pipelines::WgpuPipelineSet,
    pub(crate) particle_globals_buf: wgpu::Buffer,
    pub(crate) particle_inst_buf: wgpu::Buffer,
    pub(crate) particle_inst_bg: wgpu::BindGroup,
    pub(crate) particle_inst_cap: usize,
    pub(crate) uploaded_gpu_particles_version: u64,
    pub(crate) uploaded_gpu_particles_count: usize,
    pub(crate) camera_buf: wgpu::Buffer,
    pub(crate) last_camera_bytes: Option<[u8; std::mem::size_of::<CameraUniform>()]>,
    pub(crate) camera_bg: wgpu::BindGroup,
    pub(crate) atlas_texture: wgpu::Texture,
    pub(crate) atlas_mip_levels: u32,
    pub(crate) requested_block_mips: u32,
    pub(crate) effective_block_mipmap_cap: u32,
    pub(crate) atlas_array_texture: wgpu::Texture,
    pub(crate) atlas_array_bg: TexBindGroup,
    pub(crate) atlas_array_cutout_bg: TexBindGroup,
    pub(crate) atlas_array_lut: AtlasArrayLut,
    pub(crate) atlas_array_mip_levels: u32,
    pub(crate) item_atlas_texture: wgpu::Texture,
    pub(crate) atlas_bg: TexBindGroup,
    pub(crate) atlas_cutout_bg: TexBindGroup,
    pub(crate) item_atlas_3d_bg: TexBindGroup,
    pub(crate) particles_sheet_bg: TexBindGroup,
    pub(crate) explosion_bg: TexBindGroup,
    pub(crate) footprint_bg: TexBindGroup,
    pub(crate) shadow_bg: TexBindGroup,
    pub(crate) underwater_3d_bg: TexBindGroup,
    pub(crate) lightmap_texture: wgpu::Texture,
    pub(crate) lightmap_bg: TexBindGroup,
    pub(crate) fullbright_lightmap_bg: TexBindGroup,
    pub(crate) lightmap_cpu: LightmapTexture189,
    pub(crate) torch_flicker: TorchFlickerState,
    pub(crate) torch_flicker_accum: f32,
    pub(crate) last_render_instant: Instant,
    pub(crate) sun_bg: TexBindGroup,
    pub(crate) moon_bg: TexBindGroup,
    pub(crate) clouds_bg: TexBindGroup,
    pub(crate) rain_bg: TexBindGroup,
    pub(crate) snow_bg: TexBindGroup,
    pub(crate) end_sky_bg: TexBindGroup,
    panorama: PanoramaResources,
    cinematic: Option<(Arc<RgbaTexture>, TexBindGroup)>,
    lake_map: Option<(Arc<RgbaTexture>, TexBindGroup)>,
    pub(crate) forcefield_bg: TexBindGroup,
    pub(crate) glint_view: wgpu::TextureView,
    pub(crate) glint_mcmeta: TextureMcmeta,
    pub(crate) glint_tex_bg: TexBindGroup,
    pub(crate) glint_uniform_buf: wgpu::Buffer,
    pub(crate) glint_uniform_bg: wgpu::BindGroup,
    pub(crate) glint_world_item_uniform_buf: wgpu::Buffer,
    pub(crate) glint_world_item_uniform_bg: wgpu::BindGroup,
    pub(crate) glint_armor_uniform_buf: wgpu::Buffer,
    pub(crate) glint_armor_uniform_bg: wgpu::BindGroup,
    pub(crate) glint_paper_doll_armor_uniform_buf: wgpu::Buffer,
    pub(crate) glint_paper_doll_armor_uniform_bg: wgpu::BindGroup,
    pub(crate) last_glint_item: Option<(u64, Option<crate::glint_and_fb_capture::GlintStyle>)>,
    pub(crate) last_glint_world: Option<(u64, Option<crate::glint_and_fb_capture::GlintStyle>)>,
    pub(crate) last_glint_pd: Option<(u64, Option<crate::glint_and_fb_capture::GlintStyle>)>,
    pub(crate) last_entity_box_bytes: Vec<u8>,
    pub(crate) texture_bgl: wgpu::BindGroupLayout,
    pub(crate) ui_bgl: wgpu::BindGroupLayout,
    pub(crate) nearest_sampler: wgpu::Sampler,
    pub(crate) nearest_repeat_sampler: wgpu::Sampler,
    pub(crate) lightmap_sampler: wgpu::Sampler,
    pub(crate) repeat_sampler: wgpu::Sampler,
    pub(crate) atlas_mipmap_sampler: wgpu::Sampler,
    pub(crate) atlas_array_mipmap_sampler: wgpu::Sampler,
    pub(crate) filled_map_tex: wgpu::Texture,
    pub(crate) filled_map_bg: TexBindGroup,
    pub(crate) blank_map_bg: TexBindGroup,
    pub(crate) sign_font_bg: TexBindGroup,
    pub(crate) dynamic_banner_tex: wgpu::Texture,
    pub(crate) dynamic_banner_bg: TexBindGroup,
    pub(crate) custom_skin_tex: wgpu::Texture,
    pub(crate) custom_skin_bg: TexBindGroup,
    pub(crate) custom_cape_tex: wgpu::Texture,
    pub(crate) custom_cape_bg: TexBindGroup,
    pub(crate) skin_cache: DynamicTextureCache,
    pub(crate) banner_cache: DynamicTextureCache,
    pub(crate) map_cache: DynamicTextureCache,
    pub(crate) cape_cache: DynamicTextureCache,
    pub(crate) extra_entity_bgs: HashMap<ExtraEntityTexture, TexBindGroup>,
    pub(crate) is_christmas_season: bool,
    buffers: frame_buffers::FrameBuffers,
    pub(crate) extra_entity_packed_verts: Vec<EntityVertex>,
    pub(crate) extra_entity_packed_indices: Vec<u32>,
    pub(crate) extra_entity_draw_cmds: Vec<ExtraEntityDrawCmd>,
    pub(crate) wgpu_uploaded_retained_lit_version: u64,
    pub(crate) wgpu_uploaded_retained_lit_vbytes: u64,
    pub(crate) wgpu_uploaded_retained_lit_ibytes: u64,
    pub(crate) vk_uploaded_retained_lit_version: u64,
    pub(crate) lit_entity_packed_verts: Vec<EntityVertex>,
    pub(crate) lit_entity_packed_indices: Vec<u32>,
    pub(crate) lit_entity_draw_cmds: Vec<LitEntityDrawCmd>,
    pub(crate) lit_entity_group_map: FastHashMap<(EntityBatchTexture, u32, bool, bool, Option<u32>), u32>,
    pub(crate) lit_entity_order_scratch: Vec<(u32, usize, u32, Option<u32>)>,
    pub(crate) vk_lit_stream_plan_scratch: Vec<vk_fast::VkLitStreamBatch>,
    pub(crate) entity_light_uniforms: EntityLightUniformBuffer,
    pub(crate) last_perf: LiveGpuPerfSample,
    pub(crate) surface_copy_src: bool,
    pub(crate) supports_mdi: bool,
    pub(crate) start_instant: Instant,
    pub(crate) fixed_elapsed_ms: Option<u64>,
    // Dense slot-array chunk store + multi-slab GPU mega-buffer arena + indirect draw pipeline
    pub(crate) terrain_arena: TerrainGpuArena,
    pub(crate) quad_arena: QuadAtomGpuArena,
    pub(crate) shared_quad_ibuf: vk_fast::VkSharedBuffer,
    pub(crate) upload_pack_verts: Vec<GpuTerrainVertex>,
    pub(crate) upload_vert_sy_scratch: Vec<u8>,
    pub(crate) chunk_slots: Vec<Option<ChunkGpuMesh>>,
    pub(crate) free_chunk_slots: Vec<u32>,
    pub(crate) chunk_slot_map: FastHashMap<ChunkPos, u32>,
    pub(crate) chunks_version: u64,
    pub(crate) chunks_min_cx: i32,
    pub(crate) chunks_max_cx: i32,
    pub(crate) chunks_min_cz: i32,
    pub(crate) chunks_max_cz: i32,
    pub(crate) world_min_section_y: i32,
    pub(crate) world_max_nonempty_sy: i32,
    pub(crate) world_min_nonempty_sy: i32,
    pub(crate) translucent_slots: Vec<u32>,
    pub(crate) has_unsorted_translucent: bool,
    pub(crate) last_trans_sort_cam_pos: Option<[f32; 3]>,
    pub(crate) visibility_grid: visibility_grid::VisibilityGrid,
    pub(crate) slab_greedy_solid_cmds: Vec<Vec<DrawIndexedIndirectArgs>>,
    pub(crate) slab_solid_cmds: Vec<Vec<DrawIndexedIndirectArgs>>,
    pub(crate) slab_greedy_cutout_cmds: Vec<Vec<DrawIndexedIndirectArgs>>,
    pub(crate) slab_cutout_cmds: Vec<Vec<DrawIndexedIndirectArgs>>,
    pub(crate) slab_greedy_solid_bounds: Vec<Vec<hiz::GpuCullBounds>>,
    pub(crate) slab_solid_bounds: Vec<Vec<hiz::GpuCullBounds>>,
    pub(crate) slab_greedy_cutout_bounds: Vec<Vec<hiz::GpuCullBounds>>,
    pub(crate) slab_cutout_bounds: Vec<Vec<hiz::GpuCullBounds>>,
    pub(crate) indirect_cpu: Vec<DrawIndexedIndirectArgs>,
    pub(crate) indirect_bounds_cpu: Vec<hiz::GpuCullBounds>,
    pub(crate) far_cmds_scratch: Vec<DrawIndexedIndirectArgs>,
    pub(crate) far_bounds_scratch: Vec<hiz::GpuCullBounds>,
    pub(crate) greedy_solid_slab_draws: Vec<(usize, u64, u32)>,
    pub(crate) greedy_solid_far_slab_draws: Vec<(usize, u64, u32)>,
    pub(crate) solid_slab_draws: Vec<(usize, u64, u32)>,
    pub(crate) greedy_cutout_slab_draws: Vec<(usize, u64, u32)>,
    pub(crate) greedy_cutout_far_slab_draws: Vec<(usize, u64, u32)>,
    pub(crate) cutout_slab_draws: Vec<(usize, u64, u32)>,
    pub(crate) greedy_trans_slab_draws: Vec<(usize, u64, u32, bool)>,
    pub(crate) trans_slab_draws: Vec<(usize, u64, u32)>,
    // Dedicated 360-degree shadow-distance MDI cache (ONLY populated when Shaders: ON -> 0.000 us when OFF!)
    pub(crate) shadow_indirect_cpu: Vec<DrawIndexedIndirectArgs>,
    pub(crate) shadow_solid_slab_draws: Vec<(usize, u64, u32)>,
    pub(crate) shadow_cutout_slab_draws: Vec<(usize, u64, u32)>,
    pub(crate) last_shadow_vis_cache: Option<(u64, u32, i32, i32, i32, i32, i32, i32, i32)>,
    pub(crate) indirect_dirty: bool,
    pub(crate) visible_trans_chunks: Vec<(u32, u32)>,
    pub(crate) visible_greedy_trans_secs: Vec<(u32, u32, i32, i32)>,
    pub(crate) last_vis_cache: Option<VisibilityCacheKey>,
    pub(crate) last_vis_chunks: usize,
    pub(crate) last_vis_tris: u64,
    pub(crate) last_lightmap_key: Option<[u32; 7]>,
    pub(crate) last_selection_key: Option<[u32; 6]>,
    pub(crate) last_ui_uniform_bytes: Option<[u8; 16]>,
    pub(crate) last_fp_cam_bytes: Vec<u8>,
    pub(crate) last_fp_overlay_cam_bytes: Vec<u8>,
    pub(crate) last_cloud_cam_bytes: Option<[u8; std::mem::size_of::<CameraUniform>()]>,
    pub(crate) last_star_cam_bytes: Option<[u8; std::mem::size_of::<CameraUniform>()]>,
    pub(crate) last_hud_cache_key: Option<(u32, u32, u8, bool, u32, VanillaHudState)>,
    pub(crate) last_hud_version_key: Option<(u32, u32, u8, bool, u32, u64)>,
    pub(crate) last_ui_overlay_version: Option<(u32, u32, u64, u64)>,
    pub(crate) ui_retained_synced: bool,
    pub(crate) ui_overlay_stable_frames: u8,
    pub(crate) last_ui_pack_was_hud_only: bool,
    pub(crate) last_ui_has_glint: bool,
    // Zero-alloc per-frame scratch buffers
    pub(crate) fp_overlay_verts_scratch: Vec<EntityVertex>,
    pub(crate) fp_overlay_indices_scratch: Vec<u32>,
    pub(crate) fp_overlay_cmds_scratch: Vec<(FpOverlayTex, Range<u32>)>,
    pub(crate) paper_doll_lit_slots_scratch: Vec<u32>,
    pub(crate) pending_unicode_pages_scratch: Vec<u8>,
    pub(crate) initially_sorted_scratch: Vec<(ChunkPos, u32)>,
    pub(crate) uncapped_present_mode: wgpu::PresentMode,
    pub(crate) live_vsync: Option<bool>,
    pub(crate) crack_verts: Vec<TerrainVertex>,
    pub(crate) crack_indices: Vec<u32>,
    // Pass 3: 3D Entities across all 32 vanilla 1.8.9 mob/object/tile-entity skins + translucent/additive layer pass
    // Single-draw GPU-instanced `ModelBox` entity renderer (`entity_box.wgsl` + `Texture2DArray`)
    pub(crate) entity_tex_array: EntityTextureArrayAtlas,
    pub(crate) entity_box_buf: wgpu::Buffer,
    pub(crate) entity_box_bg: wgpu::BindGroup,
    pub(crate) entity_box_cap: usize,
    pub(crate) entity_box_staging: Vec<GpuEntityBoxInstance>,
    pub(crate) entity_box_resolved_layers: Vec<u32>,
    pub(crate) vk_uploaded_retained_boxes_key: (u64, u64),
    pub(crate) retained_box_resolved_layers: Vec<u32>,
    // Single-draw GPU-instanced dropped 3D blocks (`dropped_block.wgsl` + `dropped_block_glint.wgsl`)
    pub(crate) dropped_block_inst_buf: wgpu::Buffer,
    pub(crate) dropped_block_uv_buf: wgpu::Buffer,
    pub(crate) dropped_block_bg: wgpu::BindGroup,
    pub(crate) dropped_block_inst_cap: usize,
    pub(crate) dropped_block_uv_cap: usize,
    pub(crate) dropped_block_staging: Vec<GpuDroppedBlockInstance>,
    // Instanced GPU extruded 2D items (`extruded_item.wgsl` + `extruded_item_glint.wgsl`)
    pub(crate) extruded_mesh_epoch: u64,
    pub(crate) extruded_mesh_slices: Vec<(i32, u32, u32)>,
    pub(crate) extruded_mesh_verts_cpu: Vec<GpuExtrudedSpriteVertex>,
    pub(crate) extruded_mesh_indices_cpu: Vec<u32>,
    pub(crate) extruded_inst_buf: wgpu::Buffer,
    pub(crate) extruded_inst_bg: wgpu::BindGroup,
    pub(crate) extruded_inst_cap: usize,
    pub(crate) mob_skin_bgs: [TexBindGroup; 32],
    pub(crate) entity_packed_verts: Vec<EntityVertex>,
    pub(crate) entity_packed_indices: Vec<u32>,
    pub(crate) entity_draw_cmds: Vec<EntityDrawCmd>,
    // Pass 4: 1.8.9 Block Selection Wireframe + F3+B Debug Lines + Sky/Clouds/Weather/WorldBorder
    pub(crate) line_vbuf: wgpu::Buffer,
    pub(crate) last_selection_verts: [LineVertex; 24],
    pub(crate) cloud_camera_buf: wgpu::Buffer,
    pub(crate) cloud_camera_bg: wgpu::BindGroup,
    pub(crate) uploaded_cloud_version: u64,
    pub(crate) uploaded_cloud_vbytes: u64,
    pub(crate) uploaded_cloud_ibytes: u64,
    pub(crate) uploaded_cloud_index_count: u32,
    pub(crate) star_camera_buf: wgpu::Buffer,
    pub(crate) star_camera_bg: wgpu::BindGroup,
    pub(crate) static_star_vbuf: vk_fast::VkSharedBuffer,
    pub(crate) static_star_ibuf: vk_fast::VkSharedBuffer,
    pub(crate) static_star_index_count: u32,
    pub(crate) sky_void_line_verts: Vec<LineVertex>,
    // Pass 5: View-space First-Person Right Arm / 3D Held Item / FilledMap + 3D Overlays
    pub(crate) fp_camera_buf: wgpu::Buffer,
    pub(crate) fp_camera_bg: wgpu::BindGroup,
    pub(crate) fp_overlay_cam_buf: wgpu::Buffer,
    pub(crate) fp_overlay_cam_bg: wgpu::BindGroup,
    pub(crate) fp_extra_packed_verts: Vec<EntityVertex>,
    pub(crate) fp_extra_packed_indices: Vec<u32>,
    pub(crate) fp_extra_draw_cmds: Vec<(ExtraEntityTexture, Range<u32>)>,
    // World-Only FXAA 3.11 Anti-Aliasing (`fxaa.wgsl`) matching `VkFast` bit-for-bit
    pub(crate) menu_depth: Option<(wgpu::TextureView, wgpu::BindGroup)>,
    // Two world-only targets, never sampled while they are being rendered.
    motion_history: Option<WorldTarget>,
    world_aa_target: Option<WorldTarget>,
    pub(crate) nametag_globals_buf: wgpu::Buffer,
    pub(crate) nametag_anchors_buf: wgpu::Buffer,
    pub(crate) nametag_anchors_cap: usize,
    pub(crate) nametag_bg: wgpu::BindGroup,
    pub(crate) uploaded_nametag_version: u64,
    pub(crate) uploaded_nametag_vbytes: u64,
    pub(crate) uploaded_nametag_ibytes: u64,
    pub(crate) uploaded_nametag_cmds: Vec<GpuNametagCmd>,
    pub(crate) last_nametag_globals_bytes: Option<[u8; std::mem::size_of::<NametagGlobalsUniform>()]>,
    pub(crate) last_nametag_anchors_bytes: Vec<u8>,
    pub(crate) ui_uniform_buf: wgpu::Buffer,
    ui_textures: screen_textures::UiTextures,
    pub(crate) unicode_page_pngs: HashMap<u8, Vec<u8>>,
    pub(crate) unicode_page_cache: HashMap<u8, TexBindGroup>,
    pub(crate) unicode_page_missing: HashSet<u8>,
    pub(crate) block_icon_texture: wgpu::Texture,
    pub(crate) ui_icon_cache: DynamicUiIconCache,
    // Pass 6b: 3D Inventory Player Paper Doll (`GuiInventory.drawEntityOnScreen`)
    pub(crate) paper_doll_cam_buf: wgpu::Buffer,
    pub(crate) paper_doll_cam_bg: wgpu::BindGroup,
    // Pass 6b2: 3D Enchanting Table Book (`GuiEnchantment.java:81-137`)
    pub(crate) gui_book_cam_buf: wgpu::Buffer,
    pub(crate) gui_book_cam_bg: wgpu::BindGroup,
    // Pre-HUD layer buffer (Vignette, Pumpkin Blur, Portal Swirl, Sleep Tint, Spectator Vision)
    // drawn BEFORE `hud_static_vbuf` so a 1-quad vignette NEVER invalidates the cached HUD!
    pub(crate) pre_hud_verts: Vec<UiVertex>,
    pub(crate) pre_hud_indices: Vec<u32>,
    pub(crate) pre_hud_cmds: Vec<ScreenDrawCmd>,
    pub(crate) pre_hud_has_glint: bool,
    pub(crate) last_pre_hud_verts_bytes: Vec<u8>,
    pub(crate) last_pre_hud_indices_bytes: Vec<u8>,
    // Split static HUD buffer (never repacked/re-uploaded when Vignette, F3, Tab, Menus, or Nametags update!)
    pub(crate) hud_static_verts: Vec<UiVertex>,
    pub(crate) hud_static_indices: Vec<u32>,
    pub(crate) hud_static_cmds: Vec<ScreenDrawCmd>,
    pub(crate) hud_static_has_glint: bool,
    pub(crate) hud_batches: VanillaHudBatches,
    pub(crate) ui_packed_verts: Vec<UiVertex>,
    pub(crate) ui_packed_indices: Vec<u32>,
    pub(crate) ui_draw_cmds: Vec<ScreenDrawCmd>,
    // Pass 6c: Post-Paper-Doll UI overlay (cursor dragged item + hover tooltip drawn AFTER Pass 6b)
    pub(crate) post_doll_packed_verts: Vec<UiVertex>,
    pub(crate) post_doll_packed_indices: Vec<u32>,
    pub(crate) post_doll_draw_cmds: Vec<ScreenDrawCmd>,
    pub(crate) adapter_name: String,
    pub(crate) backend_name: String,
}

impl GpuState {
    pub(crate) fn new(window: Arc<Window>, resources: &RenderResources) -> Self {
        Self::new_with_target(GpuTargetInit::Windowed(window), resources)
    }

    pub(crate) fn new_offscreen(width: u32, height: u32, resources: &RenderResources) -> Self {
        let mut gpu = Self::new_with_target(GpuTargetInit::Offscreen { width, height }, resources);
        gpu.fixed_elapsed_ms = Some(0);
        gpu
    }

    #[inline]
    pub(crate) fn elapsed_ms(&self) -> u64 {
        self.fixed_elapsed_ms
            .unwrap_or_else(|| self.start_instant.elapsed().as_millis() as u64)
    }

    #[inline]
    pub(crate) fn elapsed_secs_f32(&self) -> f32 {
        match self.fixed_elapsed_ms {
            Some(ms) => (ms as f32) * 0.001,
            None => self.start_instant.elapsed().as_secs_f32(),
        }
    }

    pub(crate) fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("depth-buffer"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        tex.create_view(&wgpu::TextureViewDescriptor::default())
    }

    /// Live-toggle surface VSync (`PresentMode::Fifo` vs uncapped `Immediate`/`Mailbox`).
    pub(crate) fn set_vsync(&mut self, enabled: bool) {
        if self.live_vsync == Some(enabled) {
            return;
        }
        self.live_vsync = Some(enabled);
        let desired = if enabled {
            wgpu::PresentMode::Fifo
        } else {
            self.uncapped_present_mode
        };
        if self.config.present_mode != desired {
            self.config.present_mode = desired;
            if let Some(ref mut vk) = self.vk_fast
                && vk.has_swapchain()
            {
                vk.resize(self.config.width, self.config.height, enabled);
            } else if let Some(ref surface) = self.surface {
                surface.configure(&self.device, &self.config);
            }
        }
    }

    pub(crate) fn resize(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width > 0 && new_size.height > 0 {
            self.config.width = new_size.width;
            self.config.height = new_size.height;
            self.vk_fallback_color = None;
            if let Some(ref mut vk) = self.vk_fast
                && vk.has_swapchain()
            {
                vk.resize(new_size.width, new_size.height, self.live_vsync.unwrap_or(false));
            } else if let Some(ref surface) = self.surface {
                surface.configure(&self.device, &self.config);
            } else {
                if let Some(ref vk) = self.vk_fast {
                    vk.wait_idle();
                }
                self.offscreen_color = Some(Self::create_offscreen_color(
                    &self.device,
                    new_size.width,
                    new_size.height,
                    self.config.format,
                ));
            }
            self.depth_view = Self::create_depth_view(&self.device, new_size.width, new_size.height);
        }
    }

    /// Install, hot-reload, or disable an OptiFine / Iris shaderpack on the native Vulkan backend.
    pub(crate) fn set_shader_pack(&mut self, pack: Option<shaderpack::CompiledShaderPack>) -> Result<(), String> {
        let Some(ref mut vk) = self.vk_fast else {
            return if pack.is_none() {
                Ok(())
            } else {
                Err("OptiFine/Iris shaderpacks require the native Vulkan (VkFast) backend".to_string())
            };
        };
        vk.set_shader_pack(pack)
    }

    /// Returns `true` when an OptiFine / Iris shaderpack is actively loaded on `VkFast`.
    pub(crate) fn has_shader_pack(&self) -> bool {
        self.vk_fast.as_ref().is_some_and(|v| v.has_shader_pack())
    }

    /// Returns the active OptiFine / Iris shaderpack name, or `None` when `Shaders: OFF`.
    pub(crate) fn active_shader_pack_name(&self) -> Option<&str> {
        self.vk_fast.as_ref().and_then(|v| v.active_shader_pack_name())
    }

    pub(crate) fn set_fullscreen_exclusive(&mut self, enabled: bool, hmonitor: isize) -> bool {
        if let Some(ref mut vk) = self.vk_fast
            && vk.has_swapchain()
        {
            return vk.set_fullscreen_exclusive(enabled, hmonitor, self.config.width, self.config.height);
        }
        false
    }

    /// Configure the world's minimum vertical chunk-section Y coordinate (`0` for Minecraft 1.8.9
    /// `Y = 0..256`; `-4` for modern `Y = -64..320` Overworld). Must be set before uploading chunks
    /// for a world/dimension with negative sections.
    pub fn set_world_min_section_y(&mut self, min_sy: i32) {
        if self.world_min_section_y != min_sy {
            self.world_min_section_y = min_sy;
            self.visibility_grid.min_section_y = min_sy;
            self.visibility_grid.section_count = if min_sy == 0 {
                16
            } else {
                crate::mesher::MAX_TERRAIN_SECTIONS
            };
            self.visibility_grid.grid_version = u64::MAX;
            self.visibility_grid.reach_key = None;
            self.visibility_grid.baked_key = None;
            self.last_vis_cache = None;
            self.last_shadow_vis_cache = None;
            self.last_camera_bytes = None;
        }
    }

    #[allow(dead_code)]
    #[inline]
    pub fn world_min_section_y(&self) -> i32 {
        self.world_min_section_y
    }

    /// O(1) render-distance fog bound estimation from cached chunk bounding box corners.
    pub(crate) fn estimate_fog_bounds(&mut self, cam_pos: Vec3) -> (f32, f32) {
        if self.chunk_slot_map.is_empty() {
            return (96.0, 192.0);
        }
        self.rebuild_bfs_grid_if_needed();
        let x0 = self.chunks_min_cx as f32 * 16.0 + 8.0;
        let x1 = self.chunks_max_cx as f32 * 16.0 + 8.0;
        let z0 = self.chunks_min_cz as f32 * 16.0 + 8.0;
        let z1 = self.chunks_max_cz as f32 * 16.0 + 8.0;
        let dx = (x0 - cam_pos.x).abs().max((x1 - cam_pos.x).abs());
        let dz = (z0 - cam_pos.z).abs().max((z1 - cam_pos.z).abs());
        let render_dist = (dx * dx + dz * dz).sqrt().clamp(112.0, 512.0);
        let fog_end = render_dist;
        let fog_start = render_dist * 0.75;
        (fog_start, fog_end)
    }

    pub(crate) fn extra_entity_bind_group(&self, tex: ExtraEntityTexture) -> &TexBindGroup {
        let tex = resolve_seasonal_chest_texture(tex, self.is_christmas_season);
        match tex {
            ExtraEntityTexture::BlockAtlas => &self.atlas_bg,
            ExtraEntityTexture::ItemAtlas => &self.item_atlas_3d_bg,
            ExtraEntityTexture::FilledMap => &self.filled_map_bg,
            ExtraEntityTexture::SignFont => &self.sign_font_bg,
            ExtraEntityTexture::DynamicBanner => &self.dynamic_banner_bg,
            ExtraEntityTexture::CustomPlayerSkin => &self.custom_skin_bg,
            ExtraEntityTexture::CustomCape => &self.custom_cape_bg,
            ExtraEntityTexture::EndPortalSky => &self.end_sky_bg,
            ExtraEntityTexture::SkullSkeleton => &self.mob_skin_bgs[mob_texture_key_index(MobTextureKey::Skeleton)],
            ExtraEntityTexture::SkullWitherSkeleton => self
                .extra_entity_bgs
                .get(&ExtraEntityTexture::WitherSkeleton)
                .unwrap_or(&self.mob_skin_bgs[mob_texture_key_index(MobTextureKey::Skeleton)]),
            ExtraEntityTexture::SkullZombie => &self.mob_skin_bgs[mob_texture_key_index(MobTextureKey::Zombie)],
            ExtraEntityTexture::SkullPlayer => &self.mob_skin_bgs[mob_texture_key_index(MobTextureKey::Steve)],
            ExtraEntityTexture::SkullCreeper => &self.mob_skin_bgs[mob_texture_key_index(MobTextureKey::Creeper)],
            ExtraEntityTexture::ChestNormal => &self.mob_skin_bgs[mob_texture_key_index(MobTextureKey::ChestNormal)],
            other => self.extra_entity_bgs.get(&other).unwrap_or(&self.atlas_bg),
        }
    }

    pub(crate) fn batch_texture_bind_group(&self, tex: EntityBatchTexture) -> &TexBindGroup {
        match tex {
            EntityBatchTexture::CinematicLake => self.lake_map.as_ref().map(|(_, bg)| bg).unwrap_or(&self.atlas_bg),
            EntityBatchTexture::Cinematic => self.cinematic.as_ref().map(|(_, bg)| bg).unwrap_or(&self.atlas_bg),
            EntityBatchTexture::Mob(MobTextureKey::ChestNormal) if self.is_christmas_season => {
                self.extra_entity_bind_group(ExtraEntityTexture::ChestChristmas)
            }
            EntityBatchTexture::Mob(key) => &self.mob_skin_bgs[mob_texture_key_index(key)],
            EntityBatchTexture::Extra(extra) => self.extra_entity_bind_group(extra),
            EntityBatchTexture::CachedPlayerSkin(key) => self
                .skin_cache
                .get_bg(key)
                .unwrap_or(&self.mob_skin_bgs[mob_texture_key_index(MobTextureKey::Steve)]),
            EntityBatchTexture::Dynamic(DynamicTextureSlot::PlayerSkin(key)) => {
                self.skin_cache.get_bg(key).unwrap_or(&self.custom_skin_bg)
            }
            EntityBatchTexture::CachedBanner(key) | EntityBatchTexture::Dynamic(DynamicTextureSlot::Banner(key)) => {
                self.banner_cache.get_bg(key).unwrap_or(&self.dynamic_banner_bg)
            }
            EntityBatchTexture::Dynamic(DynamicTextureSlot::Cape) => &self.custom_cape_bg,
            EntityBatchTexture::CachedPlayerCape(key) => self.cape_cache.get_bg(key).unwrap_or(&self.custom_cape_bg),
            EntityBatchTexture::CachedFilledMap(map_id) => self
                .map_cache
                .get_bg(map_id as u32 as u64)
                .unwrap_or(&self.blank_map_bg),
        }
    }
}
