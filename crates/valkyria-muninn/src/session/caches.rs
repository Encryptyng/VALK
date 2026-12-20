//! Session caches, scratch buffers, spatial snapshots, and frustum culling helpers.

mod state;
pub(super) use state::SessionCaches;

use valkyria_core::BlockPos;
use valkyria_models::{EntityVertex, GpuEntityBoxInstance, GpuExtrudedItemInstance};
use valkyria_models::held_item_3d::{HeldBlockFaceUvs, HeldItemTextureKind};
use valkyria_models::item_entities::{
    GpuDroppedBlockInstance, GpuDroppedBlockUvSet, build_item_frame_border_local_mesh,
};
use valkyria_nbt::ItemStack;
use valkyria_particles::ParticleVertex;
use valkyria_physics::projectiles_and_items::{RaycastBlockKind, RaycastWorld};
use valkyria_physics::vehicles::{RailShape, RailWorld};
use valkyria_render::{
    EntityBatchTexture, ExtraEntityTexture, LineVertex, LitEntityBatch, PaperDollRender,
};
use valkyria_ui::{ScreenDrawBatches, VanillaHudState};
use valkyria_world::{ClientWorld, blocks};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingServerResourcePack {
    pub url: String,
    pub hash: String,
    pub generation: u64,
}

/// Edge-triggered gameplay actions latched per frame and executed inside the exact 20 TPS
/// simulation tick BEFORE `physics.tick` / `build_walking_packets()` (vanilla `Minecraft.runTick`).
#[derive(Copy, Clone, Debug, Default)]
pub struct TickActions {
    pub lmb_pressed: bool,
    pub rmb_pressed: bool,
    pub mmb_pressed: bool,
    pub drop_item: bool,
    pub drop_stack: bool,
    /// Additional discrete LMB clicks queued within the same 50ms tick (`while (Mouse.next())`, >20 CPS).
    pub extra_lmb_clicks: u8,
    /// Additional discrete RMB clicks queued within the same 50ms tick (`while (Mouse.next())`).
    pub extra_rmb_clicks: u8,
}

/// Read-only `RailWorld` adapter over `ClientWorld` for exact vanilla 1.8.9
/// `MinecartClientState::compute_render_pose` sloped/curved rail alignment (`RenderMinecart.java:32-58`).
pub(super) struct WorldRailAdapter<'a>(pub(super) &'a ClientWorld);

impl RailWorld for WorldRailAdapter<'_> {
    #[inline]
    fn rail_shape_at(&self, x: i32, y: i32, z: i32) -> Option<RailShape> {
        if !(0..256).contains(&y) {
            return None;
        }
        let state = self.0.get_block(x, y, z);
        let id = blocks::block_id(state);
        let raw_meta = blocks::meta(state);
        let shape_meta = match id {
            66 => raw_meta,
            27 | 28 | 157 => {
                let s = raw_meta & 0x07;
                if s <= 5 { s } else { 0 }
            }
            _ => return None,
        };
        RailShape::from_metadata(shape_meta)
    }
}

/// Visual snapshot of a collected item or XP orb for the 3-tick vanilla 1.8.9 `EntityPickupFX`
/// (`ItemTake` / `ServerPacket::CollectItem`) flight animation (`EntityPickupFX.java:19-63`).
#[derive(Clone, Debug)]
pub enum PickupFxVisual {
    Item {
        stack: ItemStack,
        age_ticks: f32,
        hover_start: f32,
    },
    XpOrb {
        xp_value: i16,
        age_ticks: f32,
    },
}

/// Active 3-tick flying pickup animation (`EntityPickupFX.java:29-57`) interpolating along `t * t`
/// from the collected entity's position toward the collector entity's `(x, y + 0.5, z)`.
#[derive(Clone, Debug)]
pub struct PickupFx {
    pub start_pos: [f64; 3],
    pub collector_eid: i32,
    pub fallback_target: [f64; 3],
    pub y_offset: f64,
    pub age: u8,
    pub max_age: u8,
    pub visual: PickupFxVisual,
}

impl PickupFx {
    /// Computes the exact vanilla `EntityPickupFX` quadratic (`t * t`) world position at `partial_ticks`.
    #[inline]
    pub fn interpolated_pos(&self, collector_pos: [f64; 3], partial_ticks: f32) -> [f32; 3] {
        let t_lin = ((self.age as f32 + partial_ticks.clamp(0.0, 1.0))
            / (self.max_age.max(1) as f32))
            .clamp(0.0, 1.0);
        let t = f64::from(t_lin * t_lin);
        let tx = collector_pos[0];
        let ty = collector_pos[1] + self.y_offset;
        let tz = collector_pos[2];
        [
            (self.start_pos[0] + (tx - self.start_pos[0]) * t) as f32,
            (self.start_pos[1] + (ty - self.start_pos[1]) * t) as f32,
            (self.start_pos[2] + (tz - self.start_pos[2]) * t) as f32,
        ]
    }
}

/// Optional sprite override for third-person player held items (`RenderItem.java:233-244`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum ThirdPersonItemVariant {
    #[default]
    Default,
    /// Bow pulling stage (`0`, `1`, or `2` -> `bow_pulling_0..2`).
    BowPulling(u8),
    /// Cast fishing rod (`fishing_rod_cast`).
    FishingRodCast,
}

/// Cached local-grid 3D Fancy Cloud metadata so `GameSession` only rebuilds cloud geometry when
/// the integer 12-block cloud cell `(center_gx, center_gz)` or `clouds.png` texture changes.
#[derive(Default)]
pub struct CachedFancyCloudsState {
    pub key: Option<(i32, i32, u32, u32, u32)>,
    pub version: u64,
}

/// Reusable CPU lightmap cache so all particle passes share one generated 16×16 lightmap table
/// instead of running 256× `powf` gamma recomputations 3–4 times per frame.
pub struct CachedLightmapCpu {
    pub key: Option<[u32; 7]>,
    pub table: valkyria_render::glint_and_fb_capture::LightmapTexture189,
}

/// Versioned cache for `VanillaHudState` so idle frames skip scoreboard sorting,
/// visible chat String cloning, and 9× hotbar icon resolution (`hud_ov`: ~45µs -> <1µs).
#[derive(Default)]
pub struct CachedHudState {
    pub key_hash: u64,
    pub version: u64,
    pub state: Option<Arc<VanillaHudState>>,
}

/// Versioned cache for `overlay_batches` (Actionbar, Titles, Held-Item tooltip) so steady
/// server actionbars (`https://discord.gg/blocksmc`) skip per-frame font shaping & GPU uploads.
#[derive(Default)]
pub struct CachedOverlayBatches {
    pub key_hash: u64,
    pub version: u64,
    pub batches: Option<Arc<ScreenDrawBatches>>,
}

impl Default for CachedLightmapCpu {
    fn default() -> Self {
        Self {
            key: None,
            table: valkyria_render::glint_and_fb_capture::LightmapTexture189::default(),
        }
    }
}

/// Cached F3 debug overlay mesh so open F3 doesn't format 25+ strings and regenerate ~800 font
/// quads 4,000 times per second (refreshes cleanly at 20 Hz or instantly on block/target change).
#[derive(Default)]
pub struct CachedF3Overlay {
    pub last_built: Option<std::time::Instant>,
    pub key: Option<(u32, u32, u32, Option<BlockPos>, bool, bool)>,
    pub version: u64,
    pub batches: Arc<ScreenDrawBatches>,
    pub merged_key: Option<(u64, u64)>,
    pub merged_version: u64,
    pub merged_batches: Arc<ScreenDrawBatches>,
}

/// Slot key stored inside [`CachedGpuNametags`] so cache-hit frames compare `&str` slices
/// in-place with ZERO `String` allocations and ZERO glyph rebuilding.
#[derive(Clone, Debug, PartialEq)]
pub struct CachedNametagSlotKey {
    pub entity_id: i32,
    pub base_text: String,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub below_name: Option<String>,
    pub los_cache: Option<([i32; 6], bool)>,
    pub label_off: [f32; 3],
    pub is_sneaking: bool,
    pub within_10m: bool,
}

