//! Omnidirectional steady-pose entity snapshot & retained GPU VRAM pack merger.
//!
//! Between 20 Hz Minecraft simulation ticks (and across 360° camera rotations in multiplayer hubs
//! and singleplayer bases), stationary ArmorStands, ItemFrames, Mobs, and remote Player static
//! body/head/leg/armor boxes are harvested once from the per-entity caches into:
//! - ONE persistent GPU VRAM `RetainedEntityBoxPack` (plain opaque + trailing glint armor boxes),
//! - ONE persistent GPU VRAM `RetainedLitEntityPack` (static ItemFrame / mob overlay CPU meshes),
//! - ONE contiguous L1-resident `Vec` of breathing arms (`breathing_players` & `breathing_undead`),
//! - ONE `dynamic_ids` list of only moving/burning/special entities.
//!
//! Steady frames skip the full `self.entities` HashMap scan, skip all 250+ invisible hologram
//! ArmorStands, copy zero static boxes on CPU, and upload zero static bytes over PCIe BAR, while
//! maintaining 100% bit-exact parity (`max_abs_diff == 0`) with the per-entity loop!

use super::GameSession;
use super::caches::*;
use super::render_entities::EntityLightSampler;
use valkyria_entities::EntityKind;
use valkyria_models::armor_layers::append_player_chestplate_arms_from_mats;
use valkyria_models::{
    EntityVertex, GpuEntityBoxInstance, GpuExtrudedItemInstance, pack_rgba8_unorm,
};
use valkyria_render::{
    EntityBatchTexture, ExtraEntityTexture, LitEntityBatch, RetainedEntityBoxPack, RetainedLitDraw,
    RetainedLitEntityPack, entity_box_layers,
};
use valkyria_world::FastHashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_STEADY_BOX_VER: AtomicU64 = AtomicU64::new(0x4000_0000_0000_0001);
static NEXT_STEADY_LIT_VER: AtomicU64 = AtomicU64::new(0x4000_0000_0000_0001);
static NEXT_MERGED_BOX_VER: AtomicU64 = AtomicU64::new(0x8000_0000_0000_0001);
static NEXT_MERGED_LIT_VER: AtomicU64 = AtomicU64::new(0x8000_0000_0000_0001);

