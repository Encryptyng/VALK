//! Armor layers, third-person held items, dropped items, worn heads, and skull profile resolution.






/// Extracts optional custom leather armor dye RGB (`display.color`) from an `ItemStack`.


use crate::item_icons::{resolve_item_visual_uv, stack_has_glint};
use valkyria_assets::skins::{
    is_slim_default_skin as is_slim_skin, parse_textures_property_base64,
};
use valkyria_models::{
    EntityVertex, GpuExtrudedItemInstance, MODEL_SCALE, MobTextureKey, PLAYER_RENDER_SCALE,
    PlayerAnimState,
};
use valkyria_models::armor_layers::{
    ArmorPieceSpec, ArmorTier, ArmorWearerKind, append_worn_skull_box_instances_ex,
    build_armor_layer_mesh_for_wearer_ex, build_leather_overlay_mesh_for_wearer_ex,
    build_worn_skull_mesh_ex,
};
use valkyria_models::held_item_3d::{
    BuiltInTileEntity, HeldItemTextureKind, ThirdPersonHeldItem, ThirdPersonHolder,
    build_held_banner_mesh, build_held_chest_mesh, build_held_skull_mesh,
    builtin_tile_entity_for_item, item_uses_item_atlas,
};
use valkyria_models::item_entities::{
    DroppedItemState, GpuDroppedBlockInstance, GpuDroppedBlockUvSet,
    build_dropped_builtin_tile_entity_mesh, build_dropped_item_entity_mesh_with_rgba,
};
use valkyria_models::wave5_layers::build_custom_head_mesh_ex;
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};
use valkyria_render::{EntityBatchTexture, ExtraEntityTexture, LitEntityBatch, entity_box_layers};
use super::GameSession;

use super::caches::*;

#[inline]
pub(super) fn leather_dye_rgb(stack: &ItemStack) -> Option<u32> {
    if !matches!(stack.item_id, 298..=301) {
        return None;
    }
    stack
        .nbt
        .as_ref()
        .and_then(|n| n.get_compound("display"))
        .and_then(|d| d.get_int("color"))
        .map(|c| (c as u32) & 0x00FF_FFFF)
}

/// Extracts `(base_color, patterns)` from a vanilla 1.8.9 Banner item stack (`item_id == 425`),
/// reading `BlockEntityTag.Base` (defaulting to `stack.damage & 0x0F`) and `BlockEntityTag.Patterns`.
pub(super) fn banner_item_base_and_patterns(stack: &ItemStack) -> (u8, Vec<(String, u8)>) {
    let block_entity_tag = stack
        .nbt
        .as_ref()
        .and_then(|n| n.get_compound("BlockEntityTag"));
    let base_color = block_entity_tag
        .and_then(|b| b.get_int("Base"))
        .map(|v| (v & 0x0F) as u8)
        .unwrap_or((stack.damage & 0x0F) as u8);
    let mut patterns = Vec::new();
    if let Some(list) = block_entity_tag.and_then(|b| b.get_list("Patterns")) {
        for tag in list {
            if let NbtTag::Compound(entry) = tag
                && let Some(code) = entry.get_string("Pattern")
            {
                let dye = (entry.get_int("Color").unwrap_or(0) & 0x0F) as u8;
                patterns.push((code.to_owned(), dye));
            }
        }
    }
    (base_color, patterns)
}

/// Deterministic FNV-1a hash for a Banner `(base_color, patterns)` spec used to deduplicate
/// `ExtraEntityTexture::DynamicBanner` uploads.
pub(super) fn banner_spec_hash(base_color: u8, patterns: &[(String, u8)]) -> u64 {
    let mut h: u64 = 0xCBF2_9CE4_8422_2325 ^ (base_color as u64);
    for (code, dye) in patterns {
        for b in code.bytes() {
            h = (h ^ (b as u64)).wrapping_mul(0x1000_0000_01B3);
        }
        h = (h ^ (*dye as u64)).wrapping_mul(0x1000_0000_01B3);
    }
    h
}

/// Dedicated non-colliding `ScreenTexture::DynamicUiIcon(u64)` sentinel keys for default
/// vanilla Steve & Alex 64×64 player skin sheets in the Tab list (`GuiPlayerTabOverlay`).
pub const TAB_HEAD_STEVE_ICON_KEY: u64 = 0x5441_425F_5354_4556; // "TAB_STEV"
pub const TAB_HEAD_ALEX_ICON_KEY: u64 = 0x5441_425F_414C_4558; // "TAB_ALEX"
const TAB_HEAD_SKIN_KEY_SALT: u64 = 0x5441_425F_534B_494E; // "TAB_SKIN"

#[inline]
pub fn tab_head_ui_icon_key(uuid: [u8; 16]) -> u64 {
    skin_key_from_uuid(uuid) ^ TAB_HEAD_SKIN_KEY_SALT
}


impl GameSession {
    /// Push a worn armor piece mesh, plus the exact vanilla untinted leather overlay pass
    /// (`leather_layer_{1,2}_overlay.png`) whenever `spec.tier == ArmorTier::Leather`!
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_armor_piece_batch(
        p: [f32; 3],
        anim: &PlayerAnimState,
        spec: &ArmorPieceSpec,
        wearer: ArmorWearerKind,
        is_riding: bool,
        death_time: f32,
        bl: u8,
        sl: u8,
        overlay: [f32; 4],
        allow_merge: bool,
        recycled_bufs: &mut Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
        entity_batches: &mut Vec<LitEntityBatch>,
    ) {
        let (mut av, mut ai) = recycled_bufs
            .as_deref_mut()
            .and_then(|pool| pool.pop())
            .unwrap_or_else(|| (Vec::with_capacity(96), Vec::with_capacity(144)));
        av.clear();
        ai.clear();
        build_armor_layer_mesh_for_wearer_ex(
            p,
            anim,
            spec,
            wearer,
            is_riding,
            death_time,
            &mut av,
            &mut ai,
        );
        if !av.is_empty() {
            let tex = Self::armor_texture_for(spec.tier, spec.slot.layer_index());
            if allow_merge && overlay == [0.0; 4] {
                append_cached_opaque_lit_slice(
                    entity_batches,
                    recycled_bufs,
                    EntityBatchTexture::Extra(tex),
                    &av,
                    &ai,
                    bl,
                    sl,
                    false,
                    spec.has_glint,
                    None,
                );
                if let Some(pool) = recycled_bufs.as_deref_mut()
                    && pool.len() < 128
                {
                    pool.push((av, ai));
                }
            } else {
                entity_batches.push(
                    LitEntityBatch::opaque(EntityBatchTexture::Extra(tex), av, ai, bl, sl)
                        .with_overlay_color(overlay)
                        .with_enchanted(spec.has_glint),
                );
            }
        } else if let Some(pool) = recycled_bufs.as_deref_mut()
            && pool.len() < 128
        {
            pool.push((av, ai));
        }
        if spec.tier == ArmorTier::Leather {
            let (mut ov_v, mut ov_i) = recycled_bufs
                .as_deref_mut()
                .and_then(|pool| pool.pop())
                .unwrap_or_else(|| (Vec::with_capacity(96), Vec::with_capacity(144)));
            ov_v.clear();
            ov_i.clear();
            let _ = build_leather_overlay_mesh_for_wearer_ex(
                p,
                anim,
                spec.slot,
                spec.has_glint,
                wearer,
                is_riding,
                death_time,
                &mut ov_v,
                &mut ov_i,
            );
            if !ov_v.is_empty() {
                let ov_tex = if spec.slot.layer_index() == 2 {
                    ExtraEntityTexture::ArmorLeather2Overlay
                } else {
                    ExtraEntityTexture::ArmorLeather1Overlay
                };
                if allow_merge && overlay == [0.0; 4] {
                    append_cached_opaque_lit_slice(
                        entity_batches,
                        recycled_bufs,
                        EntityBatchTexture::Extra(ov_tex),
                        &ov_v,
                        &ov_i,
                        bl,
                        sl,
                        false,
                        false,
                        None,
                    );
                    if let Some(pool) = recycled_bufs.as_deref_mut()
                        && pool.len() < 128
                    {
                        pool.push((ov_v, ov_i));
                    }
                } else {
                    entity_batches.push(
                        LitEntityBatch::opaque(
                            EntityBatchTexture::Extra(ov_tex),
                            ov_v,
                            ov_i,
                            bl,
                            sl,
                        )
                        .with_overlay_color(overlay),
                    );
                }
            } else if let Some(pool) = recycled_bufs.as_deref_mut()
                && pool.len() < 128
            {
                pool.push((ov_v, ov_i));
            }
        }
    }

