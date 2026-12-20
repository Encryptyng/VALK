//! Non-mob world entity batch builder (ArmorStands, ItemFrames, Vehicles, Projectiles, FallingBlocks, Paintings, XP Orbs, Lightning).






/// Exact vanilla 1.8.9 projectile fullbright (`EntityFireball.java:282-284`,
/// `EntityEnderEye.java:185-187`) and enchantment glint (`RenderSnowball.java:30`,
/// `ItemExpBottle.hasEffect`, `ItemPotion.hasEffect`) flags for `S0E` sprite projectiles.


use crate::item_icons::{potion_damage_has_effects, potion_tint, resolve_item_visual_uv};
use valkyria_core::Face;
use valkyria_entities::{EntityKind, TrackedEntity};
use valkyria_models::{EntityVertex, GpuExtrudedItemInstance, MobTextureKey};
use valkyria_models::armor_layers::{
    ArmorPieceSpec, ArmorTier, append_armor_stand_armor_layer_box_instances,
    append_armor_stand_worn_skull_box_instances, armor_stand_held_item_layer_matrix,
    armor_stand_worn_block_world_matrix, build_armor_stand_armor_layer_mesh,
    build_armor_stand_leather_overlay_mesh, build_armor_stand_worn_block_mesh_ex,
    build_armor_stand_worn_skull_mesh,
};
use valkyria_models::extra_mobs::{
    append_falling_anvil_mesh, build_arrow_mesh_with_shake, build_boat_mesh_with_hit,
    build_ender_crystal_mesh, build_falling_block_mesh_ex, build_fishing_hook_billboard_mesh,
    build_fishing_line_mesh, build_lightning_bolt_mesh, build_minecart_display_block_mesh_scaled,
    build_minecart_mesh_with_hit, build_minecart_spawner_mini_mob_mesh, build_object_mesh,
    build_primed_tnt_block_mesh, build_wither_skull_mesh, build_xp_orb_mesh,
    compute_fishing_rod_tip_first_person, compute_fishing_rod_tip_third_person,
    s0e_object_item_sprite, s0e_object_sprite_scale, tnt_minecart_swell_scale,
};
use valkyria_models::held_item_3d::{
    HeldBlockFaceUvs, HeldItemTextureKind, builtin_tile_entity_for_item, item_uses_item_atlas,
};
use valkyria_models::item_entities::{
    HangingFacing, ITEM_FRAME_MOUNT_Z_OFFSET, ItemFrameState, build_item_frame_border_mesh,
    build_item_frame_builtin_tile_entity_mesh, build_item_frame_mounted_item_mesh,
    item_frame_flat_item_transform, item_frame_rotation_deg, item_frame_world_transform,
};
use valkyria_models::map_and_banner::{
    ArmorStandPose, append_armor_stand_box_instances, build_armor_stand_mesh,
    build_map_decorations_mesh,
};
use valkyria_models::mobs::{ExtraEntityTexture as ModelExtraEntityTexture, object_extra_texture};
use valkyria_models::wave5_layers::build_leash_knot_mesh;
use valkyria_physics::vehicles::MinecartClientState;
use valkyria_render::{EntityBatchTexture, ExtraEntityTexture, LitEntityBatch, entity_box_layers};
use valkyria_world::ClientWorld;
use super::GameSession;

use super::caches::*;
use super::render_entities::*;

#[inline]
pub(super) const fn projectile_fullbright_and_glint(obj_id: u8, object_data: i32) -> (bool, bool) {
    let is_fullbright = matches!(obj_id, 63 | 64 | 72);
    let has_glint = obj_id == 75
        || (obj_id == 73 && potion_damage_has_effects((object_data as i16) | 0x4000));
    (is_fullbright, has_glint)
}

/// Exact vanilla 1.8.9 `EntityXPOrb.getBrightnessForRender` (`EntityXPOrb.java:47-59`):
/// boosts world block light by `+120` (`+7` nibble clamped to `15`) while preserving world sky light.
#[inline]
pub(super) const fn xp_orb_render_light(world_bl: u8, world_sl: u8) -> (u8, u8) {
    let bl = if world_bl > 8 { 15 } else { world_bl + 7 };
    (bl, if world_sl > 15 { 15 } else { world_sl })
}

/// Exact vanilla 1.8.9 `RenderFallingBlock.java:31` same-block Z-fight guard.
#[inline]
pub(super) fn should_skip_falling_block_render(
    world: &ClientWorld,
    x: f64,
    y: f64,
    z: f64,
    block_state: u16,
) -> bool {
    world.get_block(x.floor() as i32, y.floor() as i32, z.floor() as i32) == block_state
}


