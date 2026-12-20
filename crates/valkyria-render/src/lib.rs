//! Native `wgpu` (Vulkan / DirectX 12 / Metal) per-chunk streaming voxel renderer
//! for Project Valkyria (Minecraft 1.8.9).
//!
//! Renders 6 GPU stages per frame:
//! 1. Opaque & cutout terrain chunks (frustum-culled, baked JSON models, depth write ON)
//! 2. Block-breaking crack overlays (`destroy_stage_0..9`) & translucent terrain chunks
//! 3. 3D entity meshes across all 14 vanilla 1.8.9 mob skins (`entity.wgsl`, double-sided)
//! 4. 3D billboard particles & vanilla 1.8.9 block selection wireframe (`LineList`)
//! 5. First-person right arm pass (view-space 70° FOV perspective, cleared depth, `steve.png`)
//! 6. 1-to-1 vanilla 1.8.9 HUD + interactive GUI screens (Inventory, Chest, Chat, Pause)

mod app_runner;
mod camera;
pub mod camera_fx;
mod chunk_worker;
pub mod client_extras;
pub mod glint_and_fb_capture;
mod gpu_buffers;
mod gpu_state;
pub mod hardware;
pub mod headless;
mod hiz;
pub mod mesher;
mod perf_capture;
pub mod post_process;
pub mod shaderpack;
mod sky_mesh;
mod texture_caches;
mod texture_upload;
mod types;
mod ui_batcher;
pub mod valk_shaders;
mod vk_fast;

pub use app_runner::{run_viewer, run_viewer_live, run_viewer_with_gui};
pub use camera::{LineVertex, build_selection_box_lines, build_selection_box_lines_aabb};
pub use chunk_worker::{ChunkMeshWorker, ChunkSnapshot, CompletedChunkMesh};
pub use glint_and_fb_capture::{
    LightmapDimension, LightmapParams, LightmapTexture189, TorchFlickerState,
};
pub use gpu_buffers::compute_block_mip_count;
pub use headless::{
    ContactSheetTile, FrameDiffMetrics, FrameInvariants, HeadlessRenderer,
    analyze_frame_invariants, compare_frames, stitch_contact_sheet_png,
};
pub use valkyria_models::GpuEntityBoxInstance as GpuEntityBox;
pub use valkyria_particles::GpuParticleInstance;
pub use mesher::MAX_TERRAIN_SECTIONS;
pub use perf_capture::LiveCpuPerfSample;
pub use sky_mesh::{
    build_main_menu_panorama_mesh, build_main_menu_panorama_view_proj,
    compute_main_menu_panorama_crop_uv,
};
pub use texture_upload::{biome_colormaps_to_buffers, sync_font_metrics_from_snapshot};
pub use types::{
    CameraState, DynamicTextureSlot, EntityBatchTexture, ExtraEntityTexture, FrameExtras,
    FrameInput, GpuExtrudedItemDraw, GpuExtrudedMeshSnapshot, GpuNametagCmd, GpuNametagFrame,
    GpuNametagVertex, GpuParticleFrame, Gui3dBookRender, LitEntityBatch, LiveController,
    LiveKeyBindings, MAX_BANNER_CACHE_ENTRIES, MAX_CAPE_CACHE_ENTRIES,
    MAX_DYNAMIC_TEXTURE_CACHE_ENTRIES, MAX_MAP_CACHE_ENTRIES, MAX_SKIN_CACHE_ENTRIES,
    MAX_UI_ICON_CACHE_ENTRIES, PaperDollRender, RenderResources, RenderStats,
    RetainedEntityBoxPack, RetainedLitDraw, RetainedLitEntityPack, SpectatorVisionMode,
    camera_to_mc_yaw_pitch, entity_box_layers,
    is_christmas_season, keycode_name, mc_yaw_pitch_to_camera, tesr_crack_uv_scale,
};
pub use ui_batcher::{read_clipboard_text, write_clipboard_text};

pub(crate) use camera::{Camera, CameraUniform};
pub(crate) use glint_and_fb_capture::{GLINT_SHADER_WGSL, GlintUniform};
pub(crate) use gpu_buffers::{DrawIndexedIndirectArgs, GpuTerrainVertex};
pub(crate) use gpu_state::GpuState;
pub(crate) use valkyria_models::{
    EntityVertex, GpuDroppedBlockInstance, GpuDroppedBlockUvSet, GpuEntityBoxInstance,
    GpuExtrudedItemInstance, GpuExtrudedSpriteMeshData, GpuExtrudedSpriteVertex,
};
pub(crate) use valkyria_particles::ParticleVertex;
pub(crate) use valkyria_ui::{UiUniforms, UiVertex};
pub(crate) use valkyria_world::FastHashMap;
pub(crate) use mesher::{
    BiomeColormapBuffers, ChunkMeshData, MesherOptions, TerrainVertex, mesh_chunk_with_colormaps,
};
pub(crate) use texture_upload::sync_font_metrics_from_resources;
pub(crate) use types::{NametagGlobalsUniform, ParticleGlobalsUniform};

/// 2D UI, HUD & alpha-masked vanilla 1.8.9 enchantment glint shader (`RenderItem.renderEffect`).
pub(crate) const RENDER_UI_SHADER_WGSL: &str = include_str!("ui.wgsl");

/// GPU-instanced `ModelBox` entity shader (`Texture2DArray`, zero vertex/index buffer, 1 draw call).
pub(crate) const ENTITY_BOX_SHADER_WGSL: &str = include_str!("entity_box.wgsl");

/// GPU-instanced enchanted armor glint shader (`CompareFunction::Equal` + additive dual-pass).
pub(crate) const ENTITY_BOX_GLINT_SHADER_WGSL: &str = include_str!("entity_box_glint.wgsl");

/// GPU-instanced dropped 3D block shader (`BlockAtlas` + UV palette, 32 B/instance, 1 draw call).
pub(crate) const DROPPED_BLOCK_SHADER_WGSL: &str = include_str!("dropped_block.wgsl");

/// GPU-instanced extruded 2D item shader (held & dropped flat items, 96 B/instance).
pub(crate) const EXTRUDED_ITEM_SHADER_WGSL: &str = include_str!("extruded_item.wgsl");

/// GPU-instanced enchanted extruded 2D item glint shader (`CompareFunction::Equal` + dual-pass).
pub(crate) const EXTRUDED_ITEM_GLINT_SHADER_WGSL: &str = include_str!("extruded_item_glint.wgsl");

/// GPU-instanced enchanted dropped block glint shader (`CompareFunction::Equal` + additive dual-pass).
pub(crate) const DROPPED_BLOCK_GLINT_SHADER_WGSL: &str = include_str!("dropped_block_glint.wgsl");

#[cfg(test)]
mod tests;