/// Retained GPU-projected nametag cache on [`GameSession`].
///
/// Keeps glyph vertices resident on the GPU (`mesh_version`) across camera spins/movement and
/// caches exact 3D DDA LOS visibility results inline per slot keyed by `world.content_version`
/// (zero wall-clock syscalls, zero 20 Hz expiration spikes, instant invalidation on block edits!).
#[derive(Default)]
pub struct CachedGpuNametags {
    pub style: Option<(i16, [u8;4], bool)>,
    pub mesh_version: u64,
    pub force_unicode: bool,
    pub obf_tick_key: u32,
    pub any_obfuscated: bool,
    pub entities_ver: u64,
    pub scoreboard_ver: u64,
    pub ext_meta_ver: u64,
    pub los_world_key: (usize, u64, usize),
    pub last_pos_ver: u64,
    pub last_self_entity_id: i32,
    pub last_entity_hit: Option<i32>,
    pub last_cam_pos_bits: [u64; 3],
    pub envelope_cam_pos: [f64; 3],
    pub envelope_margin: f64,
    pub any_moving: bool,
    pub last_anchors: Vec<[f32; 4]>,
    pub slots: Vec<CachedNametagSlotKey>,
    pub los_cache: valkyria_world::FastHashMap<i32, ([i32; 6], bool)>,
}

/// Generation-tagged 1024-entry collision-free spatial entity lightmap cache (`20 KB`, L1-resident)
/// so [`GameSession::build_lit_entity_batches_into`] clears in O(1) (`gen_id += 1`) with ZERO
/// per-frame stack initialization and ZERO collisions across any 32×32 hub/crater area.
pub struct CachedEntityLightBlocks {
    pub gen_id: u32,
    pub last_key: (usize, u64, usize, bool),
    pub entries: Box<[([i32; 3], u32, u8, u8); 1024]>,
}

impl Default for CachedEntityLightBlocks {
    fn default() -> Self {
        Self {
            gen_id: 0,
            last_key: (0, 0, 0, false),
            entries: Box::new([([i32::MIN; 3], 0, 0, 15); 1024]),
        }
    }
}

/// Generation-tagged 1024-entry collision-free spatial shadow block cache (`24 KB`, L1-resident)
/// that persists across steady frames and invalidates in O(1) ONLY when world content or sky changes.
pub struct CachedShadowBlocks {
    pub gen_id: u32,
    pub last_key: (usize, u64, usize, bool, u8),
    pub entries: Box<[([i32; 3], u32, f32, bool); 1024]>,
}

impl Default for CachedShadowBlocks {
    fn default() -> Self {
        Self {
            gen_id: 0,
            last_key: (0, 0, 0, false, 0),
            entries: Box::new([([i32::MIN; 3], 0, 0.0, false); 1024]),
        }
    }
}

/// Cached 20 TPS GPU-instanced particle snapshot (zero per-frame CPU billboard rebuilds or
/// PCIe uploads between game ticks!).
#[derive(Default)]
pub struct CachedGpuParticles {
    pub last_key: (u64, u64, usize, u64, usize, bool, i32, u64, u32, usize),
    pub version: u64,
    pub instances: Arc<Vec<valkyria_particles::GpuParticleInstance>>,
    pub layer_ranges: [(u32, u32); 5],
    pub scratch_terrain: Vec<valkyria_particles::GpuParticleInstance>,
    pub scratch_sheet: Vec<valkyria_particles::GpuParticleInstance>,
    pub scratch_item: Vec<valkyria_particles::GpuParticleInstance>,
    pub scratch_exp: Vec<valkyria_particles::GpuParticleInstance>,
    pub scratch_foot: Vec<valkyria_particles::GpuParticleInstance>,
}

/// Generation-tagged 128-entry spatial particle RGB lightmap cache (`O(1)` reset via `gen_id += 1`)
/// that persists across steady frames and invalidates in O(1) when world or lightmap changes.
pub struct CachedParticleLightBlocks {
    pub gen_id: u32,
    pub last_key: (usize, u64, usize, bool, [u32; 7]),
    pub entries: Box<[([i32; 3], u32, [f32; 3]); 128]>,
}

impl Default for CachedParticleLightBlocks {
    fn default() -> Self {
        Self {
            gen_id: 0,
            last_key: (0, 0, 0, false, [0; 7]),
            entries: Box::new([([i32::MIN; 3], 0, [1.0; 3]); 128]),
        }
    }
}

/// Exact-equality cache for the open Survival Inventory screen (`SessionScreen::Inventory`),
/// skipping 45 `SlotItem` tooltip/String allocations and UI quad rebuilding when unchanged.
#[derive(Default)]
pub struct CachedInventoryScreen {
    pub key: Option<(u32, u32, u32, bool, u32, u32, bool, u32)>,
    pub tooltip_scroll_rev: u64,
    pub any_obfuscated: bool,
    pub version: u64,
    pub slots: Vec<Option<ItemStack>>,
    pub cursor: Option<ItemStack>,
    pub potions: Vec<(u8, u8, i32)>,
    pub batches: Option<std::sync::Arc<ScreenDrawBatches>>,
    pub post_doll: Option<ScreenDrawBatches>,
}

/// Exact-equality cache for open Chest / Server Selector menus (`WindowKind::Chest`),
/// skipping up to 90 `SlotItem` tooltip/String allocations and promoting steady menus to GPU `VkRetainedBuf`.
#[derive(Default)]
pub struct CachedChestScreen {
    pub key: Option<(u32, u32, u32, bool, u32, u32, bool, u32, u8)>,
    pub tooltip_scroll_rev: u64,
    pub title: String,
    pub any_obfuscated: bool,
    pub version: u64,
    pub slots: Vec<Option<ItemStack>>,
    pub cursor: Option<ItemStack>,
    pub batches: Option<std::sync::Arc<ScreenDrawBatches>>,
}

/// Exact-equality cache for the ESC Pause Menu (`SessionScreen::PauseMenu`), promoting
/// steady pause menus directly to GPU `VkRetainedBuf` with zero CPU quad rebuilds.
#[derive(Default)]
pub struct CachedPauseScreen {
    pub key: Option<(u32, u32, u32, bool, u32, u32, bool, bool, bool, Option<valkyria_ui::options_view::ButtonStyle>)>,
    pub version: u64,
    pub batches: Option<std::sync::Arc<ScreenDrawBatches>>,
}

/// Exact-equality cache for the Creative Inventory screen, skipping 45+ catalog
/// slot quad rebuilds and promoting steady Creative menus directly to GPU `VkRetainedBuf`.
#[derive(Default)]
pub struct CachedCreativeScreen {
    pub key: Option<(u32, u32, u32, bool, u32, u32, bool, u8, u32, bool, bool, u32)>,
    pub tooltip_scroll_rev: u64,
    pub search_query: String,
    pub any_obfuscated: bool,
    pub version: u64,
    pub slots: Vec<Option<ItemStack>>,
    pub cursor: Option<ItemStack>,
    pub potions: Vec<(u8, u8, i32)>,
    pub batches: Option<std::sync::Arc<ScreenDrawBatches>>,
    pub post_doll: Option<ScreenDrawBatches>,
}

/// Exact-equality cache for the open Chat Input overlay (`SessionScreen::ChatInput`), promoting
/// steady chat input + hover tooltips to GPU `VkRetainedBuf` between 2 Hz cursor blinks.
#[derive(Default)]
pub struct CachedChatScreen {
    pub key: Option<(u32, u32, u32, bool, u32, u32, usize, bool, (u64, usize, u64))>,
    pub text: String,
    pub version: u64,
    pub batches: Option<std::sync::Arc<ScreenDrawBatches>>,
}

/// Exact-equality cache for open Crafting Table screens, promoting steady
/// crafting screens directly to GPU `VkRetainedBuf`.
#[derive(Default)]
pub struct CachedCraftingScreen {
    pub key: Option<(u32, u32, u32, bool, u32, u32, bool, u32)>,
    pub tooltip_scroll_rev: u64,
    pub any_obfuscated: bool,
    pub version: u64,
    pub slots: Vec<Option<ItemStack>>,
    pub cursor: Option<ItemStack>,
    pub batches: Option<std::sync::Arc<ScreenDrawBatches>>,
}

/// Exact-equality cache for the 3D Survival/Creative Inventory Player Paper Doll mesh & armor
/// batches, eliminating redundant 3D player/armor/held-item rebuilds between 20 Hz ticks.
#[derive(Default)]
pub struct CachedPaperDoll {
    pub key: Option<(u32, u32, u32, u32, u32, u64, u16, Option<[u32; 4]>)>,
    pub armor: [Option<ItemStack>; 4],
    pub held: Option<ItemStack>,
    pub result: Option<std::sync::Arc<(PaperDollRender, Option<EntityBatchTexture>, Vec<LitEntityBatch>)>>,
}

pub(super) type FirstPersonBaseKey = (i16, i16, u32, u32, bool, u32, bool, bool, bool, bool);