    pub(super) fn armor_texture_for(tier: ArmorTier, layer: u8) -> ExtraEntityTexture {
        match (tier, layer) {
            (ArmorTier::Leather, 2) => ExtraEntityTexture::ArmorLeather2,
            (ArmorTier::Leather, _) => ExtraEntityTexture::ArmorLeather1,
            (ArmorTier::Chainmail, 2) => ExtraEntityTexture::ArmorChain2,
            (ArmorTier::Chainmail, _) => ExtraEntityTexture::ArmorChain1,
            (ArmorTier::Iron, 2) => ExtraEntityTexture::ArmorIron2,
            (ArmorTier::Iron, _) => ExtraEntityTexture::ArmorIron1,
            (ArmorTier::Diamond, 2) => ExtraEntityTexture::ArmorDiamond2,
            (ArmorTier::Diamond, _) => ExtraEntityTexture::ArmorDiamond1,
            (ArmorTier::Gold, 2) => ExtraEntityTexture::ArmorGold2,
            (ArmorTier::Gold, _) => ExtraEntityTexture::ArmorGold1,
        }
    }

    #[inline]
    pub(super) const fn armor_box_layers_for(tier: ArmorTier, layer: u8) -> (u32, Option<u32>) {
        match (tier, layer) {
            (ArmorTier::Leather, 2) => (
                entity_box_layers::ARMOR_LEATHER_2,
                Some(entity_box_layers::ARMOR_LEATHER_2_OVERLAY),
            ),
            (ArmorTier::Leather, _) => (
                entity_box_layers::ARMOR_LEATHER_1,
                Some(entity_box_layers::ARMOR_LEATHER_1_OVERLAY),
            ),
            (ArmorTier::Chainmail, 2) => (entity_box_layers::ARMOR_CHAIN_2, None),
            (ArmorTier::Chainmail, _) => (entity_box_layers::ARMOR_CHAIN_1, None),
            (ArmorTier::Iron, 2) => (entity_box_layers::ARMOR_IRON_2, None),
            (ArmorTier::Iron, _) => (entity_box_layers::ARMOR_IRON_1, None),
            (ArmorTier::Gold, 2) => (entity_box_layers::ARMOR_GOLD_2, None),
            (ArmorTier::Gold, _) => (entity_box_layers::ARMOR_GOLD_1, None),
            (ArmorTier::Diamond, 2) => (entity_box_layers::ARMOR_DIAMOND_2, None),
            (ArmorTier::Diamond, _) => (entity_box_layers::ARMOR_DIAMOND_1, None),
        }
    }

    #[inline]
    pub(super) fn builtin_te_world_texture(te_kind: BuiltInTileEntity, damage: i16) -> EntityBatchTexture {
        match te_kind {
            BuiltInTileEntity::Chest => EntityBatchTexture::Mob(MobTextureKey::ChestNormal),
            BuiltInTileEntity::TrappedChest => {
                EntityBatchTexture::Extra(ExtraEntityTexture::TrappedChest)
            }
            BuiltInTileEntity::EnderChest => {
                EntityBatchTexture::Extra(ExtraEntityTexture::ChestEnder)
            }
            BuiltInTileEntity::Skull => match damage.max(0) as u8 {
                1 => EntityBatchTexture::Extra(ExtraEntityTexture::WitherSkeleton),
                2 => EntityBatchTexture::Mob(MobTextureKey::Zombie),
                3 => EntityBatchTexture::Mob(MobTextureKey::Steve),
                4 => EntityBatchTexture::Mob(MobTextureKey::Creeper),
                _ => EntityBatchTexture::Mob(MobTextureKey::Skeleton),
            },
            BuiltInTileEntity::Banner => {
                EntityBatchTexture::Extra(ExtraEntityTexture::DynamicBanner)
            }
        }
    }