/// Rotates Minecart carried display-block vertices around the minecart's local X axis at pivot
/// `[mc_pos[0], mc_pos[1] + 0.375, mc_pos[2]]` by `shake_angle_deg`, matching the exact vanilla
/// `RenderMinecart.java:63-85` `T * Ry(180 - yaw) * Rz(-pitch) * Rx(rock_deg) * ...` transform.
pub(super) fn apply_minecart_hit_wobble(
    verts: &mut [EntityVertex],
    mc_pos: [f32; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    shake_angle_deg: f32,
) {
    if shake_angle_deg.abs() <= 1e-6 {
        return;
    }
    let origin = glam::Vec3::new(mc_pos[0], mc_pos[1] + 0.375, mc_pos[2]);
    let orient = glam::Mat3::from_rotation_y((180.0 - yaw_deg).to_radians())
        * glam::Mat3::from_rotation_z((-pitch_deg).to_radians());
    let wobble =
        orient * glam::Mat3::from_rotation_x(shake_angle_deg.to_radians()) * orient.transpose();
    for v in verts.iter_mut() {
        let rel = glam::Vec3::from(v.pos) - origin;
        v.pos = (origin + wobble * rel).to_array();
        v.normal = (wobble * glam::Vec3::from(v.normal)).to_array();
    }
}

/// Vanilla 1.8.9 `EntityEnderCrystal.innerRotation + partialTicks` (`EntityEnderCrystal.java:21,44`):
/// each crystal gets a deterministic per-entity initial phase in `0..100_000` (matching vanilla's
/// `this.rand.nextInt(100000)`) and advances `+1` per tick, shared between crystal rendering and
/// Ender Dragon recharge beams so the beam locks cleanly to the bobbing crystal core.
#[inline]
pub(super) fn ender_crystal_inner_rotation(entity_id: i32, age_ticks: u32, partial_ticks: f32) -> f32 {
    let phase = (entity_id.unsigned_abs().wrapping_mul(2_654_435_761)) % 100_000;
    (phase.wrapping_add(age_ticks) % 100_000) as f32 + partial_ticks
}


impl GameSession {
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn append_remote_object_entity(
        &self,
        world: &ClientWorld,
        ent: &TrackedEntity,
        p: [f32; 3],
        ext_opt: Option<&valkyria_entities::living_state::EntityExtendedState>,
        partial_ticks: f32,
        time_ticks: f32,
        self_yaw_deg: f32,
        self_pitch_deg: f32,
        cam_right: [f32; 3],
        cam_up: [f32; 3],
        active_cam_pos: [f32; 3],
        third_person: bool,
        has_gpu_boxes: bool,
        bl: u8,
        sl: u8,
        uploaded_skins_len: u32,
        gpu_boxes: &mut Option<&mut GpuEntityBoxOut<'_>>,
        frame_cache: &mut valkyria_world::FastHashMap<i32, CachedItemFrameMesh>,
        armor_stand_cache: &mut valkyria_world::FastHashMap<i32, CachedArmorStandGpu>,
        last_worn_block_uv: &mut Option<(u16, HeldBlockFaceUvs)>,
        last_worn_block_gpu: &mut Option<(u16, u32)>,
        tp_extruded_gpu_cache: &mut valkyria_world::FastHashMap<(i16, i16, u8), (u32, bool, [f32; 4], [f32; 4])>,
        skin_key_to_slot: &mut valkyria_world::FastHashMap<u64, u32>,
        extruded_buckets: &mut ExtrudedBucketScratch,
        recycled_bufs: &mut Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
        entity_batches: &mut Vec<LitEntityBatch>,
    ) {
        match &ent.kind {
            EntityKind::Object(10) => {
                    // Minecart sloped/curved rail pose (`RenderMinecart.java:32-58`) + hurt wobble
                    // (`RenderMinecart.java:63-71`) + optional carried display block (`RenderMinecart.java:73-85`)
                    let mut mc_state = MinecartClientState::new(ent.x, ent.y, ent.z);
                    mc_state.last_tick_pos_x = ent.prev_x;
                    mc_state.last_tick_pos_y = ent.prev_y;
                    mc_state.last_tick_pos_z = ent.prev_z;
                    mc_state.yaw = ent.yaw;
                    mc_state.prev_yaw = ent.prev_yaw;
                    mc_state.pitch = ent.pitch;
                    mc_state.prev_pitch = ent.prev_pitch;
                    let rail_world = WorldRailAdapter(world);
                    let mc_pose =
                        mc_state.compute_render_pose(partial_ticks as f64, &rail_world);
                    let mc_pos = [mc_pose.x as f32, mc_pose.y as f32, mc_pose.z as f32];
                    let yaw_deg = mc_pose.yaw;
                    let pitch_deg = mc_pose.pitch;
                    let mc_meta = ext_opt.and_then(|s| s.minecart());
                    let (shake_pow, shake_dmg, shake_dir) = mc_meta
                        .map(|mc| {
                            let sp = if mc.shaking_power > 0 {
                                (mc.shaking_power as f32 - partial_ticks).max(0.0)
                            } else {
                                0.0
                            };
                            let sd = (mc.damage_taken - partial_ticks).max(0.0);
                            (sp, sd, mc.shaking_direction as f32)
                        })
                        .unwrap_or((0.0, 0.0, 1.0));
                    let shake_angle_deg = if shake_pow > 0.0 {
                        shake_pow.sin() * shake_pow * shake_dmg.max(0.0) / 10.0 * shake_dir
                    } else {
                        0.0
                    };
                    let mut mv = Vec::new();
                    let mut mi = Vec::new();
                    build_minecart_mesh_with_hit(
                        mc_pos,
                        yaw_deg,
                        pitch_deg,
                        shake_pow,
                        shake_dmg,
                        shake_dir,
                        &mut mv,
                        &mut mi,
                    );
                    if !mv.is_empty() {
                        entity_batches.push(LitEntityBatch::opaque(
                            EntityBatchTexture::Mob(MobTextureKey::Minecart),
                            mv,
                            mi,
                            bl,
                            sl,
                        ));
                    }
                    let display_opt: Option<(i16, u16, i32)> = if let Some(mc) = mc_meta
                        && mc.show_display_block
                        && mc.display_block_state > 0
                    {
                        let block_id = (mc.display_block_state & 0x0FFF) as i16;
                        let block_meta = ((mc.display_block_state >> 12) & 0x0F) as u16;
                        Some((block_id, block_meta, mc.display_block_offset))
                    } else {
                        match ent.object_data {
                            1 => Some((54, 0, 8)), // Chest Minecart
                            2 => {
                                // Exact vanilla `EntityMinecartFurnace.getDefaultDisplayTile`:
                                // `Blocks.lit_furnace` (62) when `furnace_powered`, else `Blocks.furnace` (61).
                                let lit = mc_meta.is_some_and(|mc| mc.furnace_powered);
                                Some((if lit { 62 } else { 61 }, 2, 6))
                            }
                            3 => Some((46, 0, 6)),  // TNT Minecart
                            4 => Some((52, 0, 6)),  // Spawner Minecart
                            5 => Some((154, 0, 1)), // Hopper Minecart
                            6 => Some((137, 0, 6)), // Command Block Minecart
                            _ => None,
                        }
                    };
                    if let Some((block_id, block_meta, offset_px)) = display_opt {
                        let block_state = ((block_id.max(0) as u16) << 4) | (block_meta & 0x0F);
                        let (mut uvs, _, _) = self.all_six_block_face_uvs(block_state);
                        if block_id == 154 {
                            // Exact `models/block/hopper_down.json`: bowl floor top samples `hopper_inside`.
                            let inside = self.block_atlas.get("hopper_inside");
                            uvs.bottom = [inside.u0, inside.v0, inside.u1, inside.v1];
                        }
                        let tnt_fuse = ext_opt.map(|s| s.minecart_tnt_fuse).unwrap_or(-1);
                        let is_tnt_cart = ent.object_data == 3 || block_id == 46;
                        let tnt_swell = if is_tnt_cart {
                            tnt_minecart_swell_scale(i32::from(tnt_fuse), partial_ticks)
                        } else {
                            1.0
                        };
                        let mut dv = Vec::new();
                        let mut di = Vec::new();
                        build_minecart_display_block_mesh_scaled(
                            mc_pos, yaw_deg, pitch_deg, block_id, offset_px, tnt_swell, &uvs, &mut dv,
                            &mut di,
                        );
                        apply_minecart_hit_wobble(
                            &mut dv,
                            mc_pos,
                            yaw_deg,
                            pitch_deg,
                            shake_angle_deg,
                        );
                        if !dv.is_empty() {
                            let tnt_flash = is_tnt_cart
                                && tnt_fuse > -1
                                && (tnt_fuse / 5) % 2 == 0;
                            let flash_overlay = if tnt_flash {
                                let fade = ((1.0
                                    - (tnt_fuse as f32 - partial_ticks + 1.0) / 100.0)
                                    * 0.8)
                                    .clamp(0.0, 0.8);
                                let mut fv = dv.clone();
                                for v in &mut fv {
                                    v.pos[0] += v.normal[0] * 0.002;
                                    v.pos[1] += v.normal[1] * 0.002;
                                    v.pos[2] += v.normal[2] * 0.002;
                                    v.color[3] = fade;
                                }
                                Some((fv, di.clone()))
                            } else {
                                None
                            };
                            let tex = if block_id == 54 {
                                EntityBatchTexture::Mob(MobTextureKey::ChestNormal)
                            } else {
                                EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas)
                            };
                            entity_batches.push(LitEntityBatch::opaque(tex, dv, di, bl, sl));
                            if let Some((fv, fi)) = flash_overlay {
                                entity_batches.push(
                                    LitEntityBatch::translucent(
                                        EntityBatchTexture::Extra(ExtraEntityTexture::Tnt),
                                        fv,
                                        fi,
                                        15,
                                        15,
                                        true,
                                    )
                                    .with_overlay_color([1.0, 1.0, 1.0, 1.0])
                                    .with_unshaded(true),
                                );
                            }
                        }
                        // Exact vanilla `RenderMinecartMobSpawner.java:13-18`: rotating mini-mob
                        // inside the Mob Spawner cage (`52`, default vanilla entity = Pig `90`).
                        if block_id == 52 {
                            let mut smv = Vec::new();
                            let mut smi = Vec::new();
                            let spawner_spin =
                                ((ent.age_ticks as f32 + partial_ticks) * 2.5) % 360.0;
                            let mini_tex = build_minecart_spawner_mini_mob_mesh(
                                mc_pos,
                                yaw_deg,
                                pitch_deg,
                                offset_px,
                                90,
                                spawner_spin,
                                time_ticks,
                                &mut smv,
                                &mut smi,
                            );
                            apply_minecart_hit_wobble(
                                &mut smv,
                                mc_pos,
                                yaw_deg,
                                pitch_deg,
                                shake_angle_deg,
                            );
                            if !smv.is_empty() {
                                entity_batches.push(LitEntityBatch::opaque(
                                    EntityBatchTexture::Mob(mini_tex),
                                    smv,
                                    smi,
                                    bl,
                                    sl,
                                ));
                            }
                        }
                    }
            }
            EntityKind::Object(70) => {
                let (block_id, block_meta) = ent.falling_block_id_and_meta().unwrap_or((12, 0));
                let block_state = if block_id > 0 {
                    (block_id << 4) | (block_meta as u16)
                } else {
                    12u16 << 4
                };
                // Exact vanilla `RenderFallingBlock.java:31` same-block Z-fight guard:
                // skip rendering when the world block at `floor(x, y, z)` already matches.
                if !should_skip_falling_block_render(world, ent.x, ent.y, ent.z, block_state) {
                    let mut fv = Vec::new();
                    let mut fi = Vec::new();
                    if block_id == 122 {
                        let (uv_egg, _) = self.block_tile_uv_and_tint(block_state, Face::Up);
                        append_falling_dragon_egg_mesh(p, uv_egg, &mut fv, &mut fi);
                    } else if block_id == 145 {
                        let (uv_top, _) = self.block_tile_uv_and_tint(block_state, Face::Up);
                        let (uv_base, _) = self.block_tile_uv_and_tint(block_state, Face::North);
                        append_falling_anvil_mesh(p, block_meta & 3, uv_top, uv_base, &mut fv, &mut fi);
                    } else {
                        let (uv_top, tint_top) = self.block_tile_uv_and_tint(block_state, Face::Up);
                        let (uv_bot, tint_bot) = self.block_tile_uv_and_tint(block_state, Face::Down);
                        let (uv_s, tint_s) = self.block_tile_uv_and_tint(block_state, Face::South);
                        let (uv_n, tint_n) = self.block_tile_uv_and_tint(block_state, Face::North);
                        let (uv_e, tint_e) = self.block_tile_uv_and_tint(block_state, Face::East);
                        let (uv_w, tint_w) = self.block_tile_uv_and_tint(block_state, Face::West);
                        let uvs = HeldBlockFaceUvs {
                            top: uv_top,
                            bottom: uv_bot,
                            north: uv_n,
                            south: uv_s,
                            west: uv_w,
                            east: uv_e,
                        };
                        build_falling_block_mesh_ex(
                            p,
                            &uvs,
                            [tint_top, tint_bot, tint_s, tint_n, tint_e, tint_w],
                            &mut fv,
                            &mut fi,
                        );
                    }
                    if !fv.is_empty() {
                        entity_batches.push(LitEntityBatch::opaque(
                            EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas),
                            fv,
                            fi,
                            bl,
                            sl,
                        ));
                    }
                }
            }
            EntityKind::Object(71) => {
                // Item Frame border + mounted 3D block/item/map/built-in TileEntity (cached for static frames & map walls)!
                let facing = match ent.object_data & 0x03 {
                    1 => HangingFacing::West,
                    2 => HangingFacing::North,
                    3 => HangingFacing::East,
                    _ => HangingFacing::South,
                };
                let mounted = ext_opt.and_then(|s| s.item_frame_item.as_ref());
                let rotation = ext_opt.map_or(0, |s| s.item_frame_rotation);
                let item_id = mounted.map(|s| s.item_id).unwrap_or(0);
                let mounted_dmg = mounted.map(|s| s.damage).unwrap_or(0);
                let frame_enchanted = ext_opt.map_or(false, |s| s.item_frame_glint);
                let hanging_block = [p[0].floor(), p[1].floor(), p[2].floor()];
                let resolved_mid = if item_id == 358 && !self.uploaded_map_ids.is_empty() {
                    mounted.and_then(|st| {
                        let signed = i32::from(st.damage);
                        if self.uploaded_map_ids.contains(&signed) {
                            Some(signed)
                        } else if st.damage < 0 {
                            let unsigned = i32::from(st.damage as u16);
                            self.uploaded_map_ids.contains(&unsigned).then_some(unsigned)
                        } else {
                            None
                        }
                    })
                } else {
                    None
                };
                // Cache ALL ItemFrames including enchanted/renamed/lored items (excluding only
                // NBT-tinted leather/potions/skulls/fireworks/banners whose visuals depend on NBT).
                let can_cache = item_id == 358
                    || mounted.is_none_or(|s| {
                        s.nbt.is_none() || !matches!(item_id, 298..=301 | 373 | 397 | 401 | 402 | 425)
                    });
                let frame_sig = {
                    let mut h: u64 = 0xcbf29ce484222325;
                    for v in [
                        hanging_block[0].to_bits() as u64,
                        hanging_block[1].to_bits() as u64,
                        hanging_block[2].to_bits() as u64,
                        (ent.object_data & 0x03) as u64,
                        rotation as u64,
                        item_id as u64,
                        mounted_dmg as u16 as u64,
                        frame_enchanted as u64,
                        has_gpu_boxes as u64,
                        resolved_mid.map(|m| (m as u64).wrapping_add(1)).unwrap_or(0),
                    ] {
                        h ^= v;
                        h = h.wrapping_mul(0x100000001b3);
                    }
                    h
                };
                let mut hit_map_id: Option<i32> = None;
                let cache_hit = if can_cache {
                    if let Some(entry) = frame_cache.get(&ent.id)
                        && entry.signature == frame_sig
                    {
                        if let Some((border_mesh_id, mut inst)) = entry.border_gpu_mesh {
                            inst.light_meta[0] = f32::from(bl.min(15));
                            inst.light_meta[1] = f32::from(sl.min(15));
                            extruded_buckets.push_instance((border_mesh_id, true, false), inst);
                        } else if !entry.border_verts.is_empty() {
                            append_cached_opaque_lit_slice(
                                entity_batches,
                                recycled_bufs,
                                EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas),
                                &entry.border_verts,
                                &entry.border_indices,
                                bl,
                                sl,
                                false,
                                false,
                                None,
                            );
                        }
                        if let Some((bucket_key, mut inst)) = entry.mounted_gpu_extruded {
                            inst.light_meta[0] = f32::from(bl.min(15));
                            inst.light_meta[1] = f32::from(sl.min(15));
                            extruded_buckets.push_instance(bucket_key, inst);
                        } else if let Some((tex, ref mv, ref mi, unshaded, enchanted)) =
                            entry.mounted
                        {
                            append_cached_opaque_lit_slice(
                                entity_batches,
                                recycled_bufs,
                                tex,
                                mv,
                                mi,
                                bl,
                                sl,
                                unshaded,
                                enchanted,
                                None,
                            );
                        }
                        hit_map_id = entry.resolved_map_id;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if cache_hit {
                    if let Some(mid) = hit_map_id
                        && let Some(ms) = self.client_maps.get(&mid)
                        && !ms.decorations.is_empty()
                    {
                        let map_transform =
                            item_frame_world_transform(hanging_block, facing)
                                * glam::Mat4::from_translation(glam::Vec3::new(
                                    0.0,
                                    0.0,
                                    ITEM_FRAME_MOUNT_Z_OFFSET,
                                ))
                                * glam::Mat4::from_rotation_z(
                                    item_frame_rotation_deg(rotation, true).to_radians(),
                                )
                                * glam::Mat4::from_rotation_z(std::f32::consts::PI)
                                * glam::Mat4::from_scale(glam::Vec3::splat(1.0 / 128.0))
                                * glam::Mat4::from_translation(glam::Vec3::new(
                                    -64.0, -64.0, -1.6,
                                ));
                        let mut dv = Vec::new();
                        let mut di = Vec::new();
                        build_map_decorations_mesh(
                            map_transform,
                            &ms.decorations,
                            true,
                            &mut dv,
                            &mut di,
                        );
                        if !dv.is_empty() {
                            entity_batches.push(
                                LitEntityBatch::opaque(
                                    EntityBatchTexture::Extra(ExtraEntityTexture::MapIcons),
                                    dv,
                                    di,
                                    bl,
                                    sl,
                                )
                                .with_unshaded(true),
                            );
                        }
                    }
                } else {
                    let wood_t = self.block_atlas.get("planks_birch");
                    let bg_t = self.block_atlas.get("itemframe_background");
                    let mut state = ItemFrameState {
                        facing,
                        rotation,
                        item_id,
                        wood_uv: [wood_t.u0, wood_t.v0, wood_t.u1, wood_t.v1],
                        backdrop_uv: [bg_t.u0, bg_t.v0, bg_t.u1, bg_t.v1],
                        ..ItemFrameState::default()
                    };
                    if let Some(st) = mounted
                        && st.item_id > 0
                        && builtin_tile_entity_for_item(st.item_id).is_none()
                    {
                        if (1..=255).contains(&st.item_id) && !item_uses_item_atlas(st.item_id) {
                            let block_state = ((st.item_id as u16) << 4) | ((st.damage as u16) & 0x0F);
                            let (uvs, tint_top, tint_side) = self.all_six_block_face_uvs(block_state);
                            state.block_uvs = uvs;
                            state.item_tint = tint_side;
                            state.top_face_tint = Some(tint_top);
                        } else if st.item_id == 358 {
                            // Filled Map (`358`) renders with `ExtraEntityTexture::FilledMap` full 128×128 UV!
                            state.item_uv = [0.0, 0.0, 1.0, 1.0];
                            state.item_tint = [1.0, 1.0, 1.0, 1.0];
                        } else {
                            let (_, uv, color, overlay_uv, overlay_color) =
                                resolve_item_visual_uv(st, &self.block_atlas, &self.item_atlas, None);
                            state.item_uv = uv;
                            state.item_tint = color;
                            state.overlay_uv = overlay_uv;
                            state.overlay_tint = overlay_color;
                        }
                    }
                    let mut bv = Vec::new();
                    let mut bi = Vec::new();
                    let cached_border_gpu = if has_gpu_boxes {
                        let is_map = state.item_id == 358;
                        let border_id = self
                            .caches.extruded_items
                            .borrow_mut()
                            .get_or_insert_item_frame_border(
                                is_map,
                                state.wood_uv,
                                state.backdrop_uv,
                            );
                        let frame_mat = item_frame_world_transform(hanging_block, state.facing);
                        Some((
                            border_id,
                            GpuExtrudedItemInstance::from_transform(
                                frame_mat, [1.0; 4], [1.0; 4], bl, sl,
                            ),
                        ))
                    } else {
                        build_item_frame_border_mesh(hanging_block, &state, &mut bv, &mut bi);
                        None
                    };
                    let mut cached_mounted: Option<(
                        EntityBatchTexture,
                        Vec<EntityVertex>,
                        Vec<u32>,
                        bool,
                        bool,
                    )> = None;
                    let mut cached_gpu_extruded: Option<(
                        (u32, bool, bool),
                        GpuExtrudedItemInstance,
                    )> = None;
                    if builtin_tile_entity_for_item(state.item_id).is_some() {
                        let mut iv = Vec::new();
                        let mut ii = Vec::new();
                        if let Some(te_kind) = build_item_frame_builtin_tile_entity_mesh(
                            hanging_block,
                            &state,
                            mounted_dmg.max(0) as u8,
                            &mut iv,
                            &mut ii,
                        ) && !iv.is_empty()
                        {
                            let tex = self.resolve_builtin_te_stack_texture(
                                te_kind,
                                mounted,
                                mounted_dmg,
                            );
                            cached_mounted = Some((tex, iv, ii, false, frame_enchanted));
                        }
                    } else if has_gpu_boxes
                        && state.item_id > 0
                        && state.item_id != 358
                        && !valkyria_models::held_item_3d::is_block_item(state.item_id)
                    {
                        let is_block =
                            valkyria_models::held_item_3d::is_flat_block_item(state.item_id)
                                && !item_uses_item_atlas(state.item_id);
                        let sprite_uv = if is_block {
                            if state.block_uvs.north != [0.0, 0.0, 1.0, 1.0] {
                                state.block_uvs.north
                            } else if state.block_uvs.top != [0.0, 0.0, 1.0, 1.0] {
                                state.block_uvs.top
                            } else {
                                state.item_uv
                            }
                        } else {
                            state.item_uv
                        };
                        let base_color = if is_block {
                            state.top_face_tint.unwrap_or(state.item_tint)
                        } else {
                            state.item_tint
                        };
                        let ov_uv = if is_block { None } else { state.overlay_uv };
                        let ov_color = state.overlay_tint;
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
                        let mesh_id = self.caches.extruded_items.borrow_mut().get_or_insert_id(
                            key,
                            || {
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
                            },
                        );
                        let flat_mat =
                            item_frame_flat_item_transform(hanging_block, facing, rotation);
                        cached_gpu_extruded = Some((
                            (mesh_id, is_block, frame_enchanted),
                            GpuExtrudedItemInstance::from_transform(
                                flat_mat,
                                base_color,
                                ov_color,
                                bl,
                                sl,
                            ),
                        ));
                    } else {
                        let mut iv = Vec::new();
                        let mut ii = Vec::new();
                        if let Some(kind) =
                            build_item_frame_mounted_item_mesh(hanging_block, &state, &mut iv, &mut ii)
                            && !iv.is_empty()
                        {
                            if state.item_id == 358 {
                                if let Some(mid) = resolved_mid {
                                    cached_mounted = Some((
                                        EntityBatchTexture::CachedFilledMap(mid),
                                        iv,
                                        ii,
                                        true,
                                        frame_enchanted,
                                    ));
                                }
                            } else {
                                let tex = match kind {
                                    HeldItemTextureKind::BlockAtlas => {
                                        EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas)
                                    }
                                    HeldItemTextureKind::ItemAtlas
                                    | HeldItemTextureKind::SteveArm => {
                                        EntityBatchTexture::Extra(ExtraEntityTexture::ItemAtlas)
                                    }
                                };
                                cached_mounted = Some((tex, iv, ii, false, frame_enchanted));
                            }
                        }
                    }
                    if can_cache {
                        if frame_cache.len() >= 1024 {
                            frame_cache.clear();
                        }
                        frame_cache.insert(
                            ent.id,
                            CachedItemFrameMesh {
                                signature: frame_sig,
                                border_verts: bv.clone(),
                                border_indices: bi.clone(),
                                border_gpu_mesh: cached_border_gpu,
                                mounted: cached_mounted.clone(),
                                mounted_gpu_extruded: cached_gpu_extruded,
                                resolved_map_id: resolved_mid,
                            },
                        );
                    }
                    if let Some((border_mesh_id, inst)) = cached_border_gpu {
                        extruded_buckets.push_instance((border_mesh_id, true, false), inst);
                    } else if !bv.is_empty() {
                        entity_batches.push(LitEntityBatch::opaque(
                            EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas),
                            bv,
                            bi,
                            bl,
                            sl,
                        ));
                    }
                    if let Some((bucket_key, inst)) = cached_gpu_extruded {
                        extruded_buckets.push_instance(bucket_key, inst);
                    } else if let Some((tex, iv, ii, unshaded, enchanted)) = cached_mounted {
                        entity_batches.push(
                            LitEntityBatch::opaque(tex, iv, ii, bl, sl)
                                .with_unshaded(unshaded)
                                .with_enchanted(enchanted),
                        );
                    }
                    if let Some(mid) = resolved_mid
                        && let Some(ms) = self.client_maps.get(&mid)
                        && !ms.decorations.is_empty()
                    {
                        let map_transform =
                            item_frame_world_transform(hanging_block, state.facing)
                                * glam::Mat4::from_translation(glam::Vec3::new(
                                    0.0,
                                    0.0,
                                    ITEM_FRAME_MOUNT_Z_OFFSET,
                                ))
                                * glam::Mat4::from_rotation_z(
                                    item_frame_rotation_deg(state.rotation, true).to_radians(),
                                )
                                * glam::Mat4::from_rotation_z(std::f32::consts::PI)
                                * glam::Mat4::from_scale(glam::Vec3::splat(1.0 / 128.0))
                                * glam::Mat4::from_translation(glam::Vec3::new(
                                    -64.0, -64.0, -1.6,
                                ));
                        let mut dv = Vec::new();
                        let mut di = Vec::new();
                        build_map_decorations_mesh(
                            map_transform,
                            &ms.decorations,
                            true,
                            &mut dv,
                            &mut di,
                        );
                        if !dv.is_empty() {
                            entity_batches.push(
                                LitEntityBatch::opaque(
                                    EntityBatchTexture::Extra(ExtraEntityTexture::MapIcons),
                                    dv,
                                    di,
                                    bl,
                                    sl,
                                )
                                .with_unshaded(true),
                            );
                        }
                    }
                }
            }
            EntityKind::Object(77) => {
                let mut lv = Vec::new();
                let mut li = Vec::new();
                build_leash_knot_mesh(p, &mut lv, &mut li);
                if !lv.is_empty() {
                    entity_batches.push(LitEntityBatch::opaque(
                        EntityBatchTexture::Extra(ExtraEntityTexture::LeadKnot),
                        lv,
                        li,
                        bl,
                        sl,
                    ));
                }
            }
            EntityKind::Object(78) => {
                let yaw_deg = ent.interpolated_yaw(partial_ticks);
                let stand_key = if gpu_boxes.is_some() {
                    let key = CachedArmorStandKey {
                        pos: [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()],
                        yaw: yaw_deg.to_bits(),
                        invisible: ent.invisible,
                        bl,
                        sl,
                        ent_gen: ent.meta_gen,
                        meta_rev: self.extended_entities.entity_meta_rev(ent.id),
                        equip_rev: self.extended_entities.entity_equip_rev(ent.id),
                        uploaded_skins_len,
                    };
                    if let Some(entry) = armor_stand_cache.get(&ent.id)
                        && entry.key == key
                        && let Some(gb) = gpu_boxes.as_deref_mut()
                    {
                        if !entry.opaque_boxes.is_empty() {
                            gb.opaque.extend_from_slice(&entry.opaque_boxes);
                        }
                        if !entry.custom_skin_boxes.is_empty() {
                            gb.opaque.reserve(entry.custom_skin_boxes.len());
                            for &(skin_key, fallback_alex, mut skin_box) in &entry.custom_skin_boxes {
                                let idx = *skin_key_to_slot
                                    .entry(skin_key)
                                    .or_insert_with(|| {
                                        let i = gb.skin_keys.len() as u32;
                                        gb.skin_keys.push(skin_key);
                                        i
                                    });
                                skin_box.set_tex_layer(entity_box_layers::encode_remote_skin(
                                    idx,
                                    fallback_alex,
                                ));
                                gb.opaque.push(skin_box);
                            }
                        }
                        if !entry.glint_boxes.is_empty() {
                            gb.glint_armor.extend_from_slice(&entry.glint_boxes);
                        }
                        for &(bucket_key, inst) in &entry.extruded {
                            extruded_buckets.push_instance(bucket_key, inst);
                        }
                        return;
                    }
                    Some(key)
                } else {
                    None
                };
                let stand_rec_starts = if stand_key.is_some()
                    && let Some(gb) = gpu_boxes.as_deref()
                {
                    extruded_buckets.begin_recording();
                    Some((gb.opaque.len(), gb.glint_armor.len(), entity_batches.len()))
                } else {
                    None
                };
                let stand_meta = self
                    .extended_entities
                    .state(ent.id)
                    .and_then(|s| s.armor_stand());
                let pose = if let Some(sm) = stand_meta {
                    ArmorStandPose {
                        head: sm.head_rotation,
                        body: sm.body_rotation,
                        left_arm: sm.left_arm_rotation,
                        right_arm: sm.right_arm_rotation,
                        left_leg: sm.left_leg_rotation,
                        right_leg: sm.right_leg_rotation,
                        is_small: sm.is_small,
                        has_arms: sm.has_arms,
                        no_base_plate: sm.no_baseplate,
                        is_marker: sm.is_marker,
                        yaw_deg,
                    }
                } else {
                    ArmorStandPose {
                        yaw_deg,
                        ..ArmorStandPose::default()
                    }
                };
                let mut stand_root: Option<glam::Mat4> = None;
                let mut stand_head_mat: Option<glam::Mat4> = None;
                if !ent.invisible {
                    if let Some(gb) = gpu_boxes.as_deref_mut() {
                        let (root, hm) = append_armor_stand_box_instances(
                            p,
                            &pose,
                            [0.0; 4],
                            bl,
                            sl,
                            entity_box_layers::ARMOR_STAND,
                            gb.opaque,
                        );
                        stand_root = Some(root);
                        stand_head_mat = Some(hm);
                    } else {
                        let (mut sv, mut si) = recycled_bufs
                            .as_deref_mut()
                            .and_then(|pool| pool.pop())
                            .unwrap_or_else(|| {
                                (Vec::with_capacity(288), Vec::with_capacity(432))
                            });
                        sv.clear();
                        si.clear();
                        build_armor_stand_mesh(p, &pose, &mut sv, &mut si);
                        if !sv.is_empty() {
                            append_cached_opaque_lit_slice(
                                entity_batches,
                                recycled_bufs,
                                EntityBatchTexture::Extra(ExtraEntityTexture::ArmorStand),
                                &sv,
                                &si,
                                bl,
                                sl,
                                false,
                                false,
                                None,
                            );
                        }
                        if let Some(pool) = recycled_bufs.as_deref_mut()
                            && pool.len() < 128
                        {
                            pool.push((sv, si));
                        }
                    }
                }
                if let Some(equip) = self.extended_entities.equipment(ent.id) {
                    // Exact vanilla `ModelArmorStandArmor` (`ModelArmorStandArmor.java:20-45`):
                    // armor pieces follow ALL 6 ArmorStand Euler limb poses + `is_small`!
                    for slot_idx in 1..=4 {
                        if let Some(st) = &equip.slots[slot_idx]
                            && let Some(spec) = ArmorPieceSpec::from_item_id(
                                st.item_id.max(0) as u16,
                                equip.slot_leather_dye(slot_idx),
                                equip.slot_glint(slot_idx),
                            )
                        {
                            if let Some(gb) = gpu_boxes.as_deref_mut() {
                                let (tex_layer, ov_layer) = Self::armor_box_layers_for(
                                    spec.tier,
                                    spec.slot.layer_index(),
                                );
                                let (base_dst, base_ov) = if spec.has_glint {
                                    (&mut *gb.glint_armor, None)
                                } else {
                                    (&mut *gb.opaque, ov_layer)
                                };
                                append_armor_stand_armor_layer_box_instances(
                                    p,
                                    &pose,
                                    stand_root,
                                    &spec,
                                    [0.0; 4],
                                    bl,
                                    sl,
                                    tex_layer,
                                    base_ov,
                                    64,
                                    base_dst,
                                );
                                if spec.has_glint
                                    && spec.tier == ArmorTier::Leather
                                    && let Some(ov_tex) = ov_layer
                                {
                                    let ov_spec = ArmorPieceSpec {
                                        tier: ArmorTier::Leather,
                                        slot: spec.slot,
                                        leather_dye_rgb: Some(0x00FF_FFFF),
                                        has_glint: false,
                                    };
                                    append_armor_stand_armor_layer_box_instances(
                                        p,
                                        &pose,
                                        stand_root,
                                        &ov_spec,
                                        [0.0; 4],
                                        bl,
                                        sl,
                                        ov_tex,
                                        None,
                                        64,
                                        gb.opaque,
                                    );
                                }
                            } else {
                                let (mut av, mut ai) = recycled_bufs
                                    .as_deref_mut()
                                    .and_then(|pool| pool.pop())
                                    .unwrap_or_else(|| {
                                        (Vec::with_capacity(96), Vec::with_capacity(144))
                                    });
                                av.clear();
                                ai.clear();
                                build_armor_stand_armor_layer_mesh(
                                    p, &pose, &spec, &mut av, &mut ai,
                                );
                                if !av.is_empty() {
                                    let tex = Self::armor_texture_for(
                                        spec.tier,
                                        spec.slot.layer_index(),
                                    );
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
                                }
                                if let Some(pool) = recycled_bufs.as_deref_mut()
                                    && pool.len() < 128
                                {
                                    pool.push((av, ai));
                                }
                                if spec.tier == ArmorTier::Leather {
                                    let (mut ov_v, mut ov_i) = recycled_bufs
                                        .as_deref_mut()
                                        .and_then(|pool| pool.pop())
                                        .unwrap_or_else(|| {
                                            (Vec::with_capacity(96), Vec::with_capacity(144))
                                        });
                                    ov_v.clear();
                                    ov_i.clear();
                                    build_armor_stand_leather_overlay_mesh(
                                        p, &pose, &spec, &mut ov_v, &mut ov_i,
                                    );
                                    if !ov_v.is_empty() {
                                        let ov_tex = if spec.slot.layer_index() == 2 {
                                            ExtraEntityTexture::ArmorLeather2Overlay
                                        } else {
                                            ExtraEntityTexture::ArmorLeather1Overlay
                                        };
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
                                    }
                                    if let Some(pool) = recycled_bufs.as_deref_mut()
                                        && pool.len() < 128
                                    {
                                        pool.push((ov_v, ov_i));
                                    }
                                }
                            }
                        }
                    }
                    // Exact vanilla `RenderArmorStand`: worn skull (`397:0..=4` with `SkullOwner`
                    // skin + `ModelHumanoidHead` hat overlay) or worn block (`1..=255`) using
                    // exact 3-axis `pose.head` + `pose.is_small` EVEN when `ent.invisible`!
                    if let Some(helm) = &equip.slots[4] {
                        if helm.item_id == 397 {
                            let skull_type = helm.damage.max(0) as u8;
                            let batch_tex = self.resolve_skull_nbt_texture_cached(
                                skull_type,
                                helm.nbt.as_ref(),
                            );
                            if let Some(gb) = gpu_boxes.as_deref_mut()
                                && let Some(layer) = Self::skull_batch_tex_to_box_layer(
                                    batch_tex,
                                    gb.skin_keys,
                                    Some(&mut *skin_key_to_slot),
                                )
                            {
                                append_armor_stand_worn_skull_box_instances(
                                    p,
                                    &pose,
                                    stand_head_mat,
                                    skull_type,
                                    bl,
                                    sl,
                                    layer,
                                    gb.opaque,
                                );
                            } else {
                                let (mut hv, mut hi) = recycled_bufs
                                    .as_deref_mut()
                                    .and_then(|pool| pool.pop())
                                    .unwrap_or_else(|| {
                                        (Vec::with_capacity(48), Vec::with_capacity(72))
                                    });
                                hv.clear();
                                hi.clear();
                                build_armor_stand_worn_skull_mesh(
                                    p,
                                    &pose,
                                    skull_type,
                                    &mut hv,
                                    &mut hi,
                                );
                                if !hv.is_empty() {
                                    append_cached_opaque_lit_slice(
                                        entity_batches,
                                        recycled_bufs,
                                        batch_tex,
                                        &hv,
                                        &hi,
                                        bl,
                                        sl,
                                        false,
                                        false,
                                        None,
                                    );
                                }
                                if let Some(pool) = recycled_bufs.as_deref_mut()
                                    && pool.len() < 128
                                {
                                    pool.push((hv, hi));
                                }
                            }
                        } else if (1..=255).contains(&helm.item_id) {
                            let block_state = ((helm.item_id as u16) << 4)
                                | ((helm.damage as u16) & 0x0F);
                            if gpu_boxes.is_some() {
                                let mesh_id = if let Some((k, id)) = *last_worn_block_gpu
                                    && k == block_state
                                {
                                    id
                                } else {
                                    let id = self
                                        .caches.extruded_items
                                        .borrow_mut()
                                        .get_or_insert_worn_block(block_state, || {
                                            self.all_six_block_face_uvs(block_state).0
                                        });
                                    *last_worn_block_gpu = Some((block_state, id));
                                    id
                                };
                                let block_mat = armor_stand_worn_block_world_matrix(
                                    p,
                                    &pose,
                                    stand_head_mat,
                                );
                                extruded_buckets.push_instance(
                                    (mesh_id, true, false),
                                    GpuExtrudedItemInstance::from_transform(
                                        block_mat,
                                        [1.0; 4],
                                        [1.0; 4],
                                        bl,
                                        sl,
                                    ),
                                );
                            } else {
                            let face_uvs = if let Some((k, u)) = *last_worn_block_uv
                                && k == block_state
                            {
                                u
                            } else {
                                let (u, _, _) = self.all_six_block_face_uvs(block_state);
                                *last_worn_block_uv = Some((block_state, u));
                                u
                            };
                            let btex = EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas);
                            if let Some(dst) = entity_batches.iter_mut().rev().take(24).find(|b| {
                                !b.translucent
                                    && !b.additive
                                    && b.texture == btex
                                    && b.block_light == bl
                                    && b.sky_light == sl
                                    && !b.fullbright
                                    && !b.no_fog
                                    && !b.unshaded
                                    && b.overlay_color == [0.0; 4]
                                    && !b.enchanted
                                    && !b.cull_backface
                                    && b.destroy_stage.is_none()
                            }) {
                                build_armor_stand_worn_block_mesh_ex(
                                    p,
                                    &pose,
                                    stand_head_mat,
                                    &face_uvs,
                                    &mut dst.verts,
                                    &mut dst.indices,
                                );
                            } else {
                                let (mut hv, mut hi) = recycled_bufs
                                    .as_deref_mut()
                                    .and_then(|pool| pool.pop())
                                    .unwrap_or_else(|| {
                                        (Vec::with_capacity(24), Vec::with_capacity(36))
                                    });
                                hv.clear();
                                hi.clear();
                                build_armor_stand_worn_block_mesh_ex(
                                    p,
                                    &pose,
                                    stand_head_mat,
                                    &face_uvs,
                                    &mut hv,
                                    &mut hi,
                                );
                                if !hv.is_empty() {
                                    entity_batches.push(LitEntityBatch::opaque(btex, hv, hi, bl, sl));
                                } else if let Some(pool) = recycled_bufs.as_deref_mut()
                                    && pool.len() < 128
                                {
                                    pool.push((hv, hi));
                                }
                            }
                            }
                        }
                    }
                    // Exact vanilla `LayerHeldItem` + `ModelArmorStand.postRenderArm`:
                    // held item follows `pose.right_arm` `[rx, ry, rz]` + `pose.is_small`,
                    // routed through the GPU-instanced extruded-item & merged-block path!
                    if let Some(held_st) = &equip.slots[0]
                        && held_st.item_id > 0
                    {
                        self.append_third_person_held_item_at_matrix_lit(
                            || armor_stand_held_item_layer_matrix(p, &pose, stand_root),
                            held_st,
                            ThirdPersonItemVariant::Default,
                            bl,
                            sl,
                            Some(equip.slot_glint(0)),
                            Some(&mut *tp_extruded_gpu_cache),
                            if gpu_boxes.is_some() {
                                Some(&mut *extruded_buckets)
                            } else {
                                None
                            },
                            recycled_bufs.as_deref_mut(),
                            entity_batches,
                        );
                    }
                }
                if let Some(key) = stand_key
                    && let Some((opaque_start, glint_start, out_start)) = stand_rec_starts
                {
                    let rec_extruded = extruded_buckets.end_recording();
                    if entity_batches.len() == out_start
                        && let Some(gb) = gpu_boxes.as_deref()
                    {
                        let mut opaque_boxes = Vec::new();
                        let mut custom_skin_boxes = Vec::new();
                        let mut all_valid = true;
                        for &b in &gb.opaque[opaque_start..] {
                            let raw = b.tex_layer();
                            if (raw & entity_box_layers::SKIN_KEY_FLAG) != 0 {
                                let idx = (raw & entity_box_layers::SKIN_INDEX_MASK) as usize;
                                if let Some(&skin_key) = gb.skin_keys.get(idx) {
                                    let fallback_alex =
                                        (raw & entity_box_layers::SKIN_FALLBACK_ALEX_FLAG) != 0;
                                    custom_skin_boxes.push((skin_key, fallback_alex, b));
                                } else {
                                    all_valid = false;
                                    break;
                                }
                            } else {
                                opaque_boxes.push(b);
                            }
                        }
                        if all_valid {
                            if armor_stand_cache.len() >= 2048 {
                                armor_stand_cache.clear();
                            }
                            armor_stand_cache.insert(
                                ent.id,
                                CachedArmorStandGpu {
                                    key,
                                    opaque_boxes,
                                    custom_skin_boxes,
                                    glint_boxes: gb.glint_armor[glint_start..].to_vec(),
                                    extruded: rec_extruded,
                                },
                            );
                        }
                    }
                }
            }
            EntityKind::Object(90) => {
                let mut fv = Vec::new();
                let mut fi = Vec::new();
                build_fishing_hook_billboard_mesh(p, cam_right, cam_up, &mut fv, &mut fi);
                // Exact vanilla `RenderFish.java:47-69`:
                // 1st-person local angler uses `Vec3(-0.36, 0.03, 0.35)` rotated by pitch/yaw/swing;
                // 3rd-person local angler (F5) & remote anglers anchor at body-yaw right hand.
                let rod_tip = if ent.object_data == self.self_entity_id {
                    let sp = self.self_interpolated_render_pos(partial_ticks);
                    let sneaking = self.physics.is_sneaking();
                    let eye_h = if sneaking { 1.54 } else { 1.62 };
                    let self_anim =
                        self.self_interpolated_anim(partial_ticks, self_yaw_deg, self_pitch_deg);
                    if !third_person {
                        compute_fishing_rod_tip_first_person(
                            sp,
                            self_yaw_deg,
                            self_pitch_deg,
                            self_anim.swing_progress,
                            eye_h,
                        )
                    } else {
                        compute_fishing_rod_tip_third_person(
                            sp,
                            self_anim.body_yaw_deg,
                            eye_h,
                            sneaking,
                        )
                    }
                } else if let Some(angler) = self.entities.get(ent.object_data) {
                    let ap = angler.interpolated_pos(partial_ticks);
                    let body_yaw = angler.interpolated_render_yaw_offset(partial_ticks);
                    let eye_h = if angler.sneaking { 1.54 } else { 1.62 };
                    compute_fishing_rod_tip_third_person(ap, body_yaw, eye_h, angler.sneaking)
                } else {
                    [p[0], p[1] + 0.5, p[2]]
                };
                if !fv.is_empty() {
                    entity_batches.push(LitEntityBatch::opaque(
                        EntityBatchTexture::Extra(ExtraEntityTexture::Particles),
                        fv,
                        fi,
                        bl,
                        sl,
                    ));
                }
                let mut lv = Vec::new();
                let mut li = Vec::new();
                build_fishing_line_mesh(rod_tip, p, active_cam_pos, &mut lv, &mut li);
                if !lv.is_empty() {
                    // Sample solid white texel center from BlockAtlas (`wool_colored_white`) so
                    // black vertex-colored fishing line has zero alpha cutouts!
                    let wt = self.block_atlas.get("wool_colored_white");
                    let solid_uv = [0.5 * (wt.u0 + wt.u1), 0.5 * (wt.v0 + wt.v1)];
                    for v in &mut lv {
                        v.uv = solid_uv;
                    }
                    entity_batches.push(
                        LitEntityBatch::opaque(
                            EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas),
                            lv,
                            li,
                            bl,
                            sl,
                        )
                        .with_unshaded(true),
                    );
                }
            }
            EntityKind::Object(
                obj_id @ (61 | 62 | 63 | 64 | 65 | 72 | 73 | 75 | 76),
            ) => {
                let mut sv = Vec::new();
                let mut si = Vec::new();
                let scale = s0e_object_sprite_scale(*obj_id as i8).unwrap_or(0.5);
                let y_off = match *obj_id {
                    63 => 0.5f32,
                    64 => 0.125f32,
                    _ => 0.25f32,
                };
                let center = [p[0], p[1] + y_off, p[2]];
                if *obj_id == 73 {
                    let dmg = (ent.object_data as i16) | 0x4000;
                    let liq_tile = self.item_atlas.get("potion_overlay");
                    let liq_uv = [liq_tile.u0, liq_tile.v0, liq_tile.u1, liq_tile.v1];
                    let liq_col = potion_tint(dmg);
                    append_billboard_sprite_quad(
                        center, cam_right, cam_up, scale, scale, liq_uv, liq_col, &mut sv, &mut si,
                    );
                    let glass_name = s0e_object_item_sprite(73).unwrap_or("potion_bottle_splash");
                    let glass_tile = self.item_atlas.get(glass_name);
                    let glass_uv = [glass_tile.u0, glass_tile.v0, glass_tile.u1, glass_tile.v1];
                    let fwd = [
                        cam_right[1] * cam_up[2] - cam_right[2] * cam_up[1],
                        cam_right[2] * cam_up[0] - cam_right[0] * cam_up[2],
                        cam_right[0] * cam_up[1] - cam_right[1] * cam_up[0],
                    ];
                    let glass_center = [
                        center[0] + fwd[0] * 0.002,
                        center[1] + fwd[1] * 0.002,
                        center[2] + fwd[2] * 0.002,
                    ];
                    append_billboard_sprite_quad(
                        glass_center,
                        cam_right,
                        cam_up,
                        scale,
                        scale,
                        glass_uv,
                        [1.0, 1.0, 1.0, 1.0],
                        &mut sv,
                        &mut si,
                    );
                } else {
                    let tex_name =
                        s0e_object_item_sprite(*obj_id as i8).unwrap_or("snowball");
                    let tile = self.item_atlas.get(tex_name);
                    let uv = [tile.u0, tile.v0, tile.u1, tile.v1];
                    append_billboard_sprite_quad(
                        center,
                        cam_right,
                        cam_up,
                        scale,
                        scale,
                        uv,
                        [1.0, 1.0, 1.0, 1.0],
                        &mut sv,
                        &mut si,
                    );
                }
                if !sv.is_empty() {
                    // Exact vanilla 1.8.9:
                    // - `EntityFireball.java:282-284` (`63 | 64`) & `EntityEnderEye.java:185-187` (`72`):
                    //   `getBrightnessForRender` = `15728880` (`(15, 15)` fullbright).
                    // - `RenderSnowball.java:30`: `ItemExpBottle` (`75`) always glints; Splash Potion (`73`)
                    //   glints whenever its potion damage carries effects (`ItemPotion.hasEffect`).
                    let (is_fullbright, has_glint) =
                        projectile_fullbright_and_glint(*obj_id, ent.object_data);
                    let (p_bl, p_sl) = if is_fullbright { (15, 15) } else { (bl, sl) };
                    entity_batches.push(
                        LitEntityBatch::opaque(
                            EntityBatchTexture::Extra(ExtraEntityTexture::ItemAtlas),
                            sv,
                            si,
                            p_bl,
                            p_sl,
                        )
                        .with_fullbright(is_fullbright)
                        .with_enchanted(has_glint),
                    );
                }
            }
            EntityKind::Object(66) => {
                let mut sv = Vec::new();
                let mut si = Vec::new();
                build_wither_skull_mesh(
                    p,
                    ent.interpolated_yaw(partial_ticks),
                    ent.interpolated_pitch(partial_ticks),
                    &mut sv,
                    &mut si,
                );
                if !sv.is_empty() {
                    let is_invul = ext_opt
                        .and_then(|e| e.wither_skull())
                        .map_or(ent.wither_skull_invulnerable, |ws| ws.invulnerable);
                    let tex = if is_invul {
                        EntityBatchTexture::Extra(ExtraEntityTexture::WitherInvulnerable)
                    } else {
                        EntityBatchTexture::Mob(MobTextureKey::Wither)
                    };
                    entity_batches.push(LitEntityBatch::opaque(tex, sv, si, bl, sl));
                }
            }
            EntityKind::Object(50) => {
                // Exact vanilla 1.8.9 `RenderTNTPrimed.java:25-66`:
                // Pass 1 renders real `Blocks.tnt` (`tnt_top`, `tnt_side`, `tnt_bottom`) from BlockAtlas;
                // Pass 2 pulses a translucent white flash overlay every 5 ticks (`(fuse / 5) % 2 == 0`)
                // with alpha `(1.0 - (fuse - partialTicks + 1.0) / 100.0) * 0.8`.
                const TNT_BLOCK_STATE: u16 = 46 << 4;
                let (uv_top, _) = self.block_tile_uv_and_tint(TNT_BLOCK_STATE, Face::Up);
                let (uv_side, _) = self.block_tile_uv_and_tint(TNT_BLOCK_STATE, Face::North);
                let (uv_bot, _) = self.block_tile_uv_and_tint(TNT_BLOCK_STATE, Face::Down);
                let local_age = ent.age_ticks as f32 + partial_ticks;
                let mut tv = Vec::new();
                let mut ti = Vec::new();
                let flash_alpha = build_primed_tnt_block_mesh(
                    p,
                    local_age,
                    uv_top,
                    uv_side,
                    uv_bot,
                    &mut tv,
                    &mut ti,
                );
                if !tv.is_empty() {
                    let flash_batch = if flash_alpha > 0.0 {
                        let wrapped = if local_age <= 80.0 {
                            local_age
                        } else {
                            local_age.rem_euclid(80.0)
                        };
                        let fuse_eff = (80.0 - wrapped + 1.0).max(0.0);
                        let fade = ((1.0 - fuse_eff / 100.0) * 0.8).clamp(0.0, 0.8);
                        let mut fv = tv.clone();
                        for v in &mut fv {
                            v.pos[0] += v.normal[0] * 0.002;
                            v.pos[1] += v.normal[1] * 0.002;
                            v.pos[2] += v.normal[2] * 0.002;
                            v.color[3] = fade;
                        }
                        Some((fv, ti.clone()))
                    } else {
                        None
                    };
                    entity_batches.push(LitEntityBatch::opaque(
                        EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas),
                        tv,
                        ti,
                        bl,
                        sl,
                    ));
                    if let Some((fv, fi)) = flash_batch {
                        entity_batches.push(
                            LitEntityBatch::translucent(
                                EntityBatchTexture::Extra(ExtraEntityTexture::Tnt),
                                fv,
                                fi,
                                15,
                                15,
                                true,
                            )
                            .with_overlay_color([1.0, 1.0, 1.0, 1.0])
                            .with_unshaded(true),
                        );
                    }
                }
            }
            EntityKind::Object(51) => {
                // Exact vanilla 1.8.9 `RenderEnderCrystal.doRender` (`RenderEnderCrystal.java:21-31`)
                // + `ModelEnderCrystal.java:11-44`: per-crystal `innerRotation` phase,
                // `Entity.getBrightnessForRender` at `posY + 1.7` (`height * 0.85`), and
                // `GL_CULL_FACE` (`GL_BACK`) enabled so the two nested hollow glass cubes do not
                // draw dark-shaded interior back-faces.
                let (ec_bl, ec_sl) = if ent.burning {
                    (15, 15)
                } else {
                    world.get_light_from_neighbors(
                        p[0].floor() as i32,
                        (p[1] + 1.7).floor().clamp(0.0, 255.0) as i32,
                        p[2].floor() as i32,
                    )
                };
                let mut cv = Vec::new();
                let mut ci = Vec::new();
                build_ender_crystal_mesh(
                    p,
                    ender_crystal_inner_rotation(ent.id, ent.age_ticks, partial_ticks),
                    &mut cv,
                    &mut ci,
                );
                if !cv.is_empty() {
                    entity_batches.push(
                        LitEntityBatch::opaque(
                            EntityBatchTexture::Extra(ExtraEntityTexture::EndCrystal),
                            cv,
                            ci,
                            ec_bl,
                            ec_sl,
                        )
                        .with_backface_culling(true),
                    );
                }
            }
            EntityKind::Object(60) => {
                let mut av = Vec::new();
                let mut ai = Vec::new();
                let shake = if ent.arrow_shake > 0 {
                    (ent.arrow_shake as f32 - partial_ticks).max(0.0)
                } else {
                    0.0
                };
                build_arrow_mesh_with_shake(
                    p,
                    ent.interpolated_yaw(partial_ticks),
                    ent.interpolated_pitch(partial_ticks),
                    shake,
                    &mut av,
                    &mut ai,
                );
                if !av.is_empty() {
                    entity_batches.push(LitEntityBatch::opaque(
                        EntityBatchTexture::Extra(ExtraEntityTexture::Arrow),
                        av,
                        ai,
                        bl,
                        sl,
                    ));
                }
            }
            EntityKind::Object(1) => {
                // Exact vanilla `RenderBoat.doRender` (`RenderBoat.java:24-31`) hurt-wobble roll.
                let (time_hit, dmg, fwd_dir) = ext_opt
                    .and_then(|e| e.boat())
                    .map(|b| {
                        let t = if b.time_since_hit > 0 {
                            (b.time_since_hit as f32 - partial_ticks).max(0.0)
                        } else {
                            0.0
                        };
                        let d = (b.damage_taken - partial_ticks).max(0.0);
                        (t, d, b.forward_direction as f32)
                    })
                    .unwrap_or((0.0, 0.0, 1.0));
                let mut bv = Vec::new();
                let mut bi = Vec::new();
                build_boat_mesh_with_hit(
                    p,
                    ent.interpolated_yaw(partial_ticks),
                    time_hit,
                    dmg,
                    fwd_dir,
                    &mut bv,
                    &mut bi,
                );
                if !bv.is_empty() {
                    entity_batches.push(LitEntityBatch::opaque(
                        EntityBatchTexture::Mob(MobTextureKey::Boat),
                        bv,
                        bi,
                        bl,
                        sl,
                    ));
                }
            }
            EntityKind::Object(obj_type) => {
                let batch_tex = match object_extra_texture(*obj_type) {
                    ModelExtraEntityTexture::ArmorStand => {
                        EntityBatchTexture::Extra(ExtraEntityTexture::ArmorStand)
                    }
                    ModelExtraEntityTexture::Base(key) => EntityBatchTexture::Mob(key),
                    other => EntityBatchTexture::Mob(other.base_key()),
                };
                let mut ov = Vec::new();
                let mut oi = Vec::new();
                build_object_mesh(
                    *obj_type,
                    p,
                    ent.interpolated_yaw(partial_ticks),
                    ent.interpolated_pitch(partial_ticks),
                    ent.age_ticks as f32 + partial_ticks,
                    &mut ov,
                    &mut oi,
                );
                if !ov.is_empty() {
                    entity_batches.push(LitEntityBatch::opaque(batch_tex, ov, oi, bl, sl));
                }
            }
            EntityKind::XpOrb => {
                let mut xv = Vec::new();
                let mut xi = Vec::new();
                build_xp_orb_mesh(
                    p,
                    cam_right,
                    cam_up,
                    ent.object_data.max(1) as i16,
                    ent.age_ticks as f32 + partial_ticks,
                    &mut xv,
                    &mut xi,
                );
                if !xv.is_empty() {
                    // Exact vanilla `EntityXPOrb.java:47-59`: `+120` (+7 nibble) block-light boost
                    // clamped to 15, real world sky light `sl`, unshaded vibrant billboard.
                    let (xp_bl, xp_sl) = xp_orb_render_light(bl, sl);
                    entity_batches.push(
                        LitEntityBatch::translucent(
                            EntityBatchTexture::Extra(ExtraEntityTexture::ExperienceOrb),
                            xv,
                            xi,
                            xp_bl,
                            xp_sl,
                            false,
                        )
                        .with_unshaded(true),
                    );
                }
            }
            EntityKind::Painting { title, direction } => {
                // `EntityStore::spawn_painting` already stores the exact `EntityHanging` center
                // in `ent.x/y/z`, so render at center directly (never double-offset!).
                let art = valkyria_models::item_entities::PaintingArt::from_title_or_default(title);
                let facing =
                    valkyria_models::item_entities::HangingFacing::from_horizontal_index(*direction);
                let mut pv = Vec::new();
                let mut pi = Vec::new();
                valkyria_models::item_entities::build_painting_mesh_at_center(
                    p,
                    facing,
                    art,
                    [1.0, 1.0, 1.0, 1.0],
                    &mut pv,
                    &mut pi,
                );
                if !pv.is_empty() {
                    entity_batches.push(LitEntityBatch::opaque(
                        EntityBatchTexture::Extra(ExtraEntityTexture::Paintings),
                        pv,
                        pi,
                        bl,
                        sl,
                    ));
                }
            }
            EntityKind::Lightning => {
                // Exact vanilla `EntityLightningBolt` + `RenderLightningBolt.java:19-22`:
                // only render while `lightning_state >= 0`, untextured (solid white texel),
                // unlit/unshaded, additive blendFunc(770, 1).
                if ent.lightning_state >= 0 {
                    let mut lv = Vec::new();
                    let mut li = Vec::new();
                    build_lightning_bolt_mesh(p, ent.bolt_vertex, &mut lv, &mut li);
                    if !lv.is_empty() {
                        let wt = self.block_atlas.get("wool_colored_white");
                        let solid_uv = [0.5 * (wt.u0 + wt.u1), 0.5 * (wt.v0 + wt.v1)];
                        for v in &mut lv {
                            v.uv = solid_uv;
                        }
                        entity_batches.push(
                            LitEntityBatch::translucent(
                                EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas),
                                lv,
                                li,
                                15,
                                15,
                                true,
                            )
                            .with_additive(true)
                            .with_unshaded(true),
                        );
                    }
                }
            }
            _ => {}
        }
    }
}