/// 2-level cache for the first-person arm / held block / extruded 2D item mesh:
/// - Level 1 (exact `base_key` + `sway_bits`): zero-compute memcpy of final swayed verts + indices.
/// - Level 2 (exact `base_key`, new `sway_bits` during camera rotation): memcpy pre-sway extruded
///   mesh and apply only the 3x3/4x4 sway transform, skipping 264-528 vertex prism re-extrusion.
#[derive(Default)]
pub(super) struct CachedFirstPersonMesh {
    pub(super) base_key: Option<FirstPersonBaseKey>,
    pub(super) sway_bits: [u32; 16],
    pub(super) tex_kind: Option<HeldItemTextureKind>,
    pub(super) extra_tex: Option<ExtraEntityTexture>,
    pub(super) base_verts: Vec<EntityVertex>,
    pub(super) final_verts: Vec<EntityVertex>,
    pub(super) indices: Vec<u32>,
}

/// Output mesh bundle from [`GameSession::build_textured_sky_and_shadows`].
#[derive(Default)]
#[allow(dead_code)]
pub struct TexturedSkyAndShadows {
    pub sky_backdrop_verts: Vec<LineVertex>,
    pub sky_backdrop_indices: Vec<u32>,
    pub sky_void_verts: Vec<ParticleVertex>,
    pub sky_void_indices: Vec<u32>,
    pub starfield_verts: Vec<LineVertex>,
    pub starfield_indices: Vec<u32>,
    pub gpu_starfield: Option<(f32, f32)>,
    pub sun_verts: Vec<ParticleVertex>,
    pub sun_indices: Vec<u32>,
    pub moon_verts: Vec<ParticleVertex>,
    pub moon_indices: Vec<u32>,
    pub cloud_verts: Vec<ParticleVertex>,
    pub cloud_indices: Vec<u32>,
    pub cloud_mesh_version: u64,
    pub cloud_offset: [f32; 3],
    pub cloud_tint_rgb: [f32; 3],
    pub weather_verts: Vec<ParticleVertex>,
    pub weather_indices: Vec<u32>,
    pub snow_verts: Vec<ParticleVertex>,
    pub snow_indices: Vec<u32>,
    pub end_sky_verts: Vec<ParticleVertex>,
    pub end_sky_indices: Vec<u32>,
    pub shadow_verts: Vec<ParticleVertex>,
    pub shadow_indices: Vec<u32>,
}

/// World block-query adapter bridging `ClientWorld` into `valkyria_physics::RaycastWorld`
/// for vanilla 1.8.9 bucket liquid raycasting and lily-pad placement.
pub(super) struct ClientWorldRaycast<'a>(pub(super) &'a ClientWorld);

impl RaycastWorld for ClientWorldRaycast<'_> {
    fn block_id_and_meta(&self, x: i32, y: i32, z: i32) -> Option<(u16, u8)> {
        let st = self.0.get_block(x, y, z);
        Some((blocks::block_id(st), blocks::meta(st)))
    }

    fn block_at(&self, x: i32, y: i32, z: i32) -> RaycastBlockKind {
        let st = self.0.get_block(x, y, z);
        let id = blocks::block_id(st);
        let meta = blocks::meta(st);
        match id {
            0 => RaycastBlockKind::Air,
            8 | 9 => {
                // Vanilla `BlockLiquid.canCollideCheck`: ONLY meta == 0 is a scoopable source (meta == 8 is falling!)
                if meta == 0 {
                    RaycastBlockKind::WaterSource
                } else {
                    RaycastBlockKind::WaterFlowing
                }
            }
            10 | 11 => {
                if meta == 0 {
                    RaycastBlockKind::LavaSource
                } else {
                    RaycastBlockKind::LavaFlowing
                }
            }
            6 | 27 | 28 | 30 | 31 | 32 | 37 | 38 | 39 | 40 | 50 | 51 | 55 | 59 | 63 | 66 | 68
            | 69 | 70 | 72 | 75 | 76 | 77 | 83 | 90 | 104 | 105 | 106 | 115 | 119 | 131 | 132
            | 141 | 142 | 143 | 147 | 148 | 157 | 175 | 176 | 177 => {
                RaycastBlockKind::NonSolidSelectable
            }
            78 if (meta & 7) == 0 => RaycastBlockKind::NonSolidSelectable,
            107 | 183..=187 if (meta & 4) != 0 => RaycastBlockKind::NonSolidSelectable,
            _ => RaycastBlockKind::Solid,
        }
    }
}

/// Output buffers filled by [`GameSession::build_lit_entity_batches_culled_with_gpu_boxes`]
/// for single-draw GPU-instanced `ModelBox`, dropped block, and extruded 2D item rendering.
pub struct GpuEntityBoxOut<'a> {
    pub opaque: &'a mut Vec<GpuEntityBoxInstance>,
    pub glint_armor: &'a mut Vec<GpuEntityBoxInstance>,
    pub translucent: &'a mut Vec<GpuEntityBoxInstance>,
    pub skin_keys: &'a mut Vec<u64>,
    pub dropped_block_uvs: &'a mut Vec<GpuDroppedBlockUvSet>,
    pub dropped_blocks: &'a mut Vec<GpuDroppedBlockInstance>,
    pub dropped_block_glint: &'a mut Vec<GpuDroppedBlockInstance>,
    pub extruded_mesh_snapshot: &'a mut Option<Arc<valkyria_render::GpuExtrudedMeshSnapshot>>,
    pub extruded_draws: &'a mut Vec<valkyria_render::GpuExtrudedItemDraw>,
    pub extruded_instances: &'a mut Vec<GpuExtrudedItemInstance>,
    /// Optional GPU-retained static TileEntity lit pack slot (Signs, Banners, Double Chests).
    /// Set to `Some` on vanilla VkFast/wgpu for zero-copy, zero-upload steady-state frames;
    /// set to `None` when OptiFine/Iris shaderpacks are active.
    pub retained_lit_entities: Option<&'a mut Option<valkyria_render::RetainedLitEntityPack>>,
    /// Optional GPU-retained static TileEntity `GpuEntityBoxInstance` pack slot (Chests, Signs,
    /// Skulls). Stays resident in a Vulkan SSBO ring slot across frames!
    pub retained_entity_boxes: Option<&'a mut Option<valkyria_render::RetainedEntityBoxPack>>,
}

pub(super) type ExtrudedSpriteKey = (bool, [u32; 4], Option<[u32; 4]>);

pub(super) struct ExtrudedItemMeshCache {
    pub(super) epoch: u64,
    pub(super) key_to_id: valkyria_world::FastHashMap<ExtrudedSpriteKey, u32>,
    pub(super) held_block_ids: valkyria_world::FastHashMap<u16, u32>,
    pub(super) worn_block_ids: valkyria_world::FastHashMap<u16, u32>,
    pub(super) cpu_meshes: Vec<valkyria_models::held_item_3d::CachedExtrudedSpriteMesh>,
    pub(super) gpu_snapshot: Arc<valkyria_render::GpuExtrudedMeshSnapshot>,
    pub(super) item_frame_border_id: Option<u32>,
    pub(super) item_frame_map_border_id: Option<u32>,
}

impl Default for ExtrudedItemMeshCache {
    fn default() -> Self {
        Self {
            epoch: 1,
            key_to_id: valkyria_world::FastHashMap::default(),
            held_block_ids: valkyria_world::FastHashMap::default(),
            worn_block_ids: valkyria_world::FastHashMap::default(),
            cpu_meshes: Vec::new(),
            gpu_snapshot: Arc::new(valkyria_render::GpuExtrudedMeshSnapshot {
                epoch: 1,
                meshes: Vec::new(),
            }),
            item_frame_border_id: None,
            item_frame_map_border_id: None,
        }
    }
}

impl ExtrudedItemMeshCache {
    pub(super) fn clear_for_reload(&mut self) {
        self.epoch = self.epoch.wrapping_add(1).max(1);
        self.key_to_id.clear();
        self.held_block_ids.clear();
        self.worn_block_ids.clear();
        self.cpu_meshes.clear();
        self.item_frame_border_id = None;
        self.item_frame_map_border_id = None;
        self.gpu_snapshot = Arc::new(valkyria_render::GpuExtrudedMeshSnapshot {
            epoch: self.epoch,
            meshes: Vec::new(),
        });
    }

