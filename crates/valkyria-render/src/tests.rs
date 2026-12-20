//! Shared test imports and fixtures. Each submodule covers one subsystem.

use super::*;
#[allow(unused_imports)]
use crate::app_runner::{MouseFilter189, RenderFrameJob};
#[allow(unused_imports)]
use crate::camera::{
    Camera, CameraUniform, Frustum, build_fp_camera_matrices, build_gui_3d_book_proj,
    build_paper_doll_ortho,
};
#[allow(unused_imports)]
use crate::chunk_worker::{ChunkMeshWorker, ChunkSnapshot, player_chunk_pos};
#[allow(unused_imports)]
use crate::gpu_buffers::{
    ArenaSlice, ChunkGpuMesh, DrawIndexedIndirectArgs, DynamicBuffer, FpOverlayTex,
    GpuTerrainVertex, QuadArenaSlice, QuadAtomGpuArena, TerrainGpuArena, TexBindGroup,
    TranslucentCpuCache, VisibilityCacheKey, VkTexLayoutSyncer, camera_moved_past_threshold,
    chunk_coord_f32, classify_sampler, entity_vertex_layout, pack_entity_light_flags,
    pack_terrain_instance, pack_terrain_verts, particle_vertex_layout,
    select_nearest_translucent_chunks, select_nearest_visible_translucent_chunks,
    should_throttle_static_menu, ui_vertex_layout,
};
#[allow(unused_imports)]
use crate::mesher::{
    AtlasArrayLut, BiomeColormapBuffers, ChunkMeshData, GpuQuadAtom, MesherOptions,
    SectionDrawMeta, SectionVisibility, TerrainVertex, build_crack_overlay_mesh,
    build_crack_overlay_mesh_bounds, build_crack_overlay_mesh_for_baked, mesh_chunk,
    mesh_chunk_from_columns, mesh_chunk_with_colormaps,
};
#[allow(unused_imports)]
use crate::perf_capture::{LiveGpuPerfSample, LivePerfCapture};
#[allow(unused_imports)]
use crate::texture_caches::{
    DynamicTextureCache, DynamicUiIconCache, EntityLightUniformBuffer, EntityTextureArrayAtlas,
    ExtraEntityDrawCmd, LitEntityDrawCmd, pop_oldest_unpinned_key,
};
#[allow(unused_imports)]
use crate::texture_upload::{
    TextureSamplerKind, biome_colormaps_to_buffers, bleed_transparent_tile_rgb,
    build_block_atlas_array_resources, downsample_rgba_2x2, extract_block_atlas_tile_rgba,
    fallback_gui_textures, fallback_render_resources, find_vanilla_archive_path, fit_rgba_to_size,
    generate_composited_mask_mipmaps, generate_rgba_mipmaps, load_archive_or_fallback,
    load_vanilla_biome_colormaps, rebuild_atlases_from_resource_packs,
    reload_resource_snapshot_from_packs, resolve_custom_skin_init, resolve_extra_entity_texture,
    resolve_mob_skin_texture, resolve_startup_biome_colormaps, resolve_unicode_page_04_texture,
    sampler_kind_for_mcmeta, select_sampler_for_mcmeta, sync_font_metrics_from_resources,
    sync_font_metrics_from_snapshot, transparent_cape_64x32, try_open_vanilla_archive,
    upload_rgba_texture, upload_rgba_texture_with_handle, upload_rgba_texture_with_mipmaps,
    vignette_luminance_to_alpha, white_1x1,
};
#[allow(unused_imports)]
use crate::types::{
    DEFAULT_FOG_COLOR, DEFAULT_SKY_RGB, MAX_DIRTY_CHUNKS_PER_FRAME, MAX_IN_FLIGHT_MESH_JOBS,
    MAX_RESORT_TRANSLUCENT_CHUNKS, NametagGlobalsUniform, PINNED_MODERN_FONT_ATLAS_KEY,
    PINNED_TAB_HEAD_ALEX_ICON_KEY, PINNED_TAB_HEAD_STEVE_ICON_KEY, ParticleGlobalsUniform,
    SELECTION_BOX_COLOR, SELECTION_BOX_EXPAND, STATIC_MENU_THROTTLE_MS,
    TRANSLUCENT_RESORT_DIST_SQ, hud_state_has_obfuscation, hud_state_needs_update_counter,
    is_armor_batch_texture, is_christmas_calendar_date, resolve_seasonal_chest_texture,
    str_has_obf_code,
};
#[allow(unused_imports)]
use crate::ui_batcher::{
    EntityDrawCmd, ScreenDrawCmd, append_screen_batches, append_screen_batches_with_blend,
    build_spectator_vision_batches, mob_texture_key_index, mob_texture_key_name,
    pack_entity_batches, pack_ui_batches, pack_ui_batches_full, pack_ui_batches_with_backdrop,
};
#[allow(unused_imports)]
use glam::{DVec3, Mat4, Vec3, Vec4};
#[allow(unused_imports)]
use valkyria_assets::{
    BlockAtlas, RgbaTexture, TextureMcmeta, VanillaGuiTextures, VanillaMobTextures,
    VanillaScreenTextures,
    extra_entity_textures::ExtraEntityAssetBundle,
    extra_textures::{
        BiomeColormaps, EnvironmentTextures, ExtendedMobTextures, MiscHudTextures,
        MobVariantTextures, UnicodeFontAssets, load_texture_mcmeta_from_assets,
    },
};
#[allow(unused_imports)]
use valkyria_core::{BlockPos, ChunkPos};
#[allow(unused_imports)]
use valkyria_models::{MobTextureKey, held_item_3d::HeldItemTextureKind};
#[allow(unused_imports)]
use valkyria_ui::{
    ScaledResolution, ScreenDrawBatches, ScreenTexture, UiDrawList, VanillaHudBatches,
    VanillaHudState, build_vanilla_hud_into,
};
#[allow(unused_imports)]
use valkyria_world::{ChunkColumn, ChunkSection, ClientWorld};
#[allow(unused_imports)]
use std::collections::{HashMap, HashSet, VecDeque};
#[allow(unused_imports)]
use std::sync::Arc;
#[allow(unused_imports)]
use std::time::{Duration, Instant};
#[allow(unused_imports)]
use winit::dpi::PhysicalSize;
#[allow(unused_imports)]
use winit::keyboard::KeyCode;

mod backend_parity;
mod benchmarks;
mod camera;
mod chunk_workers;
mod complementary;
mod entities;
mod frame_fuzz;
mod geometry;
mod items;
mod overlay;
mod pack_compatibility;
mod panorama;
mod particles;
mod shader_fuzz;
mod shader_packs;
mod shader_validation;
mod sky_weather;
mod terrain;
mod textures;
mod ui;
mod valk_native_shaders;