    /// Resolves the live GPU texture for a built-in 3D TileEntity item (`54`, `146`, `130`, `397`, `425`),
    /// honoring custom `SkullOwner` player skins (`397:3`) and cached patterned Banners (`425`) when present.
    pub(super) fn resolve_builtin_te_stack_texture(
        &self,
        te_kind: BuiltInTileEntity,
        stack_opt: Option<&ItemStack>,
        damage: i16,
    ) -> EntityBatchTexture {
        match te_kind {
            BuiltInTileEntity::Skull if damage == 3 => self.resolve_skull_nbt_texture_cached(
                3,
                stack_opt.and_then(|st| st.nbt.as_ref()),
            ),
            BuiltInTileEntity::Banner => {
                if !self.uploaded_banner_keys.is_empty()
                    && let Some(st) = stack_opt
                {
                    let (base, pats) = banner_item_base_and_patterns(st);
                    let bh = banner_spec_hash(base, &pats);
                    if self.uploaded_banner_keys.contains(&bh) {
                        return EntityBatchTexture::CachedBanner(bh);
                    }
                }
                EntityBatchTexture::Extra(ExtraEntityTexture::DynamicBanner)
            }
            _ => Self::builtin_te_world_texture(te_kind, damage),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn append_third_person_held_item_lit(
        &self,
        holder: ThirdPersonHolder,
        pos: [f32; 3],
        anim: &PlayerAnimState,
        held_st: &ItemStack,
        variant: ThirdPersonItemVariant,
        is_slim: bool,
        is_baby: bool,
        is_riding: bool,
        bl: u8,
        sl: u8,
        glint_override: Option<bool>,
        precomputed_player_limbs: Option<&valkyria_models::mobs::player::PlayerLimbMatrices>,
        tp_gpu_cache: Option<
            &mut valkyria_world::FastHashMap<(i16, i16, u8), (u32, bool, [f32; 4], [f32; 4])>,
        >,
        extruded_buckets: Option<&mut ExtrudedBucketScratch>,
        recycled_bufs: Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
        entity_batches: &mut Vec<LitEntityBatch>,
    ) {
        self.append_third_person_held_item_at_matrix_lit(
            || {
                if let Some(limbs) = precomputed_player_limbs
                    && matches!(holder, ThirdPersonHolder::Player)
                    && !is_baby
                {
                    limbs.held_item_layer_matrix(is_slim, anim.is_sneaking, is_riding)
                } else {
                    valkyria_models::held_item_3d::third_person_right_hand_transform_full(
                        holder, pos, anim, is_slim, is_baby, is_riding,
                    ) * glam::Mat4::from_rotation_x(-std::f32::consts::PI)
                }
            },
            held_st,
            variant,
            bl,
            sl,
            glint_override,
            tp_gpu_cache,
            extruded_buckets,
            recycled_bufs,
            entity_batches,
        );
    }

    /// Unified third-person held-item emitter used by Players, Humanoid Mobs, and ArmorStands:
    /// - Built-in 3D TileEntity items (Chests, Skulls, Banners) merge via `append_cached_opaque_lit_slice`.
    /// - All 2D extruded flat items (swords, bows, tools, gems, apples, etc.) take the 1-lookup
    ///   GPU-instanced `GpuExtrudedItemInstance` fast path with ZERO CPU vertex extrusion!
    /// - Remaining 3D block items reuse `recycled_bufs` and merge into matching `LitEntityBatch`es!
    #[allow(clippy::too_many_arguments)]
    pub(super) fn append_third_person_held_item_at_matrix_lit<F>(
        &self,
        compute_layer_held_mat: F,
        held_st: &ItemStack,
        variant: ThirdPersonItemVariant,
        bl: u8,
        sl: u8,
        glint_override: Option<bool>,
        mut tp_gpu_cache: Option<
            &mut valkyria_world::FastHashMap<(i16, i16, u8), (u32, bool, [f32; 4], [f32; 4])>,
        >,
        mut extruded_buckets: Option<&mut ExtrudedBucketScratch>,
        mut recycled_bufs: Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
        entity_batches: &mut Vec<LitEntityBatch>,
    ) where
        F: FnOnce() -> glam::Mat4,
    {
        if held_st.item_id <= 0 {
            return;
        }
        let has_glint = glint_override.unwrap_or_else(|| stack_has_glint(held_st));
        if let Some(te_kind) = builtin_tile_entity_for_item(held_st.item_id) {
            let layer_held_mat = compute_layer_held_mat();
            // Exact vanilla `stone.json` `display.thirdperson` (`translation [0, 1.5, -2.75]`,
            // `rotation [10, -45, 170]`, `scale [0.375, 0.375, 0.375]`) composed with `S(2) * ... * S(0.5)`.
            let block_local = glam::Mat4::from_scale(glam::Vec3::splat(2.0))
                * glam::Mat4::from_translation(glam::Vec3::new(
                    0.0,
                    1.5 * MODEL_SCALE,
                    -2.75 * MODEL_SCALE,
                ))
                * glam::Mat4::from_rotation_y((-45.0_f32).to_radians())
                * glam::Mat4::from_rotation_x(10.0_f32.to_radians())
                * glam::Mat4::from_rotation_z(170.0_f32.to_radians())
                * glam::Mat4::from_scale(glam::Vec3::splat(0.375 * 0.5));
            let (mut verts, mut indices) = recycled_bufs
                .as_deref_mut()
                .and_then(|pool| pool.pop())
                .unwrap_or_else(|| (Vec::with_capacity(72), Vec::with_capacity(108)));
            verts.clear();
            indices.clear();
            match te_kind {
                BuiltInTileEntity::Chest
                | BuiltInTileEntity::TrappedChest
                | BuiltInTileEntity::EnderChest => {
                    build_held_chest_mesh(layer_held_mat * block_local, &mut verts, &mut indices);
                }
                BuiltInTileEntity::Skull => {
                    build_held_skull_mesh(
                        layer_held_mat * block_local,
                        (held_st.damage.max(0) as u8).min(4),
                        &mut verts,
                        &mut indices,
                    );
                }
                BuiltInTileEntity::Banner => {
                    build_held_banner_mesh(
                        layer_held_mat * block_local,
                        [1.0, 1.0, 1.0, 1.0],
                        &mut verts,
                        &mut indices,
                    );
                }
            }
            if !verts.is_empty() && !indices.is_empty() {
                let tex = self.resolve_builtin_te_stack_texture(
                    te_kind,
                    Some(held_st),
                    held_st.damage,
                );
                append_cached_opaque_lit_slice(
                    entity_batches,
                    &mut recycled_bufs,
                    tex,
                    &verts,
                    &indices,
                    bl,
                    sl,
                    false,
                    has_glint,
                    None,
                );
            }
            if let Some(pool) = recycled_bufs.as_deref_mut()
                && pool.len() < 128
            {
                pool.push((verts, indices));
            }
            return;
        }

        // Fast 1-lookup path for GPU-instanced third-person extruded 2D items (swords, bows, tools,
        // apples, etc. — 120-player PvP & 544-entity ArmorStand hubs hit this 100% with ZERO
        // `ThirdPersonHeldItem` struct copies and ZERO double-hashing!).
        let tp_can_fast_cache = !matches!(held_st.item_id, 298..=301 | 373 | 401 | 402)
            || held_st.nbt.is_none();
        if let Some(buckets) = extruded_buckets.as_deref_mut()
            && tp_can_fast_cache
            && valkyria_models::held_item_3d::third_person_extruded_atlas_kind(held_st.item_id)
                .is_some()
        {
            let var_tag: u8 = match variant {
                ThirdPersonItemVariant::Default => 0,
                ThirdPersonItemVariant::BowPulling(0) => 1,
                ThirdPersonItemVariant::BowPulling(1) => 2,
                ThirdPersonItemVariant::BowPulling(_) => 3,
                ThirdPersonItemVariant::FishingRodCast => 4,
            };
            let fast_key = (held_st.item_id, held_st.damage, var_tag);
            let cached_opt = if let Some(ref cache) = tp_gpu_cache {
                cache.get(&fast_key).copied()
            } else {
                self.caches.tp_extruded_gpu.borrow().get(&fast_key).copied()
            };
            if let Some((mesh_id, is_block, base_color, overlay_color)) = cached_opt {
                let layer_held_mat = compute_layer_held_mat();
                let full_mat = layer_held_mat
                    * valkyria_models::held_item_3d::third_person_flat_item_local_matrix(
                        held_st.item_id,
                    );
                buckets.push_instance(
                    (mesh_id, is_block, has_glint),
                    GpuExtrudedItemInstance::from_transform(
                        full_mat,
                        base_color,
                        overlay_color,
                        bl,
                        sl,
                    ),
                );
                return;
            }
        }
        // Ultra-fast GPU-instanced path for held 3D blocks (`is_block_item`: Stone, Grass, Pumpkin,
        // Planks, Anvil, Slabs, etc.) using `var_tag = 5` in `tp_gpu_cache`: ZERO CPU vertices!
        if let Some(buckets) = extruded_buckets.as_deref_mut()
            && tp_can_fast_cache
            && valkyria_models::held_item_3d::is_block_item(held_st.item_id)
        {
            let fast_key = (held_st.item_id, held_st.damage, 5u8);
            let cached_opt = if let Some(ref cache) = tp_gpu_cache {
                cache.get(&fast_key).copied()
            } else {
                self.caches.tp_extruded_gpu.borrow().get(&fast_key).copied()
            };
            if let Some((mesh_id, is_block, base_color, overlay_color)) = cached_opt {
                let full_mat = compute_layer_held_mat()
                    * valkyria_models::held_item_3d::CachedExtrudedSpriteMesh::third_person_held_block_local_matrix();
                buckets.push_instance(
                    (mesh_id, is_block, has_glint),
                    GpuExtrudedItemInstance::from_transform(
                        full_mat,
                        base_color,
                        overlay_color,
                        bl,
                        sl,
                    ),
                );
                return;
            }
        }

        let mut tp_item = self.build_third_person_item_spec(held_st);
        match variant {
            ThirdPersonItemVariant::BowPulling(stage) if held_st.item_id == 261 => {
                let bow_name = match stage {
                    2 => "bow_pulling_2",
                    1 => "bow_pulling_1",
                    _ => "bow_pulling_0",
                };
                let tile = self.item_atlas.get(bow_name);
                tp_item.item_uv = [tile.u0, tile.v0, tile.u1, tile.v1];
            }
            ThirdPersonItemVariant::FishingRodCast if held_st.item_id == 346 => {
                let tile = self.item_atlas.get("fishing_rod_cast");
                tp_item.item_uv = [tile.u0, tile.v0, tile.u1, tile.v1];
            }
            _ => {}
        }
        // Fast path for flat extruded 2D held items (swords, compasses, tools, potions, flat blocks):
        // reuse the pre-cached pixel-tight local mesh (`~80–120` verts instead of `264–528` slices!)
        // and transform directly with 3 pre-computed cofactor normals once per item.
        if let Some(kind) =
            valkyria_models::held_item_3d::third_person_extruded_atlas_kind(tp_item.item_id)
        {
            let is_block = kind == HeldItemTextureKind::BlockAtlas;
            let sprite_uv = if is_block && tp_item.block_uvs.north != [0.0, 0.0, 1.0, 1.0] {
                tp_item.block_uvs.north
            } else {
                tp_item.item_uv
            };
            let base_tint = if is_block {
                tp_item.top_face_tint.unwrap_or(tp_item.tint)
            } else {
                tp_item.tint
            };
            let base_color = [
                base_tint[0] * tp_item.tint_rgb[0],
                base_tint[1] * tp_item.tint_rgb[1],
                base_tint[2] * tp_item.tint_rgb[2],
                base_tint[3],
            ];
            let overlay_color = [
                base_tint[0] * tp_item.overlay_tint_rgb[0],
                base_tint[1] * tp_item.overlay_tint_rgb[1],
                base_tint[2] * tp_item.overlay_tint_rgb[2],
                base_tint[3],
            ];
            let key = (
                is_block,
                [
                    sprite_uv[0].to_bits(),
                    sprite_uv[1].to_bits(),
                    sprite_uv[2].to_bits(),
                    sprite_uv[3].to_bits(),
                ],
                tp_item.overlay_uv.map(|ov| {
                    [
                        ov[0].to_bits(),
                        ov[1].to_bits(),
                        ov[2].to_bits(),
                        ov[3].to_bits(),
                    ]
                }),
            );
            let layer_held_mat = compute_layer_held_mat();
            let full_mat = layer_held_mat
                * valkyria_models::held_item_3d::third_person_flat_item_local_matrix(
                    tp_item.item_id,
                );
            let mut cache = self.caches.extruded_items.borrow_mut();
            let mesh_id = cache.get_or_insert_id(key, || {
                let atlas = if is_block {
                    &self.block_atlas
                } else {
                    &self.item_atlas
                };
                valkyria_models::held_item_3d::CachedExtrudedSpriteMesh::build_from_rgba(
                    atlas.rgba.as_slice(),
                    atlas.width as usize,
                    atlas.height as usize,
                    sprite_uv,
                    tp_item.overlay_uv,
                )
            });
            if let Some(buckets) = extruded_buckets {
                if tp_can_fast_cache {
                    let var_tag: u8 = match variant {
                        ThirdPersonItemVariant::Default => 0,
                        ThirdPersonItemVariant::BowPulling(0) => 1,
                        ThirdPersonItemVariant::BowPulling(1) => 2,
                        ThirdPersonItemVariant::BowPulling(_) => 3,
                        ThirdPersonItemVariant::FishingRodCast => 4,
                    };
                    if let Some(fast_cache) = tp_gpu_cache.as_deref_mut() {
                        if fast_cache.len() >= 1024 {
                            fast_cache.clear();
                        }
                        fast_cache.insert(
                            (held_st.item_id, held_st.damage, var_tag),
                            (mesh_id, is_block, base_color, overlay_color),
                        );
                    } else {
                        let mut fast_cache = self.caches.tp_extruded_gpu.borrow_mut();
                        if fast_cache.len() >= 1024 {
                            fast_cache.clear();
                        }
                        fast_cache.insert(
                            (held_st.item_id, held_st.damage, var_tag),
                            (mesh_id, is_block, base_color, overlay_color),
                        );
                    }
                }
                buckets.push_instance(
                    (mesh_id, is_block, has_glint),
                    GpuExtrudedItemInstance::from_transform(
                        full_mat,
                        base_color,
                        overlay_color,
                        bl,
                        sl,
                    ),
                );
                return;
            }
            let mesh = &cache.cpu_meshes[mesh_id as usize];
            let tex = if is_block {
                EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas)
            } else {
                EntityBatchTexture::Extra(ExtraEntityTexture::ItemAtlas)
            };
            if let Some(dst) = entity_batches.iter_mut().rev().take(24).find(|b| {
                !b.translucent
                    && !b.additive
                    && b.texture == tex
                    && b.block_light == bl
                    && b.sky_light == sl
                    && !b.fullbright
                    && !b.no_fog
                    && !b.unshaded
                    && b.overlay_color == [0.0; 4]
                    && b.enchanted == has_glint
                    && !b.cull_backface
                    && b.destroy_stage.is_none()
            }) {
                mesh.append_transformed(
                    full_mat,
                    base_color,
                    overlay_color,
                    &mut dst.verts,
                    &mut dst.indices,
                );
                return;
            }
            let (mut verts, mut indices) = recycled_bufs
                .as_deref_mut()
                .and_then(|pool| pool.pop())
                .unwrap_or_else(|| {
                    (
                        Vec::with_capacity(mesh.verts.len()),
                        Vec::with_capacity(mesh.indices.len()),
                    )
                });
            verts.clear();
            indices.clear();
            mesh.append_transformed(full_mat, base_color, overlay_color, &mut verts, &mut indices);
            if !verts.is_empty() && !indices.is_empty() {
                entity_batches.push(LitEntityBatch::opaque(tex, verts, indices, bl, sl).with_enchanted(has_glint));
            } else if let Some(pool) = recycled_bufs.as_deref_mut()
                && pool.len() < 128
            {
                pool.push((verts, indices));
            }
            return;
        }
        let layer_held_mat = compute_layer_held_mat();
        // GPU-instanced cache miss path for held 3D blocks (populates `tp_gpu_cache` with `var_tag = 5`
        // so all subsequent frames emit a single 96-byte GPU instance with zero CPU vertex builds!).
        if let Some(buckets) = extruded_buckets
            && valkyria_models::held_item_3d::is_block_item(tp_item.item_id)
        {
            let block_state = ((tp_item.item_id as u16) << 4) | ((held_st.damage as u16) & 0x0F);
            let mesh_id = self
                .caches.extruded_items
                .borrow_mut()
                .get_or_insert_held_block(block_state, tp_item.item_id, &tp_item.block_uvs);
            let base_color = [
                tp_item.tint[0] * tp_item.tint_rgb[0],
                tp_item.tint[1] * tp_item.tint_rgb[1],
                tp_item.tint[2] * tp_item.tint_rgb[2],
                tp_item.tint[3],
            ];
            let top_tint = tp_item.top_face_tint.unwrap_or(tp_item.tint);
            let overlay_color = [
                top_tint[0] * tp_item.tint_rgb[0],
                top_tint[1] * tp_item.tint_rgb[1],
                top_tint[2] * tp_item.tint_rgb[2],
                top_tint[3],
            ];
            if tp_can_fast_cache {
                let fast_key = (held_st.item_id, held_st.damage, 5u8);
                if let Some(fast_cache) = tp_gpu_cache.as_deref_mut() {
                    if fast_cache.len() >= 1024 {
                        fast_cache.clear();
                    }
                    fast_cache.insert(fast_key, (mesh_id, true, base_color, overlay_color));
                } else {
                    let mut fast_cache = self.caches.tp_extruded_gpu.borrow_mut();
                    if fast_cache.len() >= 1024 {
                        fast_cache.clear();
                    }
                    fast_cache.insert(fast_key, (mesh_id, true, base_color, overlay_color));
                }
            }
            let full_mat = layer_held_mat
                * valkyria_models::held_item_3d::CachedExtrudedSpriteMesh::third_person_held_block_local_matrix();
            buckets.push_instance(
                (mesh_id, true, has_glint),
                GpuExtrudedItemInstance::from_transform(
                    full_mat,
                    base_color,
                    overlay_color,
                    bl,
                    sl,
                ),
            );
            return;
        }
        // Zero-copy direct append into an existing matching opaque batch for 3D held blocks
        // (eliminates temp Vec pop/copy/push across 40+ held-block ArmorStands in hub lobbies!).
        let expected_tex = if (1..=255).contains(&tp_item.item_id)
            && !item_uses_item_atlas(tp_item.item_id)
        {
            EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas)
        } else {
            EntityBatchTexture::Extra(ExtraEntityTexture::ItemAtlas)
        };
        if let Some(dst) = entity_batches.iter_mut().rev().take(24).find(|b| {
            !b.translucent
                && !b.additive
                && b.texture == expected_tex
                && b.block_light == bl
                && b.sky_light == sl
                && !b.fullbright
                && !b.no_fog
                && !b.unshaded
                && b.overlay_color == [0.0; 4]
                && b.enchanted == has_glint
                && !b.cull_backface
                && b.destroy_stage.is_none()
        }) {
            let v_before = dst.verts.len();
            let i_before = dst.indices.len();
            if let Some(kind) = valkyria_models::held_item_3d::append_third_person_held_item_at_matrix(
                layer_held_mat,
                &tp_item,
                &mut dst.verts,
                &mut dst.indices,
            ) {
                let actual_tex = match kind {
                    HeldItemTextureKind::BlockAtlas => {
                        EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas)
                    }
                    HeldItemTextureKind::ItemAtlas | HeldItemTextureKind::SteveArm => {
                        EntityBatchTexture::Extra(ExtraEntityTexture::ItemAtlas)
                    }
                };
                if actual_tex == expected_tex {
                    return;
                }
                // Rare mismatch (e.g. special item routed to other atlas): split cleanly into its own batch
                let verts: Vec<EntityVertex> = dst.verts.drain(v_before..).collect();
                let base_v = v_before as u32;
                let indices: Vec<u32> = dst.indices.drain(i_before..).map(|idx| idx - base_v).collect();
                if !verts.is_empty() && !indices.is_empty() {
                    append_cached_opaque_lit_slice(
                        entity_batches,
                        &mut recycled_bufs,
                        actual_tex,
                        &verts,
                        &indices,
                        bl,
                        sl,
                        false,
                        has_glint,
                        None,
                    );
                }
            }
            return;
        }
        let (mut verts, mut indices) = recycled_bufs
            .as_deref_mut()
            .and_then(|pool| pool.pop())
            .unwrap_or_else(|| (Vec::with_capacity(24), Vec::with_capacity(36)));
        verts.clear();
        indices.clear();
        if let Some(kind) = valkyria_models::held_item_3d::append_third_person_held_item_at_matrix(
            layer_held_mat,
            &tp_item,
            &mut verts,
            &mut indices,
        ) && !verts.is_empty()
            && !indices.is_empty()
        {
            let tex = match kind {
                HeldItemTextureKind::BlockAtlas => {
                    EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas)
                }
                HeldItemTextureKind::ItemAtlas | HeldItemTextureKind::SteveArm => {
                    EntityBatchTexture::Extra(ExtraEntityTexture::ItemAtlas)
                }
            };
            append_cached_opaque_lit_slice(
                entity_batches,
                &mut recycled_bufs,
                tex,
                &verts,
                &indices,
                bl,
                sl,
                false,
                has_glint,
                None,
            );
        }
        if let Some(pool) = recycled_bufs.as_deref_mut()
            && pool.len() < 128
        {
            pool.push((verts, indices));
        }
    }

    /// Fast GPU-instanced dropped item emitter (3D blocks + flat 2D extruded items).
    /// Returns `true` if handled entirely on GPU, or `false` if CPU fallback is needed.
    /// When `gpu_anim == true` and `motion.is_none()`, emits tick-constant GPU-animated instances
    /// that evaluate exact bob & Y rotation in the vertex shader from `partial_ticks`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn try_append_dropped_item_gpu(
        &self,
        p: [f32; 3],
        stack_opt: Option<&ItemStack>,
        fast_item: Option<(i16, u8, i16, bool)>,
        age_ticks: f32,
        partial_ticks: f32,
        hover_start: f32,
        motion: Option<valkyria_models::item_entities::DropMotion>,
        gpu_anim: bool,
        bl: u8,
        sl: u8,
        precomputed_glint: Option<bool>,
        dropped_block_uvs: &mut Vec<GpuDroppedBlockUvSet>,
        dropped_blocks: &mut Vec<GpuDroppedBlockInstance>,
        dropped_block_glint: &mut Vec<GpuDroppedBlockInstance>,
        dropped_uv_fast: &mut [(u16, (u16, u32, u32)); 64],
        dropped_uv_map: &mut valkyria_world::FastHashMap<u16, (u16, u32, u32)>,
        dropped_flat_fast: &mut [((i16, i16), (u32, bool, [f32; 4], [f32; 4])); 64],
        dropped_flat_gpu_cache: &mut valkyria_world::FastHashMap<
            (i16, i16),
            (u32, bool, [f32; 4], [f32; 4]),
        >,
        extruded_buckets: Option<&mut ExtrudedBucketScratch>,
    ) -> bool {
        let (item_id, stack_size, dmg, has_glint) = if let Some((id, cnt, d, g)) = fast_item {
            (id, cnt, d, g)
        } else {
            let (id, cnt, d) = stack_opt
                .map(|st| (st.item_id, st.count.max(1), st.damage))
                .unwrap_or((1, 1, 0));
            let g = precomputed_glint
                .unwrap_or_else(|| stack_opt.is_some_and(stack_has_glint));
            (id, cnt, d, g)
        };

        // Ultra-fast single-draw GPU-instanced path for all single-cuboid 3D blocks (95%+ of blocks:
        // stone, grass, dirt, cobble, planks, sand, gravel, logs, leaves, wool, slabs, carpets, etc.)!
        // Emits compact 32-byte instances with 2-cycle L1 direct-mapped cache hit, ZERO RefCell borrows,
        // ZERO Mat4s — 100% GPU-instanced on BOTH Vanilla VkFast AND OptiFine/Iris Shaderpacks!
        if GpuDroppedBlockInstance::supports_item_id(item_id) {
            let block_state = ((item_id as u16) << 4) | ((dmg as u16) & 0x0F);
            let fslot = ((block_state ^ (block_state >> 6)) & 63) as usize;
            let (uv_idx, side_rgba8, top_rgba8) = if dropped_uv_fast[fslot].0 == block_state {
                dropped_uv_fast[fslot].1
            } else {
                let packed = if let Some(&cached) = dropped_uv_map.get(&block_state) {
                    cached
                } else {
                    let (uv_set, side_tint, top_tint) = {
                        let mut cache = self.caches.dropped_block_uvs.borrow_mut();
                        *cache.entry(block_state).or_insert_with(|| {
                            let (uvs, tint_top, tint_side) = self.item_block_face_uvs(block_state);
                            (
                                GpuDroppedBlockUvSet::from_block_item(item_id, &uvs),
                                tint_side,
                                tint_top,
                            )
                        })
                    };
                    let idx = dropped_block_uvs.len().min(u16::MAX as usize) as u16;
                    if (idx as usize) == dropped_block_uvs.len() {
                        dropped_block_uvs.push(uv_set);
                    }
                    let packed = (
                        idx,
                        valkyria_models::pack_rgba8_unorm(side_tint),
                        valkyria_models::pack_rgba8_unorm(top_tint),
                    );
                    dropped_uv_map.insert(block_state, packed);
                    packed
                };
                dropped_uv_fast[fslot] = (block_state, packed);
                packed
            };
            let dst = if has_glint {
                dropped_block_glint
            } else {
                dropped_blocks
            };
            if gpu_anim && motion.is_none() {
                GpuDroppedBlockInstance::append_dropped_stack_gpu_anim(
                    p,
                    age_ticks,
                    hover_start,
                    stack_size,
                    uv_idx,
                    side_rgba8,
                    top_rgba8,
                    bl,
                    sl,
                    dst,
                );
            } else {
                let first = dst.len();
                GpuDroppedBlockInstance::append_dropped_stack_packed(
                    p,
                    age_ticks,
                    partial_ticks,
                    hover_start,
                    stack_size,
                    uv_idx,
                    side_rgba8,
                    top_rgba8,
                    bl,
                    sl,
                    dst,
                );
                if let Some(pose) = motion {
                    pose.pose_blocks(p, &mut dst[first..]);
                }
            }
            return true;
        }

        // Ultra-fast GPU-instanced path for all flat 2D dropped items (swords, tools, gems, food,
        // flowers, torches, etc.): 1 single HashMap lookup & ZERO RefCell borrows on hit!
        if let Some(buckets) = extruded_buckets
            && builtin_tile_entity_for_item(item_id).is_none()
            && !valkyria_models::held_item_3d::is_block_item(item_id)
            && let Some(kind) =
                valkyria_models::held_item_3d::third_person_extruded_atlas_kind(item_id)
        {
            let append_flat = |base_color, ov_color, dst: &mut Vec<GpuExtrudedItemInstance>| {
                if let Some(pose) = motion {
                    pose.append_flat(p, stack_size, base_color, ov_color, [bl, sl], dst);
                } else if gpu_anim {
                    GpuExtrudedItemInstance::append_dropped_flat_stack_gpu_anim(
                        p, age_ticks, hover_start, stack_size, base_color, ov_color, bl, sl, dst,
                    );
                } else {
                    GpuExtrudedItemInstance::append_dropped_flat_stack(
                        p, age_ticks, partial_ticks, hover_start, stack_size, base_color, ov_color, bl, sl, dst,
                    );
                }
            };
            let can_cache_visual = stack_opt
                .and_then(|st| st.nbt.as_ref())
                .is_none()
                || !matches!(item_id, 298..=301 | 373 | 401 | 402);
            if can_cache_visual {
                let fk = (item_id, dmg);
                let fslot = (((item_id as u32) ^ ((dmg as u32).wrapping_mul(31))) & 63) as usize;
                let cached_flat = if dropped_flat_fast[fslot].0 == fk {
                    Some(dropped_flat_fast[fslot].1)
                } else if let Some(&entry) = dropped_flat_gpu_cache.get(&fk) {
                    dropped_flat_fast[fslot] = (fk, entry);
                    Some(entry)
                } else {
                    None
                };
                if let Some((mesh_id, is_block, base_color, ov_color)) = cached_flat {
                    let dst = buckets.bucket_vec_mut((mesh_id, is_block, has_glint));
                    append_flat(base_color, ov_color, dst);
                    return true;
                }
            }
            let is_block = kind == HeldItemTextureKind::BlockAtlas;
            let (sprite_uv, base_color, ov_uv, ov_color) =
                if (1..=255).contains(&item_id) && !item_uses_item_atlas(item_id) {
                    let block_state = ((item_id as u16) << 4) | ((dmg as u16) & 0x0F);
                    let (uvs, tint_top, tint_side) = self.item_block_face_uvs(block_state);
                    let su = if uvs.north != [0.0, 0.0, 1.0, 1.0] {
                        uvs.north
                    } else if uvs.top != [0.0, 0.0, 1.0, 1.0] {
                        uvs.top
                    } else {
                        [0.0, 0.0, 1.0, 1.0]
                    };
                    let bc = if is_block { tint_top } else { tint_side };
                    (su, bc, None, [1.0; 4])
                } else if can_cache_visual {
                    let mut cache = self.caches.dropped_item_visuals.borrow_mut();
                    *cache.entry((item_id, dmg)).or_insert_with(|| {
                        let fallback_st = ItemStack {
                            item_id,
                            count: 1,
                            damage: dmg,
                            nbt: None,
                        };
                        let (_, u, c, ov_u, ov_c) = resolve_item_visual_uv(
                            &fallback_st,
                            &self.block_atlas,
                            &self.item_atlas,
                            None,
                        );
                        (u, c, ov_u, ov_c)
                    })
                } else {
                    let fallback_st = ItemStack {
                        item_id,
                        count: stack_size,
                        damage: dmg,
                        nbt: None,
                    };
                    let st_ref = stack_opt.unwrap_or(&fallback_st);
                    let (_, u, c, ov_u, ov_c) = resolve_item_visual_uv(
                        st_ref,
                        &self.block_atlas,
                        &self.item_atlas,
                        None,
                    );
                    (u, c, ov_u, ov_c)
                };
            let ov_uv = if is_block { None } else { ov_uv };
            let key = (
                is_block,
                [
                    sprite_uv[0].to_bits(),
                    sprite_uv[1].to_bits(),
                    sprite_uv[2].to_bits(),
                    sprite_uv[3].to_bits(),
                ],
                ov_uv.map(|ov| {
                    [
                        ov[0].to_bits(),
                        ov[1].to_bits(),
                        ov[2].to_bits(),
                        ov[3].to_bits(),
                    ]
                }),
            );
            let mesh_id = self.caches.extruded_items.borrow_mut().get_or_insert_id(key, || {
                let atlas = if is_block {
                    &self.block_atlas
                } else {
                    &self.item_atlas
                };
                valkyria_models::held_item_3d::CachedExtrudedSpriteMesh::build_from_rgba(
                    atlas.rgba.as_slice(),
                    atlas.width as usize,
                    atlas.height as usize,
                    sprite_uv,
                    ov_uv,
                )
            });
            if can_cache_visual {
                if dropped_flat_gpu_cache.len() >= 1024 {
                    dropped_flat_gpu_cache.clear();
                }
                dropped_flat_gpu_cache.insert((item_id, dmg), (mesh_id, is_block, base_color, ov_color));
            }
            let dst = buckets.bucket_vec_mut((mesh_id, is_block, has_glint));
            append_flat(base_color, ov_color, dst);
            return true;
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn append_dropped_item_lit(
        &self,
        p: [f32; 3],
        stack_opt: Option<&ItemStack>,
        fast_item: Option<(i16, u8, i16, bool)>,
        age_ticks: f32,
        partial_ticks: f32,
        hover_start: f32,
        motion: Option<valkyria_models::item_entities::DropMotion>,
        bl: u8,
        sl: u8,
        precomputed_glint: Option<bool>,
        gpu_boxes: Option<&mut GpuEntityBoxOut<'_>>,
        dropped_uv_fast: &mut [(u16, (u16, u32, u32)); 64],
        dropped_uv_map: &mut valkyria_world::FastHashMap<u16, (u16, u32, u32)>,
        dropped_flat_fast: &mut [((i16, i16), (u32, bool, [f32; 4], [f32; 4])); 64],
        dropped_flat_gpu_cache: &mut valkyria_world::FastHashMap<
            (i16, i16),
            (u32, bool, [f32; 4], [f32; 4]),
        >,
        extruded_buckets: Option<&mut ExtrudedBucketScratch>,
        recycled_bufs: &mut Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
        entity_batches: &mut Vec<LitEntityBatch>,
    ) {
        if let Some(gb) = gpu_boxes
            && self.try_append_dropped_item_gpu(
                p,
                stack_opt,
                fast_item,
                age_ticks,
                partial_ticks,
                hover_start,
                motion,
                false,
                bl,
                sl,
                precomputed_glint,
                gb.dropped_block_uvs,
                gb.dropped_blocks,
                gb.dropped_block_glint,
                dropped_uv_fast,
                dropped_uv_map,
                dropped_flat_fast,
                dropped_flat_gpu_cache,
                extruded_buckets,
            )
        {
            return;
        }
        let (item_id, stack_size, dmg, has_glint) = if let Some((id, cnt, d, g)) = fast_item {
            (id, cnt, d, g)
        } else {
            let (id, cnt, d) = stack_opt
                .map(|st| (st.item_id, st.count.max(1), st.damage))
                .unwrap_or((1, 1, 0));
            let g = precomputed_glint
                .unwrap_or_else(|| stack_opt.is_some_and(stack_has_glint));
            (id, cnt, d, g)
        };

        let mut dropped = DroppedItemState {
            item_id,
            stack_size,
            age: age_ticks,
            partial_ticks,
            hover_start,
            motion,
            ..DroppedItemState::default()
        };
        let (mut v, mut i) = recycled_bufs
            .as_deref_mut()
            .and_then(Vec::pop)
            .unwrap_or_else(|| (Vec::new(), Vec::new()));
        v.clear();
        i.clear();
        if builtin_tile_entity_for_item(item_id).is_some() {
            if let Some(te_kind) = build_dropped_builtin_tile_entity_mesh(
                p,
                &dropped,
                dmg.max(0) as u8,
                &mut v,
                &mut i,
            ) && !v.is_empty()
            {
                entity_batches.push(
                    LitEntityBatch::opaque(
                        self.resolve_builtin_te_stack_texture(te_kind, stack_opt, dmg),
                        v,
                        i,
                        bl,
                        sl,
                    )
                    .with_enchanted(has_glint),
                );
            } else if let Some(pool) = recycled_bufs.as_deref_mut() {
                pool.push((v, i));
            }
            return;
        }
        if (1..=255).contains(&item_id) && !item_uses_item_atlas(item_id) {
            let block_state = ((item_id as u16) << 4) | ((dmg as u16) & 0x0F);
            let (uvs, tint_top, tint_side) = self.item_block_face_uvs(block_state);
            dropped.block_uvs = uvs;
            dropped.tint = tint_side;
            dropped.top_face_tint = Some(tint_top);
        } else {
            let can_cache_visual = stack_opt
                .and_then(|st| st.nbt.as_ref())
                .is_none()
                || !matches!(item_id, 298..=301 | 373 | 401 | 402);
            let (uv, color, overlay_uv, overlay_color) = if can_cache_visual {
                let mut cache = self.caches.dropped_item_visuals.borrow_mut();
                *cache.entry((item_id, dmg)).or_insert_with(|| {
                    let fallback_st = ItemStack {
                        item_id,
                        count: 1,
                        damage: dmg,
                        nbt: None,
                    };
                    let (_, u, c, ov_u, ov_c) = resolve_item_visual_uv(
                        &fallback_st,
                        &self.block_atlas,
                        &self.item_atlas,
                        None,
                    );
                    (u, c, ov_u, ov_c)
                })
            } else {
                let fallback_st = ItemStack {
                    item_id,
                    count: stack_size,
                    damage: dmg,
                    nbt: None,
                };
                let st_ref = stack_opt.unwrap_or(&fallback_st);
                let (_, u, c, ov_u, ov_c) =
                    resolve_item_visual_uv(st_ref, &self.block_atlas, &self.item_atlas, None);
                (u, c, ov_u, ov_c)
            };
            dropped.item_uv = uv;
            dropped.tint = color;
            dropped.overlay_uv = overlay_uv;
            dropped.overlay_tint = overlay_color;
        }
        let kind_opt = if let Some(kind) =
            valkyria_models::held_item_3d::third_person_extruded_atlas_kind(item_id)
        {
            let is_block = kind == HeldItemTextureKind::BlockAtlas;
            let sprite_uv = if is_block {
                if dropped.block_uvs.north != [0.0, 0.0, 1.0, 1.0] {
                    dropped.block_uvs.north
                } else if dropped.block_uvs.top != [0.0, 0.0, 1.0, 1.0] {
                    dropped.block_uvs.top
                } else {
                    dropped.item_uv
                }
            } else {
                dropped.item_uv
            };
            let ov_uv = if is_block { None } else { dropped.overlay_uv };
            let key = (
                is_block,
                [
                    sprite_uv[0].to_bits(),
                    sprite_uv[1].to_bits(),
                    sprite_uv[2].to_bits(),
                    sprite_uv[3].to_bits(),
                ],
                ov_uv.map(|ov| [ov[0].to_bits(), ov[1].to_bits(), ov[2].to_bits(), ov[3].to_bits()]),
            );
            let mut cache = self.caches.extruded_items.borrow_mut();
            let mesh_id = cache.get_or_insert_id(key, || {
                let atlas = if is_block {
                    &self.block_atlas
                } else {
                    &self.item_atlas
                };
                valkyria_models::held_item_3d::CachedExtrudedSpriteMesh::build_from_rgba(
                    atlas.rgba.as_slice(),
                    atlas.width as usize,
                    atlas.height as usize,
                    sprite_uv,
                    ov_uv,
                )
            });
            let mesh = &cache.cpu_meshes[mesh_id as usize];
            valkyria_models::item_entities::build_dropped_item_entity_mesh_cached(
                p,
                &dropped,
                Some(mesh),
                &mut v,
                &mut i,
            )
        } else {
            build_dropped_item_entity_mesh_with_rgba(p, &dropped, None, &mut v, &mut i)
        };
        if let Some(kind) = kind_opt && !v.is_empty() {
            let tex = match kind {
                HeldItemTextureKind::BlockAtlas => {
                    EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas)
                }
                HeldItemTextureKind::ItemAtlas | HeldItemTextureKind::SteveArm => {
                    EntityBatchTexture::Extra(ExtraEntityTexture::ItemAtlas)
                }
            };
            entity_batches.push(LitEntityBatch::opaque(tex, v, i, bl, sl).with_enchanted(has_glint));
        } else if let Some(pool) = recycled_bufs.as_deref_mut() {
            pool.push((v, i));
        }
    }

    pub(super) fn request_skull_profile(&mut self, profile: Option<([u8; 16], Option<String>)>) {
        if let Some((uuid, url_opt)) = profile {
            if let Some(skin_url) = url_opt {
                self.skin_cache
                    .request_from_url_with_model(uuid, skin_url, None, false);
            } else {
                self.skin_cache.request_skin(uuid);
            }
        }
    }

    /// Cached zero-allocation skull texture resolver (hashes `owner_textures_b64` so render
    /// frames never base64-decode or JSON-parse Mojang texture properties!).
    pub(super) fn resolve_skull_te_texture_cached(
        &self,
        skull_type: u8,
        owner_id: Option<&str>,
        owner_textures_b64: Option<&str>,
    ) -> EntityBatchTexture {
        if skull_type != 3 {
            return self.resolve_skull_profile_texture(skull_type, None);
        }
        let uuid = if let Some(b64) = owner_textures_b64 {
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            for &b in b64.as_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
            }
            let cached = { self.caches.skull_b64_uuid.borrow().get(&h).copied() };
            let decoded = match cached {
                Some(u) => u,
                None => {
                    let parsed = parse_textures_property_base64(b64)
                        .and_then(|(skin_url, _, _)| skin_url.map(|u| deterministic_url_uuid(&u)));
                    let mut map = self.caches.skull_b64_uuid.borrow_mut();
                    if map.len() > 2048 {
                        map.clear();
                    }
                    map.insert(h, parsed);
                    parsed
                }
            };
            decoded.or_else(|| owner_id.and_then(parse_uuid_str))
        } else {
            owner_id.and_then(parse_uuid_str)
        };
        self.resolve_skull_profile_texture(3, uuid.map(|u| (u, None)))
    }

    pub(super) fn resolve_skull_nbt_texture_cached(
        &self,
        skull_type: u8,
        nbt: Option<&NbtCompound>,
    ) -> EntityBatchTexture {
        if skull_type != 3 {
            return self.resolve_skull_profile_texture(skull_type, None);
        }
        let Some(root) = nbt else {
            return EntityBatchTexture::Extra(ExtraEntityTexture::SkullPlayer);
        };
        let Some(owner) = root
            .get_compound("SkullOwner")
            .or_else(|| root.get_compound("Owner"))
        else {
            return EntityBatchTexture::Extra(ExtraEntityTexture::SkullPlayer);
        };
        let owner_id = owner.get_string("Id");
        let mut textures_b64: Option<&str> = None;
        if let Some(props) = owner.get_compound("Properties")
            && let Some(list) = props.get_list("textures")
        {
            for tag in list {
                if let NbtTag::Compound(entry) = tag
                    && let Some(val) = entry.get_string("Value")
                    && !val.trim().is_empty()
                {
                    textures_b64 = Some(val);
                    break;
                }
            }
        }
        self.resolve_skull_te_texture_cached(3, owner_id, textures_b64)
    }

    pub(super) fn resolve_skull_profile_texture(
        &self,
        skull_type: u8,
        profile: Option<([u8; 16], Option<String>)>,
    ) -> EntityBatchTexture {
        match skull_type {
            0 => EntityBatchTexture::Mob(MobTextureKey::Skeleton),
            1 => EntityBatchTexture::Extra(ExtraEntityTexture::WitherSkeleton),
            2 => EntityBatchTexture::Mob(MobTextureKey::Zombie),
            4 => EntityBatchTexture::Mob(MobTextureKey::Creeper),
            _ => {
                if let Some((uuid, _)) = profile {
                    let key = skin_key_from_uuid(uuid);
                    if self.skin_cache.get(uuid).is_some() && self.uploaded_skin_keys.contains(&key) {
                        return EntityBatchTexture::CachedPlayerSkin(key);
                    }
                    if is_slim_skin(uuid) {
                        return EntityBatchTexture::Extra(ExtraEntityTexture::Alex);
                    }
                }
                EntityBatchTexture::Extra(ExtraEntityTexture::SkullPlayer)
            }
        }
    }

    pub(super) fn build_third_person_item_spec(&self, held_st: &ItemStack) -> ThirdPersonHeldItem {
        // Leather armor (`298..=301`) and banners/skulls can carry per-stack NBT tint; everything
        // else (swords, bows, tools, potions, blocks, golden apples, fishing rods) depends purely
        // on `(item_id, damage)` and hits our O(1) FxHash cache!
        let can_cache = !(298..=301).contains(&held_st.item_id) || held_st.nbt.is_none();
        if can_cache {
            let key = (held_st.item_id, held_st.damage);
            if let Some(&cached) = self.caches.third_person_item_visuals.borrow().get(&key) {
                return cached;
            }
        }
        let mut tp_item = ThirdPersonHeldItem {
            item_id: held_st.item_id,
            ..ThirdPersonHeldItem::default()
        };
        if (1..=255).contains(&held_st.item_id) && !item_uses_item_atlas(held_st.item_id) {
            let block_state = ((held_st.item_id as u16) << 4) | ((held_st.damage as u16) & 0x0F);
            let (uvs, tint_top, tint_side) = self.item_block_face_uvs(block_state);
            tp_item.block_uvs = uvs;
            tp_item.tint = tint_side;
            tp_item.top_face_tint = Some(tint_top);
        } else {
            let (_, uv, color, overlay_uv, overlay_color) =
                resolve_item_visual_uv(held_st, &self.block_atlas, &self.item_atlas, None);
            tp_item.item_uv = uv;
            tp_item.tint_rgb = [color[0], color[1], color[2]];
            tp_item.overlay_uv = overlay_uv;
            tp_item.overlay_tint_rgb = [overlay_color[0], overlay_color[1], overlay_color[2]];
        }
        if can_cache {
            let mut cache = self.caches.third_person_item_visuals.borrow_mut();
            if cache.len() >= 1024 {
                cache.clear();
            }
            cache.insert((held_st.item_id, held_st.damage), tp_item);
        }
        tp_item
    }

    /// Builds a worn custom head block (`1..=255`, e.g. Pumpkin `86`) or mob/player skull
    /// (`397:0..=4`) mesh matching vanilla 1.8.9 `LayerCustomHead.java:30-86` +
    /// `TileEntitySkullRenderer.java:50-115` (including wearer scale, villager head offset,
    /// baby mob `0.7×` transform, death tip-over, and `ModelHumanoidHead` `(32, 0)` hat layer!).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_worn_head_item_mesh_ex(
        &self,
        pos: [f32; 3],
        anim: &PlayerAnimState,
        helm: &ItemStack,
        render_scale: f32,
        is_villager: bool,
        is_baby: bool,
        death_time: f32,
    ) -> Option<(ExtraEntityTexture, Vec<EntityVertex>, Vec<u32>)> {
        if (1..=255).contains(&helm.item_id) {
            let block_state = ((helm.item_id as u16) << 4) | ((helm.damage as u16) & 0x0F);
            let (face_uvs, _, _) = self.item_block_face_uvs(block_state);
            let mut hv = Vec::new();
            let mut hi = Vec::new();
            build_custom_head_mesh_ex(
                pos,
                anim,
                &face_uvs,
                render_scale,
                is_villager,
                is_baby,
                death_time,
                &mut hv,
                &mut hi,
            );
            if !hv.is_empty() && !hi.is_empty() {
                return Some((ExtraEntityTexture::BlockAtlas, hv, hi));
            }
            return None;
        }
        if helm.item_id == 397 {
            let skull_type = helm.damage.max(0) as u8;
            let tex = match skull_type {
                0 => ExtraEntityTexture::SkullSkeleton,
                1 => ExtraEntityTexture::SkullWitherSkeleton,
                2 => ExtraEntityTexture::SkullZombie,
                3 => ExtraEntityTexture::SkullPlayer,
                4 => ExtraEntityTexture::SkullCreeper,
                _ => ExtraEntityTexture::SkullSkeleton,
            };
            let mut sv = Vec::new();
            let mut si = Vec::new();
            build_worn_skull_mesh_ex(
                pos,
                anim,
                skull_type,
                render_scale,
                is_villager,
                is_baby,
                death_time,
                &mut sv,
                &mut si,
            );
            if !sv.is_empty() && !si.is_empty() {
                return Some((tex, sv, si));
            }
        }
        None
    }

    /// Appends a worn custom head block (`1..=255`, including Pumpkin `86`) or mob/player skull
    /// (`397:0..=4`, honoring `SkullOwner` NBT custom textures!) to `out` with explicit wearer
    /// scale, villager flag, baby flag, and death tip-over.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub(super) fn skull_batch_tex_to_box_layer(
        tex: EntityBatchTexture,
        skin_keys: &mut Vec<u64>,
        skin_key_to_slot: Option<&mut valkyria_world::FastHashMap<u64, u32>>,
    ) -> Option<u32> {
        match tex {
            EntityBatchTexture::Mob(MobTextureKey::Skeleton) => Some(entity_box_layers::SKELETON),
            EntityBatchTexture::Extra(ExtraEntityTexture::WitherSkeleton) => {
                Some(entity_box_layers::WITHER_SKELETON)
            }
            EntityBatchTexture::Mob(MobTextureKey::Zombie) => Some(entity_box_layers::ZOMBIE),
            EntityBatchTexture::Mob(MobTextureKey::Creeper) => Some(entity_box_layers::CREEPER),
            EntityBatchTexture::Extra(ExtraEntityTexture::SkullPlayer)
            | EntityBatchTexture::Mob(MobTextureKey::Steve) => Some(entity_box_layers::STEVE),
            EntityBatchTexture::Extra(ExtraEntityTexture::Alex) => Some(entity_box_layers::ALEX),
            EntityBatchTexture::CachedPlayerSkin(skin_key) => {
                let idx = if let Some(map) = skin_key_to_slot {
                    *map.entry(skin_key).or_insert_with(|| {
                        let i = skin_keys.len() as u32;
                        skin_keys.push(skin_key);
                        i
                    })
                } else {
                    skin_keys
                        .iter()
                        .position(|&k| k == skin_key)
                        .unwrap_or_else(|| {
                            let i = skin_keys.len();
                            skin_keys.push(skin_key);
                            i
                        }) as u32
                };
                Some(entity_box_layers::encode_remote_skin(idx, false))
            }
            _ => None,
        }
    }

    #[inline]
    pub(super) fn single_chest_box_layer(is_trapped: bool, is_xmas: bool) -> u32 {
        if is_xmas {
            entity_box_layers::CHEST_XMAS
        } else if is_trapped {
            entity_box_layers::CHEST_TRAPPED
        } else {
            entity_box_layers::CHEST_NORMAL
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn append_worn_head_item_ex(
        &self,
        pos: [f32; 3],
        anim: &PlayerAnimState,
        helm: &ItemStack,
        render_scale: f32,
        is_villager: bool,
        is_baby: bool,
        death_time: f32,
        bl: u8,
        sl: u8,
        overlay: [f32; 4],
        gpu_boxes: Option<&mut GpuEntityBoxOut<'_>>,
        skin_key_to_slot: Option<&mut valkyria_world::FastHashMap<u64, u32>>,
        entity_batches: &mut Vec<LitEntityBatch>,
    ) {
        if helm.item_id == 397
            && let Some(gb) = gpu_boxes
        {
            let skull_type = helm.damage.max(0) as u8;
            let batch_tex = self.resolve_skull_nbt_texture_cached(skull_type, helm.nbt.as_ref());
            if let Some(layer) =
                Self::skull_batch_tex_to_box_layer(batch_tex, gb.skin_keys, skin_key_to_slot)
            {
                append_worn_skull_box_instances_ex(
                    pos,
                    anim,
                    skull_type,
                    render_scale,
                    is_villager,
                    is_baby,
                    death_time,
                    bl,
                    sl,
                    overlay,
                    layer,
                    gb.opaque,
                );
                return;
            }
        }
        if let Some((tex, hv, hi)) = self.build_worn_head_item_mesh_ex(
            pos,
            anim,
            helm,
            render_scale,
            is_villager,
            is_baby,
            death_time,
        ) {
            let batch_tex = if helm.item_id == 397 && helm.damage == 3 {
                self.resolve_skull_nbt_texture_cached(3, helm.nbt.as_ref())
            } else {
                EntityBatchTexture::Extra(tex)
            };
            entity_batches.push(
                LitEntityBatch::opaque(batch_tex, hv, hi, bl, sl).with_overlay_color(overlay),
            );
        }
    }

    /// Appends a worn custom head block or skull for a standing player (`PLAYER_RENDER_SCALE`).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn append_worn_head_item(
        &self,
        pos: [f32; 3],
        anim: &PlayerAnimState,
        helm: &ItemStack,
        bl: u8,
        sl: u8,
        overlay: [f32; 4],
        entity_batches: &mut Vec<LitEntityBatch>,
    ) {
        self.append_worn_head_item_ex(
            pos,
            anim,
            helm,
            PLAYER_RENDER_SCALE,
            false,
            false,
            0.0,
            bl,
            sl,
            overlay,
            None,
            None,
            entity_batches,
        );
    }

}