    #[inline]
    pub(super) fn push_mesh(&mut self, mesh: valkyria_models::held_item_3d::CachedExtrudedSpriteMesh) -> u32 {
        let gpu_data = Arc::new(mesh.to_gpu_mesh_data());
        let id = self.cpu_meshes.len() as u32;
        self.cpu_meshes.push(mesh);
        let mut next_meshes = self.gpu_snapshot.meshes.clone();
        next_meshes.push(gpu_data);
        self.gpu_snapshot = Arc::new(valkyria_render::GpuExtrudedMeshSnapshot {
            epoch: self.epoch,
            meshes: next_meshes,
        });
        id
    }

    #[inline]
    pub(super) fn get_or_insert_held_block(
        &mut self,
        block_state: u16,
        item_id: i16,
        uvs: &HeldBlockFaceUvs,
    ) -> u32 {
        if let Some(&id) = self.held_block_ids.get(&block_state) {
            return id;
        }
        let mesh =
            valkyria_models::held_item_3d::CachedExtrudedSpriteMesh::build_held_block_local(
                item_id, uvs,
            );
        let id = self.push_mesh(mesh);
        self.held_block_ids.insert(block_state, id);
        id
    }

    #[inline]
    pub(super) fn get_or_insert_worn_block<F>(&mut self, block_state: u16, fetch_uvs: F) -> u32
    where
        F: FnOnce() -> HeldBlockFaceUvs,
    {
        if let Some(&id) = self.worn_block_ids.get(&block_state) {
            return id;
        }
        let uvs = fetch_uvs();
        let mesh =
            valkyria_models::held_item_3d::CachedExtrudedSpriteMesh::build_worn_block_local(&uvs);
        let id = self.push_mesh(mesh);
        self.worn_block_ids.insert(block_state, id);
        id
    }

    #[inline]
    pub(super) fn get_or_insert_item_frame_border(
        &mut self,
        is_map: bool,
        wood_uv: [f32; 4],
        backdrop_uv: [f32; 4],
    ) -> u32 {
        let slot = if is_map {
            &mut self.item_frame_map_border_id
        } else {
            &mut self.item_frame_border_id
        };
        if let Some(id) = *slot {
            return id;
        }
        let mesh = build_item_frame_border_local_mesh(is_map, wood_uv, backdrop_uv);
        let gpu_data = Arc::new(mesh.to_gpu_mesh_data());
        let id = self.cpu_meshes.len() as u32;
        self.cpu_meshes.push(mesh);
        let mut next_meshes = self.gpu_snapshot.meshes.clone();
        next_meshes.push(gpu_data);
        self.gpu_snapshot = Arc::new(valkyria_render::GpuExtrudedMeshSnapshot {
            epoch: self.epoch,
            meshes: next_meshes,
        });
        if is_map {
            self.item_frame_map_border_id = Some(id);
        } else {
            self.item_frame_border_id = Some(id);
        }
        id
    }

    #[inline]
    pub(super) fn get_or_insert_id<F>(&mut self, key: ExtrudedSpriteKey, build: F) -> u32
    where
        F: FnOnce() -> valkyria_models::held_item_3d::CachedExtrudedSpriteMesh,
    {
        if let Some(&id) = self.key_to_id.get(&key) {
            return id;
        }
        let mesh = build();
        let gpu_data = Arc::new(mesh.to_gpu_mesh_data());
        let id = self.cpu_meshes.len() as u32;
        self.cpu_meshes.push(mesh);
        let mut next_meshes = self.gpu_snapshot.meshes.clone();
        next_meshes.push(gpu_data);
        self.gpu_snapshot = Arc::new(valkyria_render::GpuExtrudedMeshSnapshot {
            epoch: self.epoch,
            meshes: next_meshes,
        });
        self.key_to_id.insert(key, id);
        id
    }
}

/// Reusable O(1) direct-indexed instance bucket scratch for GPU-instanced extruded 2D items
/// (dropped flat items, mounted item-frame flat items, and third-person held items).
///
/// Maps `(mesh_id, is_block_atlas, enchanted)` -> bucket index via a dense `u16` lookup table
/// with ZERO linear scans, ZERO hashing, and ZERO per-frame heap allocations!
#[derive(Default)]
pub(super) struct ExtrudedBucketScratch {
    pub(super) buckets: Vec<((u32, bool, bool), Vec<GpuExtrudedItemInstance>)>,
    pub(super) lut: Vec<u16>,
    pub(super) active_order: Vec<u16>,
    pub(super) recording: bool,
    pub(super) recorded: Vec<((u32, bool, bool), GpuExtrudedItemInstance)>,
}

impl ExtrudedBucketScratch {
    #[inline]
    pub(super) fn clear_instances(&mut self) {
        for (_, v) in &mut self.buckets {
            v.clear();
        }
        self.recording = false;
        self.recorded.clear();
    }

    #[inline]
    pub(super) fn clear_all(&mut self) {
        self.buckets.clear();
        self.lut.clear();
        self.active_order.clear();
        self.recording = false;
        self.recorded.clear();
    }

    #[inline]
    pub(super) fn begin_recording(&mut self) {
        self.recorded.clear();
        self.recording = true;
    }

    #[inline]
    pub(super) fn end_recording(&mut self) -> Vec<((u32, bool, bool), GpuExtrudedItemInstance)> {
        self.recording = false;
        std::mem::take(&mut self.recorded)
    }

    #[inline]
    pub(super) fn bucket_vec_mut(&mut self, key: (u32, bool, bool)) -> &mut Vec<GpuExtrudedItemInstance> {
        let slot = ((key.0 as usize) << 2) | ((key.1 as usize) << 1) | (key.2 as usize);
        if slot < self.lut.len() {
            let entry = self.lut[slot];
            if entry != 0 {
                return &mut self.buckets[(entry - 1) as usize].1;
            }
        } else if slot < 16384 {
            self.lut.resize(slot + 1, 0);
        } else {
            if let Some(idx) = self.buckets.iter().position(|(k, _)| *k == key) {
                return &mut self.buckets[idx].1;
            }
            self.buckets.push((key, Vec::with_capacity(16)));
            return &mut self.buckets.last_mut().unwrap().1;
        }
        let idx = self.buckets.len();
        self.buckets.push((key, Vec::with_capacity(16)));
        if idx < u16::MAX as usize {
            self.lut[slot] = (idx + 1) as u16;
        }
        &mut self.buckets[idx].1
    }

    #[inline]
    pub(super) fn push_instance(&mut self, key: (u32, bool, bool), inst: GpuExtrudedItemInstance) {
        if self.recording {
            self.recorded.push((key, inst));
        }
        self.bucket_vec_mut(key).push(inst);
    }
}

/// Conservative world-space 6-plane camera frustum used for Pass 3 entity and TileEntity (TESR)
/// culling before tessellating 3D mob/chest/sign/banner geometry.
#[derive(Debug, Clone, Copy)]
pub struct EntityCullFrustum {
    nx0: glam::Vec4,
    ny0: glam::Vec4,
    nz0: glam::Vec4,
    nw0: glam::Vec4,
    ax0: glam::Vec4,
    ay0: glam::Vec4,
    az0: glam::Vec4,
    nx1: glam::Vec4,
    ny1: glam::Vec4,
    nz1: glam::Vec4,
    nw1: glam::Vec4,
    ax1: glam::Vec4,
    ay1: glam::Vec4,
    az1: glam::Vec4,
}