impl GameSession {
    /// Builds `scache` once (after 1 warmup frame so per-entity caches are already populated) by
    /// classifying all non-item entities within exact vanilla `isInRangeToRenderDist` distance.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_steady_entities_snapshot(
        &self,
        scache: &mut CachedSteadyEntitiesState,
        skey: CachedSteadyEntitiesKey,
        active_cam_pos: [f32; 3],
        has_riding: bool,
        has_creeper_swell: bool,
        has_golem_rose: bool,
        has_saddled_pigs: bool,
        uploaded_skins_len: u32,
        uploaded_capes_len: u32,
        light_sampler: &mut EntityLightSampler<'_>,
        armor_stand_cache: &FastHashMap<i32, CachedArmorStandGpu>,
        frame_cache: &FastHashMap<i32, CachedItemFrameMesh>,
        mob_cache: &FastHashMap<i32, CachedMobGpu>,
        player_cache: &FastHashMap<i32, CachedPlayerGpu>,
    ) {
        scache.static_box_pack = None;
        scache.static_translucent.clear();
        scache.static_extruded.clear_instances();
        scache.static_extruded.active_order.clear();
        scache.static_lit_pack = None;
        scache.static_lit_dynamic.clear();
        scache.breathing_undead.clear();
        scache.breathing_players.clear();
        scache.breathing_skin_keys.clear();
        scache.dynamic_ids.clear();

        let mut static_opaque: Vec<GpuEntityBoxInstance> = Vec::with_capacity(512);
        let mut static_glint: Vec<GpuEntityBoxInstance> = Vec::with_capacity(256);
        let mut pack_skin_keys: Vec<u64> = Vec::new();
        let mut pack_skin_map: FastHashMap<u64, u32> = FastHashMap::default();
        let mut breathing_skin_map: FastHashMap<u64, u32> = FastHashMap::default();
        let mut intern_pack_skin = |sk: u64| -> u32 {
            *pack_skin_map.entry(sk).or_insert_with(|| {
                let idx = pack_skin_keys.len() as u32;
                pack_skin_keys.push(sk);
                idx
            })
        };

        // Grouped static non-enchanted CPU lit meshes -> ONE `RetainedLitEntityPack`.
        // Key: `(texture, bl, sl, translucent, additive, fullbright, unshaded)`.
        #[allow(clippy::type_complexity)]
        let mut lit_groups: Vec<(
            EntityBatchTexture,
            u8,
            u8,
            bool,
            bool,
            bool,
            bool,
            Vec<EntityVertex>,
            Vec<u32>,
        )> = Vec::new();
        let mut push_static_lit = |tex: EntityBatchTexture,
                                   bl: u8,
                                   sl: u8,
                                   translucent: bool,
                                   additive: bool,
                                   fullbright: bool,
                                   unshaded: bool,
                                   verts: &[EntityVertex],
                                   indices: &[u32]| {
            if verts.is_empty() || indices.is_empty() {
                return;
            }
            if let Some(g) = lit_groups.iter_mut().find(|g| {
                g.0 == tex
                    && g.1 == bl
                    && g.2 == sl
                    && g.3 == translucent
                    && g.4 == additive
                    && g.5 == fullbright
                    && g.6 == unshaded
            }) {
                let base = g.7.len() as u32;
                g.7.extend_from_slice(verts);
                g.8.extend(indices.iter().map(|&idx| idx + base));
            } else {
                lit_groups.push((
                    tex,
                    bl,
                    sl,
                    translucent,
                    additive,
                    fullbright,
                    unshaded,
                    verts.to_vec(),
                    indices.to_vec(),
                ));
            }
        };

        let mut min_margin = f32::INFINITY;
        for (_, ent) in self.entities.iter() {
            if ent.id == self.self_entity_id {
                continue;
            }
            if matches!(ent.kind, EntityKind::Item) {
                if !skey.items_handled_by_cache {
                    scache.dynamic_ids.push(ent.id);
                }
                continue;
            }
            // Invisible unequipped hologram ArmorStand -> zero geometry, never stored!
            if matches!(ent.kind, EntityKind::Object(78))
                && ent.invisible
                && !ent.burning
                && self.extended_entities.equipment(ent.id).is_none()
            {
                continue;
            }
            // Spectator hidden for non-spectators -> zero geometry, never stored!
            if matches!(ent.kind, EntityKind::Player { .. })
                && ent.is_spectator
                && self.gamemode != 3
            {
                continue;
            }

            let stationary_pos =
                ent.x == ent.prev_x && ent.y == ent.prev_y && ent.z == ent.prev_z;
            let p = [ent.x as f32, ent.y as f32, ent.z as f32];
            let dx = p[0] - active_cam_pos[0];
            let dy = p[1] - active_cam_pos[1];
            let dz = p[2] - active_cam_pos[2];
            let dist_sq = dx * dx + dy * dy + dz * dz;
            let ignore_frustum = matches!(
                ent.kind,
                EntityKind::Mob(53 | 63 | 64) | EntityKind::Object(200) | EntityKind::Lightning
            );
            let max_dist = if ignore_frustum || matches!(ent.kind, EntityKind::Mob(56)) {
                256.0_f32
            } else if matches!(ent.kind, EntityKind::Player { .. }) {
                128.0_f32
            } else {
                let avg_edge = ((ent.width * 2.0 + ent.height) * (1.0 / 3.0)).max(1.0);
                (avg_edge * 64.0).clamp(64.0, 192.0)
            };
            let max_render_dist_sq = max_dist * max_dist;
            if !stationary_pos {
                // Moving entity: pad distance margin slightly so it stays in `dynamic_ids` safely.
                let pad_dist = max_dist + 4.0;
                min_margin = min_margin.min((dist_sq.sqrt() - pad_dist).abs());
                if dist_sq <= pad_dist * pad_dist {
                    scache.dynamic_ids.push(ent.id);
                }
                continue;
            }
            min_margin = min_margin.min((dist_sq.sqrt() - max_dist).abs());
            if dist_sq > max_render_dist_sq {
                continue;
            }

            let ext_opt = if matches!(ent.kind, EntityKind::Object(78)) {
                None
            } else {
                self.extended_entities.state(ent.id)
            };
            let ent_death = ext_opt.map_or(0, |s| s.death_ticks);
            if ent.burning || ent.hurt_time > 0 || ent_death > 0 {
                scache.dynamic_ids.push(ent.id);
                continue;
            }

            match &ent.kind {
                EntityKind::Object(78) => {
                    if ent.yaw != ent.prev_yaw {
                        scache.dynamic_ids.push(ent.id);
                        continue;
                    }
                    let (bl, sl) = light_sampler.sample(p, ent.height.max(0.4), false);
                    let key = CachedArmorStandKey {
                        pos: [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()],
                        yaw: ent.yaw.to_bits(),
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
                    {
                        if !entry.opaque_boxes.is_empty() {
                            static_opaque.extend_from_slice(&entry.opaque_boxes);
                        }
                        for &(skin_key, fallback_alex, mut skin_box) in &entry.custom_skin_boxes {
                            let idx = intern_pack_skin(skin_key);
                            skin_box.set_tex_layer(entity_box_layers::encode_remote_skin(
                                idx,
                                fallback_alex,
                            ));
                            static_opaque.push(skin_box);
                        }
                        if !entry.glint_boxes.is_empty() {
                            static_glint.extend_from_slice(&entry.glint_boxes);
                        }
                        for &(bucket_key, inst) in &entry.extruded {
                            scache.static_extruded.push_instance(bucket_key, inst);
                        }
                        continue;
                    }
                    scache.dynamic_ids.push(ent.id);
                }
                EntityKind::Object(71) => {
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
                                self.uploaded_map_ids
                                    .contains(&unsigned)
                                    .then_some(unsigned)
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    };
                    let can_cache = item_id == 358
                        || mounted.is_none_or(|s| {
                            s.nbt.is_none()
                                || !matches!(item_id, 298..=301 | 373 | 397 | 401 | 402 | 425)
                        });
                    if can_cache {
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
                                1u64, // has_gpu_boxes == true
                                resolved_mid
                                    .map(|m| (m as u64).wrapping_add(1))
                                    .unwrap_or(0),
                            ] {
                                h ^= v;
                                h = h.wrapping_mul(0x100000001b3);
                            }
                            h
                        };
                        if let Some(entry) = frame_cache.get(&ent.id)
                            && entry.signature == frame_sig
                        {
                            let (bl, sl) = light_sampler.sample(p, ent.height.max(0.4), false);
                            if let Some((border_mesh_id, mut inst)) = entry.border_gpu_mesh {
                                inst.light_meta[0] = f32::from(bl.min(15));
                                inst.light_meta[1] = f32::from(sl.min(15));
                                scache
                                    .static_extruded
                                    .push_instance((border_mesh_id, true, false), inst);
                            } else if !entry.border_verts.is_empty() {
                                push_static_lit(
                                    EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas),
                                    bl,
                                    sl,
                                    false,
                                    false,
                                    false,
                                    false,
                                    &entry.border_verts,
                                    &entry.border_indices,
                                );
                            }
                            if let Some((bucket_key, mut inst)) = entry.mounted_gpu_extruded {
                                inst.light_meta[0] = f32::from(bl.min(15));
                                inst.light_meta[1] = f32::from(sl.min(15));
                                scache.static_extruded.push_instance(bucket_key, inst);
                            } else if let Some((tex, ref mv, ref mi, unshaded, enchanted)) =
                                entry.mounted
                            {
                                if enchanted {
                                    scache.static_lit_dynamic.push(CachedSteadyLitDynamic {
                                        texture: tex,
                                        verts: mv.clone(),
                                        indices: mi.clone(),
                                        bl,
                                        sl,
                                        unshaded,
                                        enchanted,
                                    });
                                } else {
                                    push_static_lit(
                                        tex, bl, sl, false, false, false, unshaded, mv, mi,
                                    );
                                }
                            }
                            continue;
                        }
                    }
                    scache.dynamic_ids.push(ent.id);
                }
                EntityKind::Mob(mob_type) => {
                    let stationary_pose = ent.yaw == ent.prev_yaw
                        && ent.pitch == ent.prev_pitch
                        && ent.head_yaw == ent.prev_head_yaw
                        && ent.render_yaw_offset == ent.prev_render_yaw_offset
                        && ent.limb_swing_amount == 0.0
                        && ent.prev_limb_swing_amount == 0.0
                        && ent.swing_progress == 0.0
                        && ent.prev_swing_progress == 0.0
                        && (*mob_type != 55
                            || ext_opt.is_none_or(|e| {
                                e.slime_squish_factor == e.slime_prev_squish_factor
                            }))
                        && (*mob_type != 91
                            || ext_opt.is_none_or(|e| e.sheep_eat_timer == 0))
                        && (*mob_type != 93
                            || ext_opt.is_none_or(|e| {
                                e.chicken_wing_rotation == e.chicken_prev_wing_rotation
                                    && e.chicken_dest_pos == e.chicken_prev_dest_pos
                            }));
                    let is_cacheable_mob = stationary_pose
                        && matches!(
                            *mob_type,
                            50 | 51 | 52 | 54 | 55 | 57 | 59 | 90 | 91 | 92 | 93 | 96 | 99 | 120
                        )
                        && !ent.invisible
                        && (!has_riding
                            || self.extended_entities.riding().vehicle_of(ent.id).is_none())
                        && match *mob_type {
                            50 => {
                                !ext_opt.and_then(|e| e.creeper()).is_some_and(|c| c.powered)
                                    && (!has_creeper_swell
                                        || !self.creeper_swell_ticks.contains_key(&ent.id))
                            }
                            51 => {
                                self.extended_entities.equipment(ent.id).is_none()
                                    && !ext_opt
                                        .and_then(|e| e.skeleton())
                                        .is_some_and(|sk| sk.is_wither())
                            }
                            54 => {
                                self.extended_entities.equipment(ent.id).is_none()
                                    && !ext_opt
                                        .and_then(|e| e.zombie())
                                        .is_some_and(|z| z.is_villager || z.is_converting)
                            }
                            57 => self.extended_entities.equipment(ent.id).is_none(),
                            52 | 59 => !ext_opt
                                .and_then(|e| e.spider())
                                .is_some_and(|s| s.climbing),
                            99 => {
                                (!has_golem_rose
                                    || self
                                        .golem_rose_ticks
                                        .get(&ent.id)
                                        .copied()
                                        .unwrap_or(0)
                                        == 0)
                                    && ext_opt.is_none_or(|e| {
                                        e.iron_golem_rose_timer == 0
                                            && e.iron_golem_attack_timer == 0
                                    })
                            }
                            _ => true,
                        };
                    if is_cacheable_mob {
                        let (bl, sl) = light_sampler.sample(p, ent.height.max(0.4), false);
                        let body_yaw_deg = ent.render_yaw_offset;
                        let head_yaw_deg = ent.head_yaw;
                        let head_pitch_deg = ent.pitch;
                        let limb_swing = ent.interpolated_limb_swing_for_age(0.0, ent.is_baby);
                        let extra_f32 = match *mob_type {
                            55 => ext_opt.map_or(0.0, |e| e.slime_squish_factor).to_bits(),
                            93 => ext_opt.map_or(0.0, |e| e.chicken_wing_flap(0.0)).to_bits(),
                            _ => 0,
                        };
                        let is_saddled = *mob_type == 90
                            && (ext_opt.and_then(|e| e.pig()).is_some_and(|pig| pig.saddled)
                                || (has_saddled_pigs && self.saddled_pigs.contains(&ent.id)));
                        let m_key = CachedMobKey {
                            mob_type: *mob_type,
                            pos: [p[0].to_bits(), p[1].to_bits(), p[2].to_bits()],
                            body_yaw: body_yaw_deg.to_bits(),
                            head_yaw: head_yaw_deg.to_bits(),
                            head_pitch: head_pitch_deg.to_bits(),
                            limb_swing: limb_swing.to_bits(),
                            limb_swing_amt: 0.0f32.to_bits(),
                            swing_progress: 0.0f32.to_bits(),
                            extra_f32,
                            flags: (ent.is_baby as u8)
                                | ((is_saddled as u8) << 1)
                                | ((ent.sneaking as u8) << 2),
                            bl,
                            sl,
                            ent_gen: ent.meta_gen,
                            meta_rev: ext_opt.map_or(0, |s| s.rev()),
                            equip_rev: self.extended_entities.entity_equip_rev(ent.id),
                        };
                        if let Some(entry) = mob_cache.get(&ent.id)
                            && entry.key == m_key
                        {
                            if !entry.opaque_boxes.is_empty() {
                                static_opaque.extend_from_slice(&entry.opaque_boxes);
                            }
                            if !entry.translucent_boxes.is_empty() {
                                scache
                                    .static_translucent
                                    .extend_from_slice(&entry.translucent_boxes);
                            }
                            if let Some(arms) = entry.undead_arms {
                                scache.breathing_undead.push((ent.age_ticks, arms));
                            }
                            for cb in &entry.cpu_batches {
                                push_static_lit(
                                    cb.texture,
                                    cb.bl,
                                    cb.sl,
                                    cb.translucent,
                                    cb.additive,
                                    cb.fullbright,
                                    cb.unshaded,
                                    &cb.verts,
                                    &cb.indices,
                                );
                            }
                            continue;
                        }
                    }
                    scache.dynamic_ids.push(ent.id);
                }
                EntityKind::Player { uuid, .. } => {
                    // Animated capes and distance-dependent skin layers must follow the dynamic path.
                    let key = super::render_items::skin_key_from_uuid(*uuid);
                    let dynamic = self.uploaded_cape_keys.contains(&key) ||
                        (self.extras.skin_depth > 0. && !self.extras.local_layers_only && self.uploaded_skin_keys.contains(&key));
                    let stationary_player = !dynamic && !ent.invisible
                        && !ent.is_spectator
                        && ent.sleeping_bed_pos.is_none()
                        && !ent.using_item
                        && ent.yaw == ent.prev_yaw
                        && ent.pitch == ent.prev_pitch
                        && ent.head_yaw == ent.prev_head_yaw
                        && ent.render_yaw_offset == ent.prev_render_yaw_offset
                        && ent.limb_swing_amount == 0.0
                        && ent.prev_limb_swing_amount == 0.0
                        && ent.swing_progress == 0.0
                        && ent.prev_swing_progress == 0.0
                        && (!has_riding
                            || self.extended_entities.riding().vehicle_of(ent.id).is_none())
                        && ext_opt.is_none_or(|s| s.stuck_arrow_count == 0);
                    if stationary_player {
                        let (bl, sl) = light_sampler.sample(p, ent.height.max(0.4), false);
                        let p_eff = if ent.sneaking {
                            [p[0], p[1] - 0.125, p[2]]
                        } else {
                            p
                        };
                        let p_key = CachedPlayerKey {
                            flash: pack_rgba8_unorm([0.0; 4]),
                            pos: [p_eff[0].to_bits(), p_eff[1].to_bits(), p_eff[2].to_bits()],
                            body_yaw: ent.render_yaw_offset.to_bits(),
                            head_yaw: ent.head_yaw.to_bits(),
                            head_pitch: ent.pitch.to_bits(),
                            limb_swing: ent.limb_swing.to_bits(),
                            limb_swing_amt: 0.0f32.to_bits(),
                            flags: ent.sneaking as u8,
                            bl,
                            sl,
                            ent_gen: ent.meta_gen,
                            meta_rev: ext_opt.map_or(0, |s| s.rev()),
                            equip_rev: self.extended_entities.entity_equip_rev(ent.id),
                            uploaded_skins_len,
                            uploaded_capes_len,
                        };
                        if let Some(entry) = player_cache.get(&ent.id)
                            && entry.key == p_key
                        {
                            let start_idx = static_opaque.len();
                            static_opaque.extend_from_slice(&entry.static_opaque);
                            if let Some((sk, slim)) = entry.remote_skin {
                                let idx = intern_pack_skin(sk);
                                let layer = entity_box_layers::encode_remote_skin(idx, slim);
                                for inst in &mut static_opaque
                                    [start_idx..start_idx + entry.static_body_box_count as usize]
                                {
                                    inst.set_tex_layer(layer);
                                }
                            }
                            for &(skin_key, fallback_alex, mut skin_box) in &entry.custom_head_boxes
                            {
                                let idx = intern_pack_skin(skin_key);
                                skin_box.set_tex_layer(entity_box_layers::encode_remote_skin(
                                    idx,
                                    fallback_alex,
                                ));
                                static_opaque.push(skin_box);
                            }
                            if !entry.static_glint.is_empty() {
                                static_glint.extend_from_slice(&entry.static_glint);
                            }
                            let mut arm_pose = entry.arm_pose;
                            if let Some((sk, slim)) = entry.remote_skin {
                                let b_idx = *breathing_skin_map.entry(sk).or_insert_with(|| {
                                    let i = scache.breathing_skin_keys.len() as u32;
                                    scache.breathing_skin_keys.push(sk);
                                    i
                                });
                                arm_pose.tex_layer =
                                    entity_box_layers::encode_remote_skin(b_idx, slim);
                            }
                            scache.breathing_players.push(CachedSteadyBreathingPlayer {
                                age_ticks: ent.age_ticks,
                                bl,
                                sl,
                                arm_pose,
                                chestplate_arms: entry.chestplate_arms,
                                held_item: entry.held_item,
                            });
                            continue;
                        }
                    }
                    scache.dynamic_ids.push(ent.id);
                }
                _ => {
                    scache.dynamic_ids.push(ent.id);
                }
            }
        }

        // Sort breathing arrays by `age_ticks` once at snapshot build time so `replay`'s
        // 1-slot `last_sway` cache hits 100% of players/undead sharing an age!
        if scache.breathing_undead.len() > 1 {
            scache.breathing_undead.sort_unstable_by_key(|&(age, _)| age);
        }
        if scache.breathing_players.len() > 1 {
            scache.breathing_players.sort_unstable_by_key(|bp| {
                (bp.age_ticks, bp.held_item.map(|h| h.bucket_key))
            });
        }

        // Finalize static extruded active bucket list
        for (i, (_, insts)) in scache.static_extruded.buckets.iter().enumerate() {
            if !insts.is_empty() {
                scache.static_extruded.active_order.push(i as u16);
            }
        }

        // Finalize GPU-retained static entity box pack `[plain_opaque..., glint_armor...]`
        let glint_count = static_glint.len() as u32;
        if !static_opaque.is_empty() || !static_glint.is_empty() {
            static_opaque.extend_from_slice(&static_glint);
            let ver = NEXT_STEADY_BOX_VER.fetch_add(1, Ordering::Relaxed);
            scache.static_box_pack = Some(RetainedEntityBoxPack {
                version: ver,
                boxes: Arc::new(static_opaque),
                glint_count,
                skin_keys: Arc::new(pack_skin_keys),
            });
        }

        // Finalize GPU-retained static entity lit pack (ItemFrame borders/maps, mob overlays)
        if !lit_groups.is_empty() {
            let total_v: usize = lit_groups.iter().map(|g| g.7.len()).sum();
            let total_i: usize = lit_groups.iter().map(|g| g.8.len()).sum();
            let mut flat_verts = Vec::with_capacity(total_v);
            let mut flat_indices = Vec::with_capacity(total_i);
            let mut draws = Vec::with_capacity(lit_groups.len());
            for (tex, bl, sl, translucent, additive, fullbright, unshaded, gv, gi) in lit_groups {
                let v_off = flat_verts.len() as i32;
                let first_index = flat_indices.len() as u32;
                let index_count = gi.len() as u32;
                flat_verts.extend_from_slice(&gv);
                flat_indices.extend_from_slice(&gi);
                draws.push(RetainedLitDraw {
                    texture: tex,
                    block_light: bl,
                    sky_light: sl,
                    translucent,
                    additive,
                    fullbright,
                    unshaded,
                    first_index,
                    index_count,
                    vertex_offset: v_off,
                });
            }
            let ver = NEXT_STEADY_LIT_VER.fetch_add(1, Ordering::Relaxed);
            scache.static_lit_pack = Some(RetainedLitEntityPack {
                version: ver,
                verts: Arc::new(flat_verts),
                indices: Arc::new(flat_indices),
                draws: Arc::new(draws),
            });
        }

        scache.key = Some(skey);
        scache.built_cam_pos = active_cam_pos;
        scache.valid_radius_sq = if min_margin.is_finite() {
            min_margin * min_margin
        } else {
            f32::INFINITY
        };
    }

    /// Replays all dynamic per-frame components of `scache` (translucent static mob gel, static
    /// extruded instances, breathing arms + held items for steady Players and Undead mobs, and any
    /// enchanted static ItemFrame batches) in tight contiguous loops with zero `self.entities` probes!
    #[allow(clippy::too_many_arguments)]
    pub(super) fn replay_steady_entities_snapshot(
        scache: &CachedSteadyEntitiesState,
        partial_ticks: f32,
        gb: &mut GpuEntityBoxOut<'_>,
        skin_key_to_slot: &mut FastHashMap<u64, u32>,
        extruded_buckets: &mut ExtrudedBucketScratch,
        recycled_bufs: &mut Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
        entity_batches: &mut Vec<LitEntityBatch>,
    ) {
        if !scache.static_translucent.is_empty() {
            gb.translucent.extend_from_slice(&scache.static_translucent);
        }
        for &idx in &scache.static_extruded.active_order {
            let (bkey, ref insts) = scache.static_extruded.buckets[idx as usize];
            extruded_buckets.bucket_vec_mut(bkey).extend_from_slice(insts);
        }
        for dl in &scache.static_lit_dynamic {
            append_cached_opaque_lit_slice(
                entity_batches,
                recycled_bufs,
                dl.texture,
                &dl.verts,
                &dl.indices,
                dl.bl,
                dl.sl,
                dl.unshaded,
                dl.enchanted,
                None,
            );
        }
        let mut last_sway: Option<(u32, f32, f32, f32)> = None;
        let mut get_sway = |age_ticks: u32| -> (f32, f32, f32) {
            if let Some((prev_age, sz, cz, sx)) = last_sway
                && prev_age == age_ticks
            {
                return (sz, cz, sx);
            }
            let (sz, cz, sx) = valkyria_models::mobs::player::CachedPlayerArmPose::compute_arm_sway(
                age_ticks as f32 + partial_ticks,
            );
            last_sway = Some((age_ticks, sz, cz, sx));
            (sz, cz, sx)
        };
        if !scache.breathing_undead.is_empty() {
            gb.opaque.reserve(scache.breathing_undead.len() * 2);
            for &(age_ticks, arms) in &scache.breathing_undead {
                let (sz, cz, sx) = get_sway(age_ticks);
                arms.append_dynamic_arms_with_sway(sz, cz, sx, gb.opaque);
            }
        }
        if !scache.breathing_players.is_empty() {
            let skin_base_off = gb.skin_keys.len() as u32;
            if !scache.breathing_skin_keys.is_empty() {
                gb.skin_keys.extend_from_slice(&scache.breathing_skin_keys);
                if !scache.dynamic_ids.is_empty() {
                    for (i, &sk) in scache.breathing_skin_keys.iter().enumerate() {
                        skin_key_to_slot.entry(sk).or_insert(skin_base_off + i as u32);
                    }
                }
            }
            gb.opaque.reserve(scache.breathing_players.len() * 4);
            for bp in &scache.breathing_players {
                let (sz, cz, sx) = get_sway(bp.age_ticks);
                let mut arm_pose = bp.arm_pose;
                if skin_base_off > 0
                    && (arm_pose.tex_layer & entity_box_layers::SKIN_KEY_FLAG) != 0
                {
                    let idx = (arm_pose.tex_layer & entity_box_layers::SKIN_INDEX_MASK)
                        + skin_base_off;
                    let slim =
                        (arm_pose.tex_layer & entity_box_layers::SKIN_FALLBACK_ALEX_FLAG) != 0;
                    arm_pose.tex_layer = entity_box_layers::encode_remote_skin(idx, slim);
                }
                let (right_arm, armor_rarm, armor_larm) =
                    arm_pose.append_dynamic_arms_with_sway(sz, cz, sx, gb.opaque);
                if let Some(ca) = bp.chestplate_arms {
                    if ca.has_glint {
                        append_player_chestplate_arms_from_mats(
                            armor_rarm,
                            armor_larm,
                            ca.color_u32,
                            ca.overlay_u32,
                            bp.bl,
                            bp.sl,
                            ca.tex_layer,
                            None,
                            64,
                            gb.glint_armor,
                        );
                        if let Some(ov_tex) = ca.leather_overlay_layer {
                            append_player_chestplate_arms_from_mats(
                                armor_rarm,
                                armor_larm,
                                pack_rgba8_unorm([1.0; 4]),
                                ca.overlay_u32,
                                bp.bl,
                                bp.sl,
                                ov_tex,
                                None,
                                64,
                                gb.opaque,
                            );
                        }
                    } else {
                        append_player_chestplate_arms_from_mats(
                            armor_rarm,
                            armor_larm,
                            ca.color_u32,
                            ca.overlay_u32,
                            bp.bl,
                            bp.sl,
                            ca.tex_layer,
                            ca.leather_overlay_layer,
                            64,
                            gb.opaque,
                        );
                    }
                }
                if let Some(held) = bp.held_item {
                    let full_mat = arm_pose.held_item_layer_matrix(right_arm) * held.local_mat;
                    extruded_buckets.push_instance(
                        held.bucket_key,
                        GpuExtrudedItemInstance::from_transform(
                            full_mat,
                            held.base_color,
                            held.overlay_color,
                            bp.bl,
                            bp.sl,
                        ),
                    );
                }
            }
        }
    }

    /// Combines the steady-entity `RetainedEntityBoxPack` with any TileEntity `RetainedEntityBoxPack`
    /// (zero-copy via `merged_retained_boxes` when both versions match; expands into dynamic slices
    /// cleanly for legacy callers with `retained_entity_boxes == None`).
    pub(super) fn merge_or_expand_steady_retained_boxes(
        &self,
        steady_pack: RetainedEntityBoxPack,
        gb: &mut GpuEntityBoxOut<'_>,
        skin_key_to_slot: &mut FastHashMap<u64, u32>,
    ) {
        if let Some(ret_slot) = gb.retained_entity_boxes.as_deref_mut() {
            match ret_slot.take() {
                None => {
                    *ret_slot = Some(steady_pack);
                }
                Some(te_pack) => {
                    let key = (te_pack.version, steady_pack.version);
                    let mut cache = self.caches.merged_retained_boxes.borrow_mut();
                    if cache.versions == key
                        && let Some(ref merged) = cache.pack
                    {
                        *ret_slot = Some(merged.clone());
                        return;
                    }
                    let te_glint = te_pack.glint_count.min(te_pack.boxes.len() as u32) as usize;
                    let te_plain = te_pack.boxes.len() - te_glint;
                    let st_glint =
                        steady_pack.glint_count.min(steady_pack.boxes.len() as u32) as usize;
                    let st_plain = steady_pack.boxes.len() - st_glint;
                    let mut boxes = Vec::with_capacity(te_pack.boxes.len() + steady_pack.boxes.len());
                    let mut skin_keys =
                        Vec::with_capacity(te_pack.skin_keys.len() + steady_pack.skin_keys.len());
                    skin_keys.extend_from_slice(&te_pack.skin_keys);
                    let skin_off = skin_keys.len() as u32;
                    skin_keys.extend_from_slice(&steady_pack.skin_keys);

                    let push_with_skin_off = |dst: &mut Vec<GpuEntityBoxInstance>,
                                              src: &[GpuEntityBoxInstance],
                                              off: u32| {
                        let start = dst.len();
                        dst.extend_from_slice(src);
                        if off > 0 {
                            for b in &mut dst[start..] {
                                let raw = b.tex_layer();
                                if (raw & entity_box_layers::SKIN_KEY_FLAG) != 0 {
                                    let idx = (raw & entity_box_layers::SKIN_INDEX_MASK) + off;
                                    let alex =
                                        (raw & entity_box_layers::SKIN_FALLBACK_ALEX_FLAG) != 0;
                                    b.set_tex_layer(entity_box_layers::encode_remote_skin(
                                        idx, alex,
                                    ));
                                }
                            }
                        }
                    };
                    // Layout: `[te_plain..., steady_plain..., te_glint..., steady_glint...]`
                    boxes.extend_from_slice(&te_pack.boxes[..te_plain]);
                    push_with_skin_off(&mut boxes, &steady_pack.boxes[..st_plain], skin_off);
                    boxes.extend_from_slice(&te_pack.boxes[te_plain..]);
                    push_with_skin_off(&mut boxes, &steady_pack.boxes[st_plain..], skin_off);
                    let merged = RetainedEntityBoxPack {
                        version: NEXT_MERGED_BOX_VER.fetch_add(1, Ordering::Relaxed),
                        boxes: Arc::new(boxes),
                        glint_count: (te_glint + st_glint) as u32,
                        skin_keys: Arc::new(skin_keys),
                    };
                    cache.versions = key;
                    cache.pack = Some(merged.clone());
                    *ret_slot = Some(merged);
                }
            }
        } else {
            // Non-retained caller fallback: expand straight into dynamic `gb.opaque` / `gb.glint_armor`.
            let st_glint = steady_pack.glint_count.min(steady_pack.boxes.len() as u32) as usize;
            let st_plain = steady_pack.boxes.len() - st_glint;
            let remapped_start = gb.opaque.len();
            gb.opaque.extend_from_slice(&steady_pack.boxes[..st_plain]);
            if !steady_pack.skin_keys.is_empty() {
                for b in &mut gb.opaque[remapped_start..] {
                    let raw = b.tex_layer();
                    if (raw & entity_box_layers::SKIN_KEY_FLAG) != 0 {
                        let old_idx = (raw & entity_box_layers::SKIN_INDEX_MASK) as usize;
                        if let Some(&sk) = steady_pack.skin_keys.get(old_idx) {
                            let alex = (raw & entity_box_layers::SKIN_FALLBACK_ALEX_FLAG) != 0;
                            let new_idx = *skin_key_to_slot.entry(sk).or_insert_with(|| {
                                let i = gb.skin_keys.len() as u32;
                                gb.skin_keys.push(sk);
                                i
                            });
                            b.set_tex_layer(entity_box_layers::encode_remote_skin(new_idx, alex));
                        }
                    }
                }
            }
            if st_glint > 0 {
                gb.glint_armor
                    .extend_from_slice(&steady_pack.boxes[st_plain..]);
            }
        }
    }

    /// Combines the steady-entity `RetainedLitEntityPack` with any TileEntity `RetainedLitEntityPack`
    /// (zero-copy via `merged_retained_lit` when both versions match; expands into `entity_batches`
    /// cleanly for legacy callers with `retained_lit_entities == None`).
    pub(super) fn merge_or_expand_steady_retained_lit(
        &self,
        steady_lit: RetainedLitEntityPack,
        gb: &mut GpuEntityBoxOut<'_>,
        recycled_bufs: &mut Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
        entity_batches: &mut Vec<LitEntityBatch>,
    ) {
        if let Some(ret_slot) = gb.retained_lit_entities.as_deref_mut() {
            match ret_slot.take() {
                None => {
                    *ret_slot = Some(steady_lit);
                }
                Some(te_lit) => {
                    let key = (te_lit.version, steady_lit.version);
                    let mut cache = self.caches.merged_retained_lit.borrow_mut();
                    if cache.versions == key
                        && let Some(ref merged) = cache.pack
                    {
                        *ret_slot = Some(merged.clone());
                        return;
                    }
                    let mut verts = Vec::with_capacity(te_lit.verts.len() + steady_lit.verts.len());
                    let mut indices =
                        Vec::with_capacity(te_lit.indices.len() + steady_lit.indices.len());
                    let mut draws = Vec::with_capacity(te_lit.draws.len() + steady_lit.draws.len());
                    verts.extend_from_slice(&te_lit.verts);
                    indices.extend_from_slice(&te_lit.indices);
                    draws.extend_from_slice(&te_lit.draws);
                    let v_base = te_lit.verts.len() as i32;
                    let i_base = te_lit.indices.len() as u32;
                    verts.extend_from_slice(&steady_lit.verts);
                    indices.extend_from_slice(&steady_lit.indices);
                    for d in steady_lit.draws.iter() {
                        draws.push(RetainedLitDraw {
                            first_index: d.first_index + i_base,
                            vertex_offset: d.vertex_offset + v_base,
                            ..*d
                        });
                    }
                    let merged = RetainedLitEntityPack {
                        version: NEXT_MERGED_LIT_VER.fetch_add(1, Ordering::Relaxed),
                        verts: Arc::new(verts),
                        indices: Arc::new(indices),
                        draws: Arc::new(draws),
                    };
                    cache.versions = key;
                    cache.pack = Some(merged.clone());
                    *ret_slot = Some(merged);
                }
            }
        } else {
            // Non-retained caller fallback: expand each draw into `entity_batches`.
            for d in steady_lit.draws.iter() {
                let i_start = d.first_index as usize;
                let i_end = i_start + d.index_count as usize;
                let v_off = d.vertex_offset as usize;
                let max_local = steady_lit.indices[i_start..i_end]
                    .iter()
                    .copied()
                    .max()
                    .map_or(0, |m| m as usize + 1);
                let v_slice = &steady_lit.verts[v_off..v_off + max_local];
                let i_slice = &steady_lit.indices[i_start..i_end];
                if !d.translucent && !d.additive && !d.fullbright {
                    append_cached_opaque_lit_slice(
                        entity_batches,
                        recycled_bufs,
                        d.texture,
                        v_slice,
                        i_slice,
                        d.block_light,
                        d.sky_light,
                        d.unshaded,
                        false,
                        None,
                    );
                } else {
                    let mut batch = if d.translucent {
                        LitEntityBatch::translucent(
                            d.texture,
                            v_slice.to_vec(),
                            i_slice.to_vec(),
                            d.block_light,
                            d.sky_light,
                            d.fullbright,
                        )
                    } else {
                        let mut b = LitEntityBatch::opaque(
                            d.texture,
                            v_slice.to_vec(),
                            i_slice.to_vec(),
                            d.block_light,
                            d.sky_light,
                        );
                        b.fullbright = d.fullbright;
                        b
                    };
                    batch = batch.with_additive(d.additive).with_unshaded(d.unshaded);
                    entity_batches.push(batch);
                }
            }
        }
    }
}