#[inline]
pub(super) fn skin_key_from_uuid(uuid: [u8; 16]) -> u64 {
    u64::from_le_bytes([
        uuid[0] ^ uuid[8],
        uuid[1] ^ uuid[9],
        uuid[2] ^ uuid[10],
        uuid[3] ^ uuid[11],
        uuid[4] ^ uuid[12],
        uuid[5] ^ uuid[13],
        uuid[6] ^ uuid[14],
        uuid[7] ^ uuid[15],
    ])
}

/// Parses a hyphenated or compact 32-hex-char Minecraft UUID string into `[u8; 16]`.
pub(super) fn parse_uuid_str(raw: &str) -> Option<[u8; 16]> {
    let hex: String = raw.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (idx, chunk) in hex.as_bytes().chunks_exact(2).enumerate() {
        let s = std::str::from_utf8(chunk).ok()?;
        out[idx] = u8::from_str_radix(s, 16).ok()?;
    }
    Some(out)
}

/// Derives a deterministic non-offline v4 UUID from a custom `SkullOwner` texture URL so two
/// skulls sharing the same skin texture share one disk & GPU cache entry.
pub(super) fn deterministic_url_uuid(url: &str) -> [u8; 16] {
    let mut h0: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h1: u64 = 0x8422_2325_cbf2_9ce4;
    for b in url.as_bytes() {
        h0 ^= u64::from(*b);
        h0 = h0.wrapping_mul(0x0100_0000_01b3);
        h1 ^= u64::from(*b).wrapping_add(0x9e);
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
    }
    let mut out = [0u8; 16];
    out[0..8].copy_from_slice(&h0.to_le_bytes());
    out[8..16].copy_from_slice(&h1.to_le_bytes());
    out[6] = (out[6] & 0x0F) | 0x40;
    out[8] = (out[8] & 0x3F) | 0x80;
    out
}