/// Exact vanilla 1.8.9 `models/block/dragon_egg.json` (8 stacked tapered boxes) rendered for a
/// falling Dragon Egg (`EntityKind::Object(70)`, `block_id == 122`) centered horizontally at
/// `(pos[0], pos[2])` with bottom at `pos[1]`.
pub(super) fn append_falling_dragon_egg_mesh(
    pos: [f32; 3],
    tile_uv: [f32; 4],
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    const LAYERS: [([f32; 3], [f32; 3]); 8] = [
        ([6.0, 15.0, 6.0], [10.0, 16.0, 10.0]),
        ([5.0, 14.0, 5.0], [11.0, 15.0, 11.0]),
        ([5.0, 13.0, 5.0], [11.0, 14.0, 11.0]),
        ([3.0, 11.0, 3.0], [13.0, 13.0, 13.0]),
        ([2.0, 8.0, 2.0], [14.0, 11.0, 14.0]),
        ([1.0, 3.0, 1.0], [15.0, 8.0, 15.0]),
        ([2.0, 1.0, 2.0], [14.0, 3.0, 14.0]),
        ([3.0, 0.0, 3.0], [13.0, 1.0, 13.0]),
    ];
    let [tu0, tv0, tu1, tv1] = tile_uv;
    let du = tu1 - tu0;
    let dv = tv1 - tv0;
    let white = [1.0, 1.0, 1.0, 1.0];

    for (from, to) in LAYERS {
        let x0 = pos[0] - 0.5 + from[0] / 16.0;
        let x1 = pos[0] - 0.5 + to[0] / 16.0;
        let y0 = pos[1] + from[1] / 16.0;
        let y1 = pos[1] + to[1] / 16.0;
        let z0 = pos[2] - 0.5 + from[2] / 16.0;
        let z1 = pos[2] - 0.5 + to[2] / 16.0;

        let u_x0 = tu0 + du * (from[0] / 16.0);
        let u_x1 = tu0 + du * (to[0] / 16.0);
        let v_y0 = tv0 + dv * (1.0 - to[1] / 16.0);
        let v_y1 = tv0 + dv * (1.0 - from[1] / 16.0);
        let v_z0 = tv0 + dv * (from[2] / 16.0);
        let v_z1 = tv0 + dv * (to[2] / 16.0);

        let faces: [([[f32; 3]; 4], [[f32; 2]; 4], [f32; 3]); 6] = [
            // +Y Top
            (
                [[x0, y1, z1], [x1, y1, z1], [x1, y1, z0], [x0, y1, z0]],
                [[u_x0, v_z1], [u_x1, v_z1], [u_x1, v_z0], [u_x0, v_z0]],
                [0.0, 1.0, 0.0],
            ),
            // -Y Bottom
            (
                [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]],
                [[u_x0, v_z0], [u_x1, v_z0], [u_x1, v_z1], [u_x0, v_z1]],
                [0.0, -1.0, 0.0],
            ),
            // +Z South
            (
                [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]],
                [[u_x0, v_y1], [u_x1, v_y1], [u_x1, v_y0], [u_x0, v_y0]],
                [0.0, 0.0, 1.0],
            ),
            // -Z North
            (
                [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]],
                [[u_x0, v_y1], [u_x1, v_y1], [u_x1, v_y0], [u_x0, v_y0]],
                [0.0, 0.0, -1.0],
            ),
            // +X East
            (
                [[x1, y0, z1], [x1, y0, z0], [x1, y1, z0], [x1, y1, z1]],
                [[u_x0, v_y1], [u_x1, v_y1], [u_x1, v_y0], [u_x0, v_y0]],
                [1.0, 0.0, 0.0],
            ),
            // -X West
            (
                [[x0, y0, z0], [x0, y0, z1], [x0, y1, z1], [x0, y1, z0]],
                [[u_x0, v_y1], [u_x1, v_y1], [u_x1, v_y0], [u_x0, v_y0]],
                [-1.0, 0.0, 0.0],
            ),
        ];

        for (pts, uvs, normal) in faces {
            let base = verts.len() as u32;
            for k in 0..4 {
                verts.push(EntityVertex {
                    pos: pts[k],
                    uv: uvs[k],
                    normal,
                    color: white,
                });
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
}

