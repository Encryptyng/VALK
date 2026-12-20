//! Session-local GPU, UI and mesh caches and reusable per-frame scratch space.
//! Each field keeps its own borrow so independent render passes can overlap.
use super::*;
use valkyria_models::held_item_3d::ThirdPersonHeldItem;
use valkyria_world::FastHashMap;
use std::cell::RefCell;

#[derive(Default)]
pub(in crate::session) struct SessionCaches {
    pub(in crate::session) fancy_clouds: RefCell<CachedFancyCloudsState>,
    pub(in crate::session) lightmap_cpu: RefCell<CachedLightmapCpu>,
    pub(in crate::session) f3_overlay: RefCell<CachedF3Overlay>,
    pub(in crate::session) gpu_nametags: RefCell<CachedGpuNametags>,
    pub(in crate::session) shadow_blocks: RefCell<CachedShadowBlocks>,
    pub(in crate::session) particle_light_blocks: RefCell<CachedParticleLightBlocks>,
    pub(in crate::session) gpu_particles: RefCell<CachedGpuParticles>,
    pub(in crate::session) entity_light_blocks: RefCell<CachedEntityLightBlocks>,
    pub(in crate::session) inventory_screen: RefCell<CachedInventoryScreen>,
    pub(in crate::session) chest_screen: RefCell<CachedChestScreen>,
    pub(in crate::session) pause_screen: RefCell<CachedPauseScreen>,
    pub(in crate::session) creative_screen: RefCell<CachedCreativeScreen>,
    pub(in crate::session) chat_screen: RefCell<CachedChatScreen>,
    pub(in crate::session) crafting_screen: RefCell<CachedCraftingScreen>,
    pub(in crate::session) paper_doll: RefCell<CachedPaperDoll>,
    pub(in crate::session) hud_state: RefCell<CachedHudState>,
    pub(in crate::session) overlay_batches: RefCell<CachedOverlayBatches>,
    /// Cache mapping FNV-1a hash of `owner_textures_b64` -> decoded skin UUID so Skull TEs and
    /// worn player heads never base64-decode & JSON-parse Mojang profiles on the render thread!
    pub(in crate::session) skull_b64_uuid: RefCell<FastHashMap<u64, Option<[u8; 16]>>>,
    /// Cache mapping `(is_block_atlas, item_uv_bits, overlay_uv_bits)` -> pixel-tight local 3D
    /// extruded sprite mesh + persistent GPU snapshot (`80–120` verts vs `264–528`, 1 draw/sprite!).
    pub(in crate::session) extruded_items: RefCell<ExtrudedItemMeshCache>,
    /// Reusable per-frame instance buckets `(mesh_id, is_block_atlas, enchanted) -> instances`
    /// flattened into `FrameExtras::gpu_extruded_instances` with O(1) lookup and zero allocations.
    pub(in crate::session) scratch_extruded_buckets: RefCell<ExtrudedBucketScratch>,
    /// Cache mapping `(item_id, damage)` -> resolved [`ThirdPersonHeldItem`] atlas UVs & tints
    /// so 60+ players holding swords/bows/apples/blocks skip per-frame string HashMap atlas lookups!
    pub(in crate::session) third_person_item_visuals: RefCell<FastHashMap<(i16, i16), ThirdPersonHeldItem>>,
    /// Cache mapping packed block state `((id << 4) | meta)` -> `(GpuDroppedBlockUvSet, side_tint, top_tint)`
    /// so 1,500+ TNT dropped blocks perform ZERO string HashMap atlas lookups per frame!
    pub(in crate::session) dropped_block_uvs: RefCell<FastHashMap<u16, (GpuDroppedBlockUvSet, [f32; 4], [f32; 4])>>,
    /// Cache mapping packed block state `((id << 4) | meta)` -> `(HeldBlockFaceUvs, tint_top, tint_side)`
    /// so worn pumpkins/blocks on ArmorStands, Snowmen, Endermen, Minecarts, FallingBlocks, and
    /// MovingPistons perform O(1) u16 lookups instead of 6 string-atlas lookups per entity per frame!
    pub(in crate::session) all_six_block_face_uvs: RefCell<FastHashMap<u16, (HeldBlockFaceUvs, [f32; 4], [f32; 4])>>,
    /// Cache mapping `(item_id, damage)` -> resolved flat dropped item visual UVs & tints
    /// (for non-leather-dyed items), avoiding per-item string atlas lookups!
    pub(in crate::session) dropped_item_visuals:
        RefCell<FastHashMap<(i16, i16), ([f32; 4], [f32; 4], Option<[f32; 4]>, [f32; 4])>>,
    /// Direct 1-lookup cache `(item_id, damage) -> (mesh_id, is_block_atlas, base_color, ov_color)`
    /// for GPU-instanced flat 2D dropped items (eliminates double hash + RefCell churn on 250+ drops!).
    pub(in crate::session) dropped_flat_gpu: RefCell<FastHashMap<(i16, i16), (u32, bool, [f32; 4], [f32; 4])>>,
    /// Direct 1-lookup cache `(item_id, damage, variant_u8) -> (mesh_id, is_block_atlas, base_color, ov_color)`
    /// for GPU-instanced third-person held 2D items (120-player PvP swords/bows/tools in 1 lookup!).
    pub(in crate::session) tp_extruded_gpu: RefCell<FastHashMap<(i16, i16, u8), (u32, bool, [f32; 4], [f32; 4])>>,
    /// O(1) per-frame `skin_key -> skin_keys_idx` map eliminating O(N²) linear scan for 120+ skinned players.
    pub(in crate::session) scratch_skin_key_to_slot: RefCell<FastHashMap<u64, u32>>,
    /// Reusable per-frame deduplication map `bstate -> (uv_set_idx, side_rgba8, top_rgba8)` for
    /// `FrameExtras::gpu_dropped_block_uvs` (1 single HashMap lookup & zero `RefCell` borrows on hit!).
    pub(in crate::session) scratch_dropped_uv_palette_map: RefCell<FastHashMap<u16, (u16, u32, u32)>>,
    pub(in crate::session) scratch_dropped_fast: RefCell<DroppedFastScratch>,
    /// Reusable coalescing scratch map + scratch `Vec<LitEntityBatch>` so crowded PvP frames never
    /// allocate a temporary `FastHashMap` during entity batch building!
    pub(in crate::session) scratch_entity_batch_slots: RefCell<FastHashMap<OpaqueEntityBatchKey, usize>>,
    pub(in crate::session) scratch_unmerged_entity_batches: RefCell<Vec<LitEntityBatch>>,
    /// Cache of static TileEntity meshes (Signs + 4-line font, closed Chests/EnderChests, Skulls)
    /// keyed by `BlockPos` + exact deterministic signature.
    pub(in crate::session) static_te_meshes: RefCell<FastHashMap<BlockPos, CachedStaticTeMesh>>,
    /// Chunk-bucketed spatial snapshot cache for static TileEntities (chests, signs, skulls,
    /// custom player heads, and 60Hz-swayed banners) so 775-TE lobbies skip per-TE hash/world/light work.
    pub(in crate::session) te_spatial: RefCell<CachedTeSpatialSnapshot>,
    /// Cache of static ItemFrame border + mounted item/map meshes keyed by entity ID.
    pub(in crate::session) item_frame_meshes: RefCell<FastHashMap<i32, CachedItemFrameMesh>>,
    /// Cache of steady-pose GPU-instanced ArmorStand boxes + worn/held extruded items keyed by entity ID.
    pub(in crate::session) armor_stand_gpu: RefCell<FastHashMap<i32, CachedArmorStandGpu>>,
    /// Level-2 steady-pose remote Player cache (caches static body/head/leg/armor boxes + recomputes
    /// ONLY the 2 breathing arms & held item transform bit-for-bit as `partial_ticks` ticks!).
    pub(in crate::session) player_gpu: RefCell<FastHashMap<i32, CachedPlayerGpu>>,
    /// Cache of steady-pose non-age Mob GPU boxes + CPU feature slices (IronGolem, SpiderEyes, etc.).
    pub(in crate::session) mob_gpu: RefCell<FastHashMap<i32, CachedMobGpu>>,
    /// Cache of static sky dome, sunset fan, void hemisphere, sun, and moon geometry.
    pub(in crate::session) static_sky: RefCell<CachedStaticSkyState>,
    /// Cache of entity ground drop-shadow geometry (`shadow_verts`, `shadow_indices`) keyed on
    /// `entities.pos_version()`, world version, and camera position (omnidirectional 16m).
    pub(in crate::session) entity_shadows: RefCell<CachedEntityShadows>,
    /// Omnidirectional 64m GPU-animated dropped item snapshot (0 CPU entity loop across sub-tick frames).
    pub(in crate::session) dropped_items: RefCell<CachedDroppedItemsState>,
    /// Omnidirectional steady-pose entity snapshot + retained GPU VRAM static entity packs.
    pub(in crate::session) steady_entities: RefCell<CachedSteadyEntitiesState>,
    pub(in crate::session) merged_retained_boxes: RefCell<MergedRetainedBoxCache>,
    pub(in crate::session) merged_retained_lit: RefCell<MergedRetainedLitCache>,
    /// 2-level cache for the first-person arm / held block / extruded 2D item mesh.
    pub(in crate::session) first_person_mesh: RefCell<CachedFirstPersonMesh>,
    /// Exact 1-slot raycast cache + lazy chunk spatial grid for O(1) entity raycasting.
    pub(in crate::session) raycast: RefCell<CachedRaycastState>,
}