impl EntityCullFrustum {
    /// Builds a conservative SOA-SIMD frustum from Minecraft 1.8.9 camera eye position,
    /// `(yaw_deg, pitch_deg)`, vertical FOV, and viewport aspect ratio (expanded by `+12°` FOV
    /// margin to safely absorb view bobbing, hurt-camera roll, and nausea wobble).
    pub fn from_mc_camera(
        eye: [f64; 3],
        yaw_deg: f32,
        pitch_deg: f32,
        fov_deg: f32,
        aspect: f32,
    ) -> Self {
        let yaw_rad = yaw_deg.to_radians();
        let pitch_rad = pitch_deg.to_radians();
        let fwd = glam::Vec3::new(
            -yaw_rad.sin() * pitch_rad.cos(),
            -pitch_rad.sin(),
            yaw_rad.cos() * pitch_rad.cos(),
        )
        .normalize_or(glam::Vec3::Z);
        let pos = glam::Vec3::new(eye[0] as f32, eye[1] as f32, eye[2] as f32);
        let view = glam::Mat4::look_to_rh(pos, fwd, glam::Vec3::Y);
        let safe_fov = (fov_deg + 12.0).clamp(45.0, 140.0).to_radians();
        let proj = glam::Mat4::perspective_rh(safe_fov, aspect.clamp(0.5, 4.0), 0.05, 1024.0);
        let vp = proj * view;
        let r0 = vp.row(0);
        let r1 = vp.row(1);
        let r2 = vp.row(2);
        let r3 = vp.row(3);
        let raw = [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2, r3 - r2];
        let mut planes = [glam::Vec4::ZERO; 6];
        for (i, p) in raw.into_iter().enumerate() {
            let len = glam::Vec3::new(p.x, p.y, p.z).length();
            planes[i] = if len > 1e-6 { p / len } else { p };
        }
        let nx0 = glam::Vec4::new(planes[0].x, planes[1].x, planes[2].x, planes[3].x);
        let ny0 = glam::Vec4::new(planes[0].y, planes[1].y, planes[2].y, planes[3].y);
        let nz0 = glam::Vec4::new(planes[0].z, planes[1].z, planes[2].z, planes[3].z);
        let nw0 = glam::Vec4::new(planes[0].w, planes[1].w, planes[2].w, planes[3].w);
        let nx1 = glam::Vec4::new(planes[4].x, planes[5].x, planes[4].x, planes[5].x);
        let ny1 = glam::Vec4::new(planes[4].y, planes[5].y, planes[4].y, planes[5].y);
        let nz1 = glam::Vec4::new(planes[4].z, planes[5].z, planes[4].z, planes[5].z);
        let nw1 = glam::Vec4::new(planes[4].w, planes[5].w, planes[4].w, planes[5].w);
        Self {
            nx0,
            ny0,
            nz0,
            nw0,
            ax0: nx0.abs(),
            ay0: ny0.abs(),
            az0: nz0.abs(),
            nx1,
            ny1,
            nz1,
            nw1,
            ax1: nx1.abs(),
            ay1: ny1.abs(),
            az1: nz1.abs(),
        }
    }

    #[inline(always)]
    pub fn intersects_aabb(&self, min: [f32; 3], max: [f32; 3]) -> bool {
        let cx = glam::Vec4::splat((min[0] + max[0]) * 0.5);
        let cy = glam::Vec4::splat((min[1] + max[1]) * 0.5);
        let cz = glam::Vec4::splat((min[2] + max[2]) * 0.5);
        let ex = glam::Vec4::splat((max[0] - min[0]) * 0.5);
        let ey = glam::Vec4::splat((max[1] - min[1]) * 0.5);
        let ez = glam::Vec4::splat((max[2] - min[2]) * 0.5);
        let d0 = self.nx0 * cx
            + self.ny0 * cy
            + self.nz0 * cz
            + self.nw0
            + self.ax0 * ex
            + self.ay0 * ey
            + self.az0 * ez;
        if d0.cmplt(glam::Vec4::ZERO).any() {
            return false;
        }
        let d1 = self.nx1 * cx
            + self.ny1 * cy
            + self.nz1 * cz
            + self.nw1
            + self.ax1 * ex
            + self.ay1 * ey
            + self.az1 * ez;
        !d1.cmplt(glam::Vec4::ZERO).any()
    }

    /// 3-state AABB vs 6-plane frustum test: `-1` = fully outside, `0` = straddling, `+1` = fully inside.
    #[inline(always)]
    pub fn classify_aabb(&self, min: [f32; 3], max: [f32; 3]) -> i8 {
        let cx = glam::Vec4::splat((min[0] + max[0]) * 0.5);
        let cy = glam::Vec4::splat((min[1] + max[1]) * 0.5);
        let cz = glam::Vec4::splat((min[2] + max[2]) * 0.5);
        let ex = glam::Vec4::splat((max[0] - min[0]) * 0.5);
        let ey = glam::Vec4::splat((max[1] - min[1]) * 0.5);
        let ez = glam::Vec4::splat((max[2] - min[2]) * 0.5);
        let c0 = self.nx0 * cx + self.ny0 * cy + self.nz0 * cz + self.nw0;
        let r0 = self.ax0 * ex + self.ay0 * ey + self.az0 * ez;
        if (c0 + r0).cmplt(glam::Vec4::ZERO).any() {
            return -1;
        }
        let c1 = self.nx1 * cx + self.ny1 * cy + self.nz1 * cz + self.nw1;
        let r1 = self.ax1 * ex + self.ay1 * ey + self.az1 * ez;
        if (c1 + r1).cmplt(glam::Vec4::ZERO).any() {
            return -1;
        }
        if !(c0 - r0).cmplt(glam::Vec4::ZERO).any() && !(c1 - r1).cmplt(glam::Vec4::ZERO).any() {
            1
        } else {
            0
        }
    }