/// Extracts `(cache_uuid, optional_direct_skin_url)` from a vanilla 1.8.9 `SkullOwner` (ItemStack)
/// or `Owner` (TileEntity) NBT compound, decoding `Properties.textures[0].Value` base64 JSON when
/// present (supports custom server mannequin heads on Hypixel / BlocksMC / plugins!).
pub(super) fn extract_skull_owner_profile(nbt: Option<&NbtCompound>) -> Option<([u8; 16], Option<String>)> {
    let root = nbt?;
    let owner = root
        .get_compound("SkullOwner")
        .or_else(|| root.get_compound("Owner"))?;
    let owner_id = owner.get_string("Id");
    let mut textures_b64: Option<&str> = None;
    if let Some(props) = owner.get_compound("Properties")
        && let Some(list) = props.get_list("textures")
    {
        for tag in list {
            if let NbtTag::Compound(entry) = tag
                && let Some(val) = entry.get_string("Value")
                && !val.trim().is_empty()
            {
                textures_b64 = Some(val);
                break;
            }
        }
    }
    extract_skull_te_profile(owner_id, textures_b64)
}

pub(super) fn extract_skull_te_profile(
    owner_id: Option<&str>,
    owner_textures_b64: Option<&str>,
) -> Option<([u8; 16], Option<String>)> {
    if let Some(b64) = owner_textures_b64
        && let Some((Some(skin_url), _, _)) = parse_textures_property_base64(b64)
    {
        return Some((deterministic_url_uuid(&skin_url), Some(skin_url)));
    }
    if let Some(id_str) = owner_id
        && let Some(uuid) = parse_uuid_str(id_str)
    {
        return Some((uuid, None));
    }
    None
}