impl SessionCaches {
    pub(in crate::session) fn new() -> Self {
        Self {
            scratch_unmerged_entity_batches: RefCell::new(Vec::with_capacity(64)),
            ..Default::default()
        }
    }

    /// Rebuild meshes on either a world or atlas change.
    pub(in crate::session) fn invalidate_world_meshes(&mut self) {
        self.static_te_meshes.get_mut().clear();
        self.te_spatial.get_mut().clear();
        self.item_frame_meshes.get_mut().clear();
        self.armor_stand_gpu.get_mut().clear();
        self.player_gpu.get_mut().clear();
        self.mob_gpu.get_mut().clear();
        let sky = self.static_sky.get_mut();
        sky.dome_key = None;
        sky.cel_key = None;
        let rc = self.raycast.get_mut();
        rc.last_key = None;
        rc.grid_pos_ver = 0;
        self.entity_shadows.get_mut().key = None;
        self.dropped_items.get_mut().key = None;
        self.steady_entities.get_mut().clear();
        let mb = self.merged_retained_boxes.get_mut();
        mb.versions = (0, 0);
        mb.pack = None;
        let ml = self.merged_retained_lit.get_mut();
        ml.versions = (0, 0);
        ml.pack = None;
    }

    /// A pack reload also invalidates cached texture coordinates, styled text and item models.
    pub(in crate::session) fn invalidate_resources(&mut self) {
        self.invalidate_world_meshes();
        {
            let h = self.hud_state.get_mut();
            h.key_hash = 0;
            h.state = None;
        }
        {
            let o = self.overlay_batches.get_mut();
            o.key_hash = 0;
            o.batches = None;
        }
        self.extruded_items.get_mut().clear_for_reload();
        self.scratch_extruded_buckets.get_mut().clear_all();
        self.third_person_item_visuals.get_mut().clear();
        self.dropped_block_uvs.get_mut().clear();
        self.all_six_block_face_uvs.get_mut().clear();
        self.dropped_item_visuals.get_mut().clear();
        self.dropped_flat_gpu.get_mut().clear();
        self.scratch_dropped_fast.get_mut().reset_flat();
        self.tp_extruded_gpu.get_mut().clear();
        self.inventory_screen.get_mut().key = None;
        self.chest_screen.get_mut().key = None;
        self.pause_screen.get_mut().key = None;
        self.creative_screen.get_mut().key = None;
        self.chat_screen.get_mut().key = None;
        self.crafting_screen.get_mut().key = None;
        self.first_person_mesh.get_mut().base_key = None;
    }
}