    /// Ultra-fast 2.4× cheaper conservative sphere test against all 6 frustum planes
    /// (used for 1,750+ clustered dropped items and small entity blob shadows).
    #[inline(always)]
    pub fn intersects_sphere(&self, center: [f32; 3], radius: f32) -> bool {
        let cx = glam::Vec4::splat(center[0]);
        let cy = glam::Vec4::splat(center[1]);
        let cz = glam::Vec4::splat(center[2]);
        let r = glam::Vec4::splat(radius);
        let d0 = self.nx0 * cx + self.ny0 * cy + self.nz0 * cz + self.nw0 + r;
        if d0.cmplt(glam::Vec4::ZERO).any() {
            return false;
        }
        let d1 = self.nx1 * cx + self.ny1 * cy + self.nz1 * cz + self.nw1 + r;
        !d1.cmplt(glam::Vec4::ZERO).any()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct OpaqueEntityBatchKey {
    pub(super) texture: EntityBatchTexture,
    pub(super) block_light: u8,
    pub(super) sky_light: u8,
    pub(super) fullbright: bool,
    pub(super) no_fog: bool,
    pub(super) unshaded: bool,
    pub(super) overlay_bits: [u32; 4],
    pub(super) enchanted: bool,
    pub(super) cull_backface: bool,
    pub(super) destroy_stage: Option<u8>,
    /// `0` = opaque, `1` = translucent non-overlapping (`SignFont`), `2` = commutative additive.
    pub(super) blend_mode: u8,
}

/// Zero-allocation in-place coalescer for `LitEntityBatch`es: reuses a caller-owned
/// `FastHashMap<OpaqueEntityBatchKey, usize>` and returns consumed `(verts, indices)` `Vec`s into
/// `recycled_bufs` so steady-state frames avoid cross-thread `malloc`/`free` churn!
pub(super) fn coalesce_lit_entity_batches_into(
    batches: &mut Vec<LitEntityBatch>,
    opaque_slots: &mut valkyria_world::FastHashMap<OpaqueEntityBatchKey, usize>,
    out_merged: &mut Vec<LitEntityBatch>,
    mut recycled_bufs: Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
) {
    out_merged.clear();
    if batches.len() <= 1 {
        for b in batches.drain(..) {
            if !b.verts.is_empty() && !b.indices.is_empty() {
                out_merged.push(b);
            }
        }
        return;
    }
    opaque_slots.clear();
    let mut last_translucent_idx: Option<usize> = None;
    for mut batch in batches.drain(..) {
        if batch.verts.is_empty() || batch.indices.is_empty() {
            continue;
        }
        let global_blend_mode = if !batch.translucent && !batch.additive {
            Some(0u8)
        } else if batch.additive {
            Some(2u8)
        } else if batch.translucent
            && batch.texture == EntityBatchTexture::Extra(ExtraEntityTexture::SignFont)
        {
            Some(1u8)
        } else {
            None
        };
        if let Some(blend_mode) = global_blend_mode {
            let key = OpaqueEntityBatchKey {
                texture: batch.texture,
                block_light: batch.block_light,
                sky_light: batch.sky_light,
                fullbright: batch.fullbright,
                no_fog: batch.no_fog,
                unshaded: batch.unshaded,
                overlay_bits: [
                    batch.overlay_color[0].to_bits(),
                    batch.overlay_color[1].to_bits(),
                    batch.overlay_color[2].to_bits(),
                    batch.overlay_color[3].to_bits(),
                ],
                enchanted: batch.enchanted,
                cull_backface: batch.cull_backface,
                destroy_stage: batch.destroy_stage,
                blend_mode,
            };
            if let Some(&slot_idx) = opaque_slots.get(&key) {
                let dst = &mut out_merged[slot_idx];
                let base_v = dst.verts.len() as u32;
                dst.verts.extend_from_slice(&batch.verts);
                if base_v == 0 {
                    dst.indices.extend_from_slice(&batch.indices);
                } else {
                    dst.indices.reserve(batch.indices.len());
                    for &i in &batch.indices {
                        dst.indices.push(i + base_v);
                    }
                }
                if let Some(pool) = recycled_bufs.as_deref_mut()
                    && pool.len() < 128
                    && batch.verts.capacity() <= 8192
                    && batch.indices.capacity() <= 16384
                {
                    batch.verts.clear();
                    batch.indices.clear();
                    pool.push((batch.verts, batch.indices));
                }
            } else {
                let slot_idx = out_merged.len();
                opaque_slots.insert(key, slot_idx);
                out_merged.push(batch);
            }
        } else if let Some(prev_idx) = last_translucent_idx
            && let Some(prev) = out_merged.get_mut(prev_idx)
            && prev.translucent == batch.translucent
            && prev.additive == batch.additive
            && prev.texture == batch.texture
            && prev.block_light == batch.block_light
            && prev.sky_light == batch.sky_light
            && prev.fullbright == batch.fullbright
            && prev.no_fog == batch.no_fog
            && prev.unshaded == batch.unshaded
            && prev.overlay_color == batch.overlay_color
            && prev.enchanted == batch.enchanted
            && prev.cull_backface == batch.cull_backface
            && prev.destroy_stage == batch.destroy_stage
        {
            let base_v = prev.verts.len() as u32;
            prev.verts.extend_from_slice(&batch.verts);
            if base_v == 0 {
                prev.indices.extend_from_slice(&batch.indices);
            } else {
                prev.indices.reserve(batch.indices.len());
                for &i in &batch.indices {
                    prev.indices.push(i + base_v);
                }
            }
            if let Some(pool) = recycled_bufs.as_deref_mut()
                && pool.len() < 128
                && batch.verts.capacity() <= 8192
                && batch.indices.capacity() <= 16384
            {
                batch.verts.clear();
                batch.indices.clear();
                pool.push((batch.verts, batch.indices));
            }
        } else {
            last_translucent_idx = Some(out_merged.len());
            out_merged.push(batch);
        }
    }
}

/// Appends static cached geometry directly into a matching opaque `LitEntityBatch` (or pops a
/// warm buffer from `recycled_bufs`), eliminating per-frame `.clone()` allocations for cached
/// ItemFrames, Signs, Chests, EnderChests, and Skulls!
#[allow(clippy::too_many_arguments)]
#[inline]
pub(super) fn append_cached_opaque_lit_slice(
    out: &mut Vec<LitEntityBatch>,
    recycled_bufs: &mut Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
    tex: EntityBatchTexture,
    verts: &[EntityVertex],
    indices: &[u32],
    bl: u8,
    sl: u8,
    unshaded: bool,
    enchanted: bool,
    destroy_stage: Option<u8>,
) {
    if verts.is_empty() || indices.is_empty() {
        return;
    }
    if let Some(dst) = out.iter_mut().rev().take(24).find(|b| {
        !b.translucent
            && !b.additive
            && b.texture == tex
            && b.block_light == bl
            && b.sky_light == sl
            && !b.fullbright
            && !b.no_fog
            && b.unshaded == unshaded
            && b.overlay_color == [0.0; 4]
            && b.enchanted == enchanted
            && !b.cull_backface
            && b.destroy_stage == destroy_stage
    }) {
        let base_v = dst.verts.len() as u32;
        dst.verts.extend_from_slice(verts);
        if base_v == 0 {
            dst.indices.extend_from_slice(indices);
        } else {
            dst.indices.reserve(indices.len());
            for &i in indices {
                dst.indices.push(i + base_v);
            }
        }
        return;
    }
    let (mut v, mut i) = recycled_bufs
        .as_deref_mut()
        .and_then(|pool| pool.pop())
        .unwrap_or_else(|| (Vec::with_capacity(verts.len()), Vec::with_capacity(indices.len())));
    v.clear();
    i.clear();
    v.extend_from_slice(verts);
    i.extend_from_slice(indices);
    out.push(
        LitEntityBatch::opaque(tex, v, i, bl, sl)
            .with_unshaded(unshaded)
            .with_enchanted(enchanted)
            .with_destroy_stage(destroy_stage),
    );
}

#[inline]
pub(super) fn append_cached_translucent_lit_slice(
    out: &mut Vec<LitEntityBatch>,
    recycled_bufs: &mut Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
    tex: EntityBatchTexture,
    verts: &[EntityVertex],
    indices: &[u32],
    bl: u8,
    sl: u8,
) {
    if verts.is_empty() || indices.is_empty() {
        return;
    }
    let matched = if tex == EntityBatchTexture::Extra(ExtraEntityTexture::SignFont) {
        out.iter_mut().rev().take(24).find(|prev| {
            prev.translucent
                && !prev.additive
                && prev.texture == tex
                && prev.block_light == bl
                && prev.sky_light == sl
                && !prev.fullbright
                && !prev.no_fog
                && !prev.unshaded
                && prev.overlay_color == [0.0; 4]
                && !prev.enchanted
                && !prev.cull_backface
                && prev.destroy_stage.is_none()
        })
    } else {
        out.last_mut().filter(|prev| {
            prev.translucent
                && !prev.additive
                && prev.texture == tex
                && prev.block_light == bl
                && prev.sky_light == sl
                && !prev.fullbright
                && !prev.no_fog
                && !prev.unshaded
                && prev.overlay_color == [0.0; 4]
                && !prev.enchanted
                && !prev.cull_backface
                && prev.destroy_stage.is_none()
        })
    };
    if let Some(prev) = matched {
        let base_v = prev.verts.len() as u32;
        prev.verts.extend_from_slice(verts);
        if base_v == 0 {
            prev.indices.extend_from_slice(indices);
        } else {
            prev.indices.reserve(indices.len());
            for &i in indices {
                prev.indices.push(i + base_v);
            }
        }
        return;
    }
    let (mut v, mut i) = recycled_bufs
        .as_deref_mut()
        .and_then(|pool| pool.pop())
        .unwrap_or_else(|| (Vec::with_capacity(verts.len()), Vec::with_capacity(indices.len())));
    v.clear();
    i.clear();
    v.extend_from_slice(verts);
    i.extend_from_slice(indices);
    out.push(LitEntityBatch::translucent(tex, v, i, bl, sl, false));
}

#[derive(Clone)]
pub(super) struct CachedStaticTeMesh {
    pub(super) signature: (u64, u64),
    pub(super) primary_verts: Vec<EntityVertex>,
    pub(super) primary_indices: Vec<u32>,
    pub(super) secondary_verts: Vec<EntityVertex>,
    pub(super) secondary_indices: Vec<u32>,
    pub(super) gpu_box_sig: (u64, u64),
    pub(super) gpu_boxes: Vec<GpuEntityBoxInstance>,
}

pub(super) struct CachedTeLitChunkBatch {
    pub(super) tex: EntityBatchTexture,
    pub(super) bl: u8,
    pub(super) sl: u8,
    pub(super) translucent: bool,
    pub(super) verts: Vec<EntityVertex>,
    pub(super) indices: Vec<u32>,
}

pub(super) struct CachedBannerSpec {
    pub(super) block_origin: [f32; 3],
    pub(super) is_wall: bool,
    pub(super) meta: u8,
    pub(super) rgb: [f32; 3],
    pub(super) bl: u8,
    pub(super) sl: u8,
    pub(super) tex: EntityBatchTexture,
}

pub(super) struct CachedTeChunkBucket {
    pub(super) bmin: [f32; 3],
    pub(super) bmax: [f32; 3],
    pub(super) has_static: bool,
    pub(super) static_boxes: Vec<GpuEntityBoxInstance>,
    pub(super) custom_skulls: Vec<(u64, GpuEntityBoxInstance)>,
    pub(super) static_lit: Vec<CachedTeLitChunkBatch>,
    pub(super) banners: Vec<CachedBannerSpec>,
    pub(super) banner_sway_step: i64,
    pub(super) banner_cached_lit: Vec<CachedTeLitChunkBatch>,
    pub(super) dynamic_pos: Vec<BlockPos>,
}

pub(super) struct CachedEndPortalBucket {
    pub(super) bmin: [f32; 3],
    pub(super) bmax: [f32; 3],
    pub(super) packed_hash: u64,
    pub(super) portals: Vec<BlockPos>,
}

#[derive(Default)]
pub(super) struct CachedTeSpatialSnapshot {
    pub(super) key: (u64, usize, u64, usize, bool, usize, usize, bool),
    pub(super) valid: bool,
    pub(super) buckets: Vec<CachedTeChunkBucket>,
    pub(super) retained_vis_key: u64,
    pub(super) retained_sway_step: i64,
    pub(super) retained_ep_step: i64,
    pub(super) retained_ep_cam_q: [i32; 3],
    pub(super) retained_pack: Option<valkyria_render::RetainedLitEntityPack>,
    pub(super) static_te_lit_key: (u64, i64),
    pub(super) static_te_lit_verts: Vec<EntityVertex>,
    pub(super) static_te_lit_indices: Vec<u32>,
    pub(super) static_te_lit_draws: Vec<valkyria_render::RetainedLitDraw>,
    pub(super) retained_boxes_vis_key: u64,
    pub(super) retained_boxes_pack: Option<valkyria_render::RetainedEntityBoxPack>,
    pub(super) vis_bucket_scratch: Vec<usize>,
    pub(super) vis_box_bucket_scratch: Vec<usize>,
    pub(super) end_portal_buckets_sig: (usize, u64),
    pub(super) end_portal_buckets: Vec<CachedEndPortalBucket>,
    pub(super) vis_ep_full_buckets: Vec<usize>,
    pub(super) vis_end_portals_scratch: Vec<BlockPos>,
}

impl CachedTeSpatialSnapshot {
    pub(super) fn clear(&mut self) {
        self.valid = false;
        self.buckets.clear();
        self.retained_vis_key = 0;
        self.retained_sway_step = i64::MIN;
        self.retained_ep_step = i64::MIN;
        self.retained_ep_cam_q = [i32::MIN; 3];
        self.retained_pack = None;
        self.static_te_lit_key = (0, i64::MIN);
        self.static_te_lit_verts.clear();
        self.static_te_lit_indices.clear();
        self.static_te_lit_draws.clear();
        self.retained_boxes_vis_key = 0;
        self.retained_boxes_pack = None;
        self.vis_bucket_scratch.clear();
        self.vis_box_bucket_scratch.clear();
        self.end_portal_buckets_sig = (usize::MAX, 0);
        self.end_portal_buckets.clear();
        self.vis_ep_full_buckets.clear();
        self.vis_end_portals_scratch.clear();
    }
}

#[derive(Clone)]
pub(super) struct CachedItemFrameMesh {
    pub(super) signature: u64,
    pub(super) border_verts: Vec<EntityVertex>,
    pub(super) border_indices: Vec<u32>,
    /// Prebuilt GPU-instanced static ItemFrame border `(mesh_id, instance)` (rendered via `extruded_item.wgsl` `BlockAtlas`).
    pub(super) border_gpu_mesh: Option<(u32, GpuExtrudedItemInstance)>,
    pub(super) mounted: Option<(EntityBatchTexture, Vec<EntityVertex>, Vec<u32>, bool, bool)>,
    /// Prebuilt GPU-instanced flat 2D mounted item `((mesh_id, is_block_atlas, enchanted), instance)`.
    pub(super) mounted_gpu_extruded: Option<((u32, bool, bool), GpuExtrudedItemInstance)>,
    pub(super) resolved_map_id: Option<i32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct CachedArmorStandKey {
    pub(super) pos: [u32; 3],
    pub(super) yaw: u32,
    pub(super) invisible: bool,
    pub(super) bl: u8,
    pub(super) sl: u8,
    pub(super) ent_gen: u32,
    pub(super) meta_rev: u32,
    pub(super) equip_rev: u32,
    pub(super) uploaded_skins_len: u32,
}

#[derive(Clone)]
pub(super) struct CachedArmorStandGpu {
    pub(super) key: CachedArmorStandKey,
    pub(super) opaque_boxes: Vec<GpuEntityBoxInstance>,
    pub(super) custom_skin_boxes: Vec<(u64, bool, GpuEntityBoxInstance)>,
    pub(super) glint_boxes: Vec<GpuEntityBoxInstance>,
    pub(super) extruded: Vec<((u32, bool, bool), GpuExtrudedItemInstance)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct CachedPlayerKey {
    pub(super) flash: u32,
    pub(super) pos: [u32; 3],
    pub(super) body_yaw: u32,
    pub(super) head_yaw: u32,
    pub(super) head_pitch: u32,
    pub(super) limb_swing: u32,
    pub(super) limb_swing_amt: u32,
    pub(super) flags: u8,
    pub(super) bl: u8,
    pub(super) sl: u8,
    pub(super) ent_gen: u32,
    pub(super) meta_rev: u32,
    pub(super) equip_rev: u32,
    pub(super) uploaded_skins_len: u32,
    pub(super) uploaded_capes_len: u32,
}

#[derive(Clone, Copy)]
pub(super) struct CachedChestplateArms {
    pub(super) color_u32: u32,
    pub(super) overlay_u32: u32,
    pub(super) tex_layer: u32,
    pub(super) leather_overlay_layer: Option<u32>,
    pub(super) has_glint: bool,
}

#[derive(Clone, Copy)]
pub(super) struct CachedPlayerHeldGpu {
    pub(super) bucket_key: (u32, bool, bool),
    pub(super) local_mat: glam::Mat4,
    pub(super) base_color: [f32; 4],
    pub(super) overlay_color: [f32; 4],
}

#[derive(Clone)]
pub(super) struct CachedPlayerGpu {
    pub(super) key: CachedPlayerKey,
    pub(super) static_opaque: Vec<GpuEntityBoxInstance>,
    pub(super) custom_head_boxes: Vec<(u64, bool, GpuEntityBoxInstance)>,
    pub(super) static_glint: Vec<GpuEntityBoxInstance>,
    pub(super) static_body_box_count: u8,
    pub(super) remote_skin: Option<(u64, bool)>,
    pub(super) arm_pose: valkyria_models::mobs::player::CachedPlayerArmPose,
    pub(super) chestplate_arms: Option<CachedChestplateArms>,
    pub(super) held_item: Option<CachedPlayerHeldGpu>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct CachedMobKey {
    pub(super) mob_type: u8,
    pub(super) pos: [u32; 3],
    pub(super) body_yaw: u32,
    pub(super) head_yaw: u32,
    pub(super) head_pitch: u32,
    pub(super) limb_swing: u32,
    pub(super) limb_swing_amt: u32,
    pub(super) swing_progress: u32,
    pub(super) extra_f32: u32,
    pub(super) flags: u8, // bit 0: is_baby, bit 1: is_saddled
    pub(super) bl: u8,
    pub(super) sl: u8,
    pub(super) ent_gen: u32,
    pub(super) meta_rev: u32,
    pub(super) equip_rev: u32,
}

#[derive(Clone)]
pub(super) struct CachedMobCpuBatch {
    pub(super) texture: EntityBatchTexture,
    pub(super) verts: Vec<EntityVertex>,
    pub(super) indices: Vec<u32>,
    pub(super) bl: u8,
    pub(super) sl: u8,
    pub(super) translucent: bool,
    pub(super) fullbright: bool,
    pub(super) unshaded: bool,
    pub(super) additive: bool,
}

#[derive(Clone)]
pub(super) struct CachedMobGpu {
    pub(super) key: CachedMobKey,
    pub(super) opaque_boxes: Vec<GpuEntityBoxInstance>,
    pub(super) translucent_boxes: Vec<GpuEntityBoxInstance>,
    pub(super) cpu_batches: Vec<CachedMobCpuBatch>,
    pub(super) undead_arms: Option<valkyria_models::mobs::CachedUndeadArmPose>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct CachedEntityShadowsKey {
    pub(super) world_ptr: usize,
    pub(super) content_version: u64,
    pub(super) chunks_len: usize,
    pub(super) has_sky: bool,
    pub(super) skylight_sub: u8,
    pub(super) entities_pos_ver: u64,
    pub(super) meta_ver: u64,
    pub(super) self_entity_id: i32,
    pub(super) show_self: bool,
    pub(super) self_pos: [u32; 3],
    pub(super) cam_pos: [u32; 3],
}

#[derive(Default)]
pub(super) struct CachedEntityShadows {
    pub(super) key: Option<CachedEntityShadowsKey>,
    pub(super) any_moving: bool,
    pub(super) last_partial_ticks: u32,
    pub(super) verts: Vec<ParticleVertex>,
    pub(super) indices: Vec<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct CachedSkyDomeKey {
    pub(super) cam_pos: [u32; 3],
    pub(super) sky_rgb: [u32; 3],
    pub(super) fog_rgb: [u32; 3],
    pub(super) horizon_y: u32,
    pub(super) custom_sky: bool,
    pub(super) sunset_cel_bits: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct CachedSkyCelKey {
    pub(super) cam_pos: [u32; 3],
    pub(super) celestial_angle: u32,
    pub(super) cel_alpha: u32,
    pub(super) moon_phase: u8,
}

#[derive(Default)]
pub(super) struct CachedStaticSkyState {
    pub(super) dome_key: Option<CachedSkyDomeKey>,
    pub(super) cel_key: Option<CachedSkyCelKey>,
    pub(super) bg_pv_scratch: Vec<ParticleVertex>,
    pub(super) bg_verts: Vec<LineVertex>,
    pub(super) bg_idx: Vec<u32>,
    pub(super) sky_void_verts: Vec<ParticleVertex>,
    pub(super) sky_void_idx: Vec<u32>,
    pub(super) sun_verts: Vec<ParticleVertex>,
    pub(super) sun_idx: Vec<u32>,
    pub(super) moon_verts: Vec<ParticleVertex>,
    pub(super) moon_idx: Vec<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct CachedRaycastKey {
    pub(super) world_ptr: usize,
    pub(super) content_version: u64,
    pub(super) chunks_len: usize,
    pub(super) entities_pos_ver: u64,
    pub(super) gamemode: u8,
    pub(super) self_entity_id: i32,
    pub(super) mounted_vehicle: Option<i32>,
    pub(super) eye_bits: [u64; 3],
    pub(super) yaw_bits: u32,
    pub(super) pitch_bits: u32,
}

#[derive(Default)]
pub(super) struct CachedRaycastState {
    pub(super) last_key: Option<CachedRaycastKey>,
    pub(super) last_result: (
        Option<valkyria_world::BlockHit>,
        Option<valkyria_entities::EntityHit>,
    ),
    pub(super) grid_pos_ver: u64,
    pub(super) max_half_w: f64,
    pub(super) grid_buckets: valkyria_world::FastHashMap<(i32, i32), Vec<u32>>,
    pub(super) candidates_scratch: Vec<u32>,
}

/// Exact world + entity tick snapshot key for omnidirectional GPU-animated dropped items.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct CachedDroppedItemsKey {
    pub(super) world_ptr: usize,
    pub(super) content_version: u64,
    pub(super) chunks_len: usize,
    pub(super) has_sky: bool,
    pub(super) entities_pos_ver: u64,
    pub(super) entities_tick_ver: u64,
    pub(super) meta_ver: u64,
}

/// Omnidirectional 64m GPU-animated dropped item snapshot (rebuilt at most once per 20 TPS tick
/// or when the camera crosses the nearest 64m distance-cull boundary; 0 CPU entity loop on hit!).
#[derive(Default)]
pub(super) struct CachedDroppedItemsState {
    pub(super) key: Option<CachedDroppedItemsKey>,
    pub(super) built_cam_pos: [f32; 3],
    pub(super) valid_radius_sq: f32,
    pub(super) uvs: Vec<GpuDroppedBlockUvSet>,
    pub(super) blocks: Vec<GpuDroppedBlockInstance>,
    pub(super) glint: Vec<GpuDroppedBlockInstance>,
    pub(super) uv_map: valkyria_world::FastHashMap<u16, (u16, u32, u32)>,
    pub(super) flat_scratch: ExtrudedBucketScratch,
    pub(super) dynamic_item_ids: Vec<i32>,
}

/// Exact world + entity tick snapshot key for steady-pose hubs/bases (stationary Players,
/// ArmorStands, Mobs, and ItemFrames). Invalidates immediately on ANY move, rotation, spawn,
/// despawn, tick, metadata, equipment, skin/cape/map upload, or world-light change!
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct CachedSteadyEntitiesKey {
    pub(super) world_ptr: usize,
    pub(super) content_version: u64,
    pub(super) chunks_len: usize,
    pub(super) has_sky: bool,
    pub(super) entities_pos_ver: u64,
    pub(super) entities_tick_ver: u64,
    pub(super) meta_ver: u64,
    pub(super) equip_ver: u64,
    pub(super) uploaded_skins_len: u32,
    pub(super) uploaded_capes_len: u32,
    pub(super) uploaded_maps_len: u32,
    pub(super) gamemode: u8,
    pub(super) self_entity_id: i32,
    pub(super) has_riding: bool,
    pub(super) has_creeper_swell: bool,
    pub(super) has_golem_rose: bool,
    pub(super) has_saddled_pigs: bool,
    pub(super) items_handled_by_cache: bool,
}

#[derive(Clone, Copy)]
pub(super) struct CachedSteadyBreathingPlayer {
    pub(super) age_ticks: u32,
    pub(super) bl: u8,
    pub(super) sl: u8,
    pub(super) arm_pose: valkyria_models::mobs::player::CachedPlayerArmPose,
    pub(super) chestplate_arms: Option<CachedChestplateArms>,
    pub(super) held_item: Option<CachedPlayerHeldGpu>,
}

/// Reusable direct-mapped 64-slot dropped-item scratch tables stored in [`SessionCaches`]
/// to eliminate 4.1 KB of per-frame stack initialization when no dynamic dropped items exist.
pub(super) struct DroppedFastScratch {
    pub(super) uv_fast: [(u16, (u16, u32, u32)); 64],
    pub(super) flat_fast: [((i16, i16), (u32, bool, [f32; 4], [f32; 4])); 64],
}

impl Default for DroppedFastScratch {
    fn default() -> Self {
        Self {
            uv_fast: [(u16::MAX, (0, 0, 0)); 64],
            flat_fast: [((i16::MIN, i16::MIN), (0, false, [1.0; 4], [1.0; 4])); 64],
        }
    }
}

impl DroppedFastScratch {
    #[inline]
    pub(super) fn reset_uv(&mut self) {
        self.uv_fast.fill((u16::MAX, (0, 0, 0)));
    }

    #[inline]
    pub(super) fn reset_flat(&mut self) {
        self.flat_fast
            .fill(((i16::MIN, i16::MIN), (0, false, [1.0; 4], [1.0; 4])));
    }
}

#[derive(Clone)]
pub(super) struct CachedSteadyLitDynamic {
    pub(super) texture: EntityBatchTexture,
    pub(super) verts: Vec<EntityVertex>,
    pub(super) indices: Vec<u32>,
    pub(super) bl: u8,
    pub(super) sl: u8,
    pub(super) unshaded: bool,
    pub(super) enchanted: bool,
}

/// Omnidirectional steady-pose entity snapshot: packs all stationary ArmorStand/Mob/Player static
/// body/armor boxes into one persistent GPU VRAM `RetainedEntityBoxPack` and static ItemFrame/Mob
/// CPU meshes into one `RetainedLitEntityPack`, leaving ONLY breathing arms & moving `dynamic_ids`
/// to run per frame (0 HashMap probes and 0 static PCIe uploads across sub-tick & 360° rotation frames!).
#[derive(Default)]
pub(super) struct CachedSteadyEntitiesState {
    pub(super) last_seen_key: Option<CachedSteadyEntitiesKey>,
    pub(super) key: Option<CachedSteadyEntitiesKey>,
    pub(super) built_cam_pos: [f32; 3],
    pub(super) valid_radius_sq: f32,
    pub(super) static_box_pack: Option<valkyria_render::RetainedEntityBoxPack>,
    pub(super) static_translucent: Vec<GpuEntityBoxInstance>,
    pub(super) static_extruded: ExtrudedBucketScratch,
    pub(super) static_lit_pack: Option<valkyria_render::RetainedLitEntityPack>,
    pub(super) static_lit_dynamic: Vec<CachedSteadyLitDynamic>,
    pub(super) breathing_undead: Vec<(u32, valkyria_models::mobs::CachedUndeadArmPose)>,
    pub(super) breathing_players: Vec<CachedSteadyBreathingPlayer>,
    pub(super) breathing_skin_keys: Vec<u64>,
    pub(super) dynamic_ids: Vec<i32>,
}

impl CachedSteadyEntitiesState {
    pub(super) fn clear(&mut self) {
        self.last_seen_key = None;
        self.key = None;
        self.static_box_pack = None;
        self.static_translucent.clear();
        self.static_extruded.clear_instances();
        self.static_extruded.active_order.clear();
        self.static_lit_pack = None;
        self.static_lit_dynamic.clear();
        self.breathing_undead.clear();
        self.breathing_players.clear();
        self.breathing_skin_keys.clear();
        self.dynamic_ids.clear();
    }
}

#[derive(Default)]
pub(super) struct MergedRetainedBoxCache {
    pub(super) versions: (u64, u64),
    pub(super) pack: Option<valkyria_render::RetainedEntityBoxPack>,
}

#[derive(Default)]
pub(super) struct MergedRetainedLitCache {
    pub(super) versions: (u64, u64),
    pub(super) pack: Option<valkyria_render::RetainedLitEntityPack>,
}

