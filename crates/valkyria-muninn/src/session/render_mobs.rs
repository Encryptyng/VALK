//! Living mob Pass 3 entity batch builder (`EntityKind::Mob`).


use crate::item_icons::potion_tint;
use valkyria_entities::{EntityKind, TrackedEntity};
use valkyria_models::{EntityVertex, MobTextureKey, PlayerAnimState};
use valkyria_models::armor_layers::{
    ArmorPieceSpec, ArmorTier, ArmorWearerKind, append_armor_layer_box_instances,
};
use valkyria_models::extra_mobs::{
    HorseVisualFlags, build_bat_mesh_with_death, build_ender_dragon_mesh, build_guardian_mesh_full,
    build_horse_armor_mesh, build_horse_markings_mesh, build_horse_mesh_with_flags,
    build_iron_golem_mesh_with_rose_ex, build_ocelot_mesh_full, build_rabbit_mesh_with_jump,
    build_witch_mesh_ex, build_wither_mesh_ex,
};
use valkyria_models::held_item_3d::ThirdPersonHolder;
use valkyria_models::mob_layers::{
    build_enderman_eyes_mesh_ex, build_enderman_held_block_mesh_ex,
    build_iron_golem_flower_mesh_ex, build_mooshroom_mushrooms_mesh_ex, build_pig_saddle_mesh_ex,
    build_spider_eyes_mesh_ex,
};
use valkyria_models::mobs::{
    CachedUndeadArmPose, MobVariantVisual, append_mob_box_instances,
    append_sheep_wool_box_instances, append_slime_gel_box_instances,
    append_undead_biped_static_and_arm_pose, append_wither_skeleton_box_instances,
    build_creeper_armor_layer_mesh, build_enderman_mesh_with_state_ex, build_mob_mesh_with_variant,
    build_sheep_wool_layer_mesh_ex, build_slime_gel_mesh_with_variant,
    build_wither_skeleton_mesh_ex, build_wolf_collar_layer_mesh_ex, build_wolf_mesh_full,
    sheep_dye_rgb,
};
use valkyria_models::wave5_layers::{
    build_ender_dragon_death_beams_mesh, build_ender_dragon_eyes_mesh, build_snowman_head_mesh_ex,
    build_witch_held_item_mesh_ex, build_wither_aura_mesh_full, build_zombie_villager_mesh_ex,
};
use valkyria_nbt::ItemStack;
use valkyria_render::{EntityBatchTexture, ExtraEntityTexture, LitEntityBatch, entity_box_layers};
use valkyria_world::wave6_mechanics::{is_name_tag_rainbow_sheep, is_name_tag_upside_down};
use super::GameSession;
use valkyria_physics::vehicles::wrap_angle_to_180_float as wrap_deg_180;
use super::tick_gameplay::apply_spider_climbing_cadence;

use super::caches::*;
use super::render_entities::*;
use super::render_objects::*;

impl GameSession {
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn append_remote_mob_entity(
        &self,
        ent: &TrackedEntity,
        mob_type: &u8,
        p: [f32; 3],
        ext_opt: Option<&valkyria_entities::living_state::EntityExtendedState>,
        partial_ticks: f32,
        time_ticks: f32,
        bl: u8,
        sl: u8,
        ent_death: f32,
        overlay: [f32; 4],
        has_riding: bool,
        has_creeper_swell: bool,
        has_golem_rose: bool,
        has_saddled_pigs: bool,
        gpu_boxes: &mut Option<&mut GpuEntityBoxOut<'_>>,
        mob_cache: &mut valkyria_world::FastHashMap<i32, CachedMobGpu>,
        tp_extruded_gpu_cache: &mut valkyria_world::FastHashMap<(i16, i16, u8), (u32, bool, [f32; 4], [f32; 4])>,
        skin_key_to_slot: &mut valkyria_world::FastHashMap<u64, u32>,
        extruded_buckets: &mut ExtrudedBucketScratch,
        recycled_bufs: &mut Option<&mut Vec<(Vec<EntityVertex>, Vec<u32>)>>,
        entity_batches: &mut Vec<LitEntityBatch>,
    ) {
        let is_cacheable_mob = gpu_boxes.is_some()
            && matches!(
                *mob_type,
                50 | 51 | 52 | 54 | 55 | 57 | 59 | 90 | 91 | 92 | 93 | 96 | 99 | 120
            )
            && !ent.invisible
            && ent.hurt_time == 0
            && ent_death <= 0.0
            && (!has_riding || self.extended_entities.riding().vehicle_of(ent.id).is_none())
            && match *mob_type {
                50 => {
                    !ext_opt.and_then(|e| e.creeper()).is_some_and(|c| c.powered)
                        && (!has_creeper_swell
                            || !self.creeper_swell_ticks.contains_key(&ent.id))
                }
                51 => {
                    self.extended_entities.equipment(ent.id).is_none()
                        && !ext_opt.and_then(|e| e.skeleton()).is_some_and(|sk| sk.is_wither())
                }
                54 => {
                    self.extended_entities.equipment(ent.id).is_none()
                        && !ext_opt
                            .and_then(|e| e.zombie())
                            .is_some_and(|z| z.is_villager || z.is_converting)
                }
                57 => self.extended_entities.equipment(ent.id).is_none(),
                52 | 59 => {
                    !ext_opt.and_then(|e| e.spider()).is_some_and(|s| s.climbing)
                }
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
        let mob_cache_key = if is_cacheable_mob {
            let body_yaw_deg = ent.interpolated_render_yaw_offset(partial_ticks);
            let head_yaw_deg = ent.interpolated_head_yaw(partial_ticks);
            let mut head_pitch_deg = ent.interpolated_pitch(partial_ticks);
            let limb_swing =
                ent.interpolated_limb_swing_for_age(partial_ticks, ent.is_baby);
            let limb_swing_amt = ent.interpolated_limb_swing_amount(partial_ticks);
            let swing_progress = ent.interpolated_swing_progress(partial_ticks);
            let extra_f32 = match *mob_type {
                55 => ext_opt
                    .map(|e| e.interpolated_slime_squish(partial_ticks))
                    .unwrap_or(0.0)
                    .to_bits(),
                91 => {
                    if let Some((y_drop, pitch_rad)) =
                        ext_opt.and_then(|e| e.sheep_eat_head_pose(partial_ticks))
                    {
                        head_pitch_deg = pitch_rad.to_degrees();
                        y_drop.to_bits()
                    } else {
                        0
                    }
                }
                93 => ext_opt
                    .map(|e| e.chicken_wing_flap(partial_ticks))
                    .unwrap_or(0.0)
                    .to_bits(),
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
                limb_swing_amt: limb_swing_amt.to_bits(),
                swing_progress: swing_progress.to_bits(),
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
                && let Some(gb) = gpu_boxes.as_deref_mut()
            {
                if !entry.opaque_boxes.is_empty() {
                    gb.opaque.extend_from_slice(&entry.opaque_boxes);
                }
                if let Some(arms) = entry.undead_arms {
                    arms.append_dynamic_arms(ent.age_ticks as f32 + partial_ticks, gb.opaque);
                }
                if !entry.translucent_boxes.is_empty() {
                    gb.translucent.extend_from_slice(&entry.translucent_boxes);
                }
                for cb in &entry.cpu_batches {
                    if !cb.translucent && !cb.fullbright && !cb.additive {
                        append_cached_opaque_lit_slice(
                            entity_batches,
                            recycled_bufs,
                            cb.texture,
                            &cb.verts,
                            &cb.indices,
                            cb.bl,
                            cb.sl,
                            cb.unshaded,
                            false,
                            None,
                        );
                    } else {
                        let coalesced = if let Some(prev) = entity_batches.last_mut()
                            && prev.translucent == cb.translucent
                            && prev.additive == cb.additive
                            && prev.fullbright == cb.fullbright
                            && prev.texture == cb.texture
                            && prev.block_light == cb.bl
                            && prev.sky_light == cb.sl
                            && !prev.no_fog
                            && prev.unshaded == cb.unshaded
                            && prev.overlay_color == [0.0; 4]
                            && !prev.enchanted
                            && !prev.cull_backface
                            && prev.destroy_stage.is_none()
                        {
                            let base_v = prev.verts.len() as u32;
                            prev.verts.extend_from_slice(&cb.verts);
                            if base_v == 0 {
                                prev.indices.extend_from_slice(&cb.indices);
                            } else {
                                prev.indices.reserve(cb.indices.len());
                                for &idx in &cb.indices {
                                    prev.indices.push(idx + base_v);
                                }
                            }
                            true
                        } else {
                            false
                        };
                        if !coalesced {
                            let (mut v, mut i) = recycled_bufs
                                .as_deref_mut()
                                .and_then(|pool| pool.pop())
                                .unwrap_or_else(|| {
                                    (
                                        Vec::with_capacity(cb.verts.len()),
                                        Vec::with_capacity(cb.indices.len()),
                                    )
                                });
                            v.clear();
                            i.clear();
                            v.extend_from_slice(&cb.verts);
                            i.extend_from_slice(&cb.indices);
                            entity_batches.push(
                                LitEntityBatch::translucent(
                                    cb.texture,
                                    v,
                                    i,
                                    cb.bl,
                                    cb.sl,
                                    cb.fullbright,
                                )
                                .with_unshaded(cb.unshaded)
                                .with_additive(cb.additive),
                            );
                        }
                    }
                }
                return;
            }
            Some(m_key)
        } else {
            None
        };
        let mob_rec_starts = if mob_cache_key.is_some()
            && let Some(gb) = gpu_boxes.as_deref()
        {
            Some((gb.opaque.len(), gb.translucent.len(), entity_batches.len()))
        } else {
            None
        };
        let equip = self.extended_entities.equipment(ent.id);
        let is_wither_skeleton = *mob_type == 51
            && ext_opt.and_then(|s| s.skeleton()).is_some_and(|sk| sk.is_wither());
        // Pure vanilla 1.8.9: Skeleton held equipment comes strictly from `S04 EntityEquipment`
        // (no fabricated default bow if server intentionally spawned an unarmed skeleton).
        let effective_held: Option<&ItemStack> = equip
            .and_then(|eq| eq.slots[0].as_ref())
            .filter(|st| st.item_id > 0);
        let ent_held_id = effective_held.map(|s| s.item_id).unwrap_or(0);
        let aimed_bow = (ent.using_item && ent_held_id == 261)
            || (*mob_type == 51 && ent_held_id == 261);
        let vehicle_id = if has_riding {
            self.extended_entities.riding().vehicle_of(ent.id)
        } else {
            None
        };
        let ent_riding = vehicle_id.is_some();
        let raw_head_yaw = ent.interpolated_head_yaw(partial_ticks);
        let (body_yaw_deg, head_yaw_deg) = if let Some(mount_id) = vehicle_id
            && let Some(mount) = self.entities.get(mount_id)
            && matches!(mount.kind, EntityKind::Mob(_) | EntityKind::Player { .. })
        {
            let vy = mount.interpolated_render_yaw_offset(partial_ticks);
            let clamped = wrap_deg_180(raw_head_yaw - vy).clamp(-85.0, 85.0);
            let mut body = raw_head_yaw - clamped;
            if clamped * clamped > 2500.0 {
                body += clamped * 0.2;
            }
            (body, raw_head_yaw)
        } else {
            (ent.interpolated_render_yaw_offset(partial_ticks), raw_head_yaw)
        };
        let zombie_convert_jitter = if *mob_type == 54
            && ext_opt.and_then(|e| e.zombie()).is_some_and(|z| z.is_converting)
        {
            // Exact vanilla `RenderZombie.rotateCorpse` (`RenderZombie.java:71-73`):
            // villager zombie curing shake uses integer `ticksExisted`: `cos(ticksExisted * 3.25) * PI * 0.25`.
            ((f64::from(ent.age_ticks) * 3.25).cos()
                * std::f64::consts::PI
                * 0.25) as f32
        } else {
            0.0
        };
        let body_yaw_deg = body_yaw_deg + zombie_convert_jitter;
        let head_yaw_deg = head_yaw_deg + zombie_convert_jitter;
        let is_wolf_sitting =
            *mob_type == 95 && ext_opt.and_then(|e| e.wolf()).is_some_and(|w| w.sitting);
        let limb_swing_amount = ent.interpolated_limb_swing_amount(partial_ticks);
        let mut anim = PlayerAnimState {
            limb_swing: ent.interpolated_limb_swing_for_age(partial_ticks, ent.is_baby),
            limb_swing_amount,
            age_in_ticks: ent.age_ticks as f32 + partial_ticks,
            head_yaw_deg,
            head_pitch_deg: ent.interpolated_pitch(partial_ticks),
            body_yaw_deg,
            swing_progress: ent.interpolated_swing_progress(partial_ticks),
            is_sneaking: ent.sneaking || is_wolf_sitting,
            held_item_right: if ent.using_item {
                3
            } else if ent_held_id > 0 {
                1
            } else {
                0
            },
            aimed_bow,
            hurt_flash: false, // Exact vanilla GL_INTERPOLATE [1, 0, 0, 0.3] is applied via LitEntityBatch::overlay_color
        };
        if matches!(*mob_type, 52 | 59)
            && let Some(spider) = ext_opt.and_then(|e| e.spider())
        {
            apply_spider_climbing_cadence(&mut anim, spider.climbing);
        }

        let mut variant = MobVariantVisual {
            is_baby: ent.is_baby,
            death_time: ent_death,
            ..MobVariantVisual::default()
        };
        if *mob_type == 91
            && let Some((y_drop, pitch_rad)) =
                ext_opt.and_then(|e| e.sheep_eat_head_pose(partial_ticks))
        {
            variant.sheep_head_y_drop = y_drop;
            anim.head_pitch_deg = pitch_rad.to_degrees();
        }
        if *mob_type == 93
            && let Some(ext) = ext_opt
        {
            variant.chicken_wing_flap = Some(ext.chicken_wing_flap(partial_ticks));
        }
        if *mob_type == 94
            && let Some(ext) = ext_opt
        {
            variant.squid_tentacle_angle = Some(ext.squid_tentacle_angle(partial_ticks));
            variant.squid_pitch_deg = Some(ext.squid_pitch_deg(partial_ticks));
            variant.squid_yaw_deg = Some(ext.squid_yaw_deg(partial_ticks));
        }
        let creeper_flash = if *mob_type == 50 && has_creeper_swell {
            // Exact vanilla `EntityCreeper.getCreeperFlashIntensity` (`EntityCreeper.java:186`):
            // `(lastActiveTime + (timeSinceIgnited - lastActiveTime) * partialTicks) / (fuseTime - 2)`
            // (unclamped above 1.0 up to 30/28 matching `RenderCreeper.preRenderCallback`).
            self.creeper_swell_ticks
                .get(&ent.id)
                .map(|&(prev, cur)| ((prev + (cur - prev) * partial_ticks) / 28.0).max(0.0))
                .unwrap_or(0.0)
        } else {
            0.0
        };
        if let Some(ext) = ext_opt {
            if let Some(slime) = ext.slime() {
                variant.slime_size = slime.size;
                variant.slime_squish = ext.interpolated_slime_squish(partial_ticks);
            }
            if ext.creeper().is_some() {
                variant.creeper_charged = false;
                variant.creeper_swell = creeper_flash;
            }
            if ext.wolf().is_some_and(|w| w.tamed) {
                variant.wolf_collar_rgb = None;
            }
        } else if *mob_type == 50 {
            variant.creeper_swell = creeper_flash;
        }
        // Exact vanilla `RendererLivingEntity.setBrightness` + `RenderCreeper.getColorMultiplier`:
        // red hurt/death flash takes priority; else bright white flash `[1, 1, 1, 1 - var8]` on odd ticks!
        let mob_overlay = if ent.hurt_time > 0 || ent_death > 0.0 {
            overlay
        } else if *mob_type == 50 && creeper_flash > 0.0 {
            if ((creeper_flash * 10.0) as i32) % 2 == 0 {
                [0.0; 4]
            } else {
                let var8 = (creeper_flash * 0.2).clamp(0.0, 1.0);
                [1.0, 1.0, 1.0, 1.0 - var8]
            }
        } else {
            overlay
        };
        if *mob_type == 91 {
            // Sheep wool renders as separate `ExtraEntityTexture::SheepFur` pass below!
            variant.sheep_sheared = true;
        }

        // 2a. Base mob body mesh + exact variant skin texture
        let stripped_custom_name = ent
            .custom_name
            .as_deref()
            .or_else(|| ext_opt.and_then(|e| e.custom_name.as_deref()))
            .map(strip_name_formatting);
        let is_zombie_villager = *mob_type == 54
            && ext_opt.and_then(|e| e.zombie()).is_some_and(|z| z.is_villager);
        // Shared per-entity render state computed once so base body and render layers stay 1:1 locked:
        // - Screaming Enderman XZ jitter (`RenderEnderman.java:26-30`) shared by body, eyes, and held block
        // - Wither spawn scale (`RenderWither.preRenderCallback`) & side-head angles shared by body & aura
        let enderman_render_pos = if *mob_type == 58
            && ext_opt.and_then(|e| e.enderman()).is_some_and(|e| e.screaming)
        {
            let h1 = ((self.tick_count as u32)
                .wrapping_mul(1_664_525)
                .wrapping_add(ent.id.unsigned_abs() * 1_013_904_223)
                .wrapping_add((partial_ticks * 1000.0) as u32))
                as f32;
            let jx = (h1 * 0.017_31).sin() * 0.02;
            let jz = (h1 * 0.029_73).cos() * 0.02;
            [p[0] + jx, p[1], p[2] + jz]
        } else {
            p
        };
        // Exact vanilla `RendererLivingEntity.rotateCorpse` (`RendererLivingEntity.java:340-356`):
        // `Dinnerbone`/`Grumm` upside-down flip is in the `else` branch of `if (deathTime > 0)`!
        let is_upside_down = ent_death <= 0.0
            && stripped_custom_name
                .as_deref()
                .is_some_and(is_name_tag_upside_down);
        let ud_h = is_upside_down.then_some(ent.height);
        let mut wither_invul_scale = 2.0_f32;
        let mut wither_side_head_angles: Option<[(f32, f32); 2]> = None;
        let mut cached_undead_arms: Option<CachedUndeadArmPose> = None;
        let mut cached_undead_static_end: Option<usize> = None;
        let mut handled_gpu_mob = false;
        if let Some(gb) = gpu_boxes.as_deref_mut() {
            if !ent.invisible {
                if *mob_type == 51 && is_wither_skeleton {
                    append_wither_skeleton_box_instances(
                        p,
                        &anim,
                        ent_death,
                        ud_h,
                        mob_overlay,
                        bl,
                        sl,
                        entity_box_layers::WITHER_SKELETON,
                        gb.opaque,
                    );
                    handled_gpu_mob = true;
                } else if let Some(mob_layer) = match *mob_type {
                    50 => Some(entity_box_layers::CREEPER),
                    51 => Some(entity_box_layers::SKELETON),
                    52 => Some(entity_box_layers::SPIDER),
                    53 => Some(entity_box_layers::ZOMBIE),
                    54 if !is_zombie_villager => Some(entity_box_layers::ZOMBIE),
                    55 => Some(entity_box_layers::SLIME),
                    57 => Some(entity_box_layers::PIG_ZOMBIE),
                    59 => Some(entity_box_layers::CAVE_SPIDER),
                    90 => Some(entity_box_layers::PIG),
                    91 => Some(entity_box_layers::SHEEP),
                    92 => Some(entity_box_layers::COW),
                    93 => Some(entity_box_layers::CHICKEN),
                    96 => Some(entity_box_layers::MOOSHROOM),
                    120 => Some(match ext_opt
                        .and_then(|e| e.villager())
                        .map(|v| v.profession)
                    {
                        Some(0) => entity_box_layers::VILLAGER_FARMER,
                        Some(1) => entity_box_layers::VILLAGER_LIBRARIAN,
                        Some(2) => entity_box_layers::VILLAGER_PRIEST,
                        Some(3) => entity_box_layers::VILLAGER_SMITH,
                        Some(4) => entity_box_layers::VILLAGER_BUTCHER,
                        _ => entity_box_layers::VILLAGER,
                    }),
                    _ => None,
                } {
                    if mob_cache_key.is_some()
                        && matches!(*mob_type, 51 | 54 | 57)
                        && let Some(arms) = append_undead_biped_static_and_arm_pose(
                            *mob_type,
                            p,
                            &anim,
                            &variant,
                            ud_h,
                            mob_overlay,
                            bl,
                            sl,
                            mob_layer,
                            gb.opaque,
                        )
                    {
                        cached_undead_static_end = Some(gb.opaque.len());
                        arms.append_dynamic_arms(anim.age_in_ticks, gb.opaque);
                        cached_undead_arms = Some(arms);
                        handled_gpu_mob = true;
                    } else {
                        handled_gpu_mob = append_mob_box_instances(
                            *mob_type,
                            p,
                            &anim,
                            &variant,
                            ud_h,
                            mob_overlay,
                            bl,
                            sl,
                            mob_layer,
                            gb.opaque,
                        );
                    }
                    if handled_gpu_mob && *mob_type == 55 {
                        append_slime_gel_box_instances(
                            p,
                            &anim,
                            &variant,
                            ud_h,
                            mob_overlay,
                            bl,
                            sl,
                            entity_box_layers::SLIME,
                            gb.translucent,
                        );
                    }
                }
            } else if *mob_type != 64 {
                // Invisible non-Wither mobs hide base body (armor/held/eyes still render below).
                handled_gpu_mob = true;
            }
        }
        if !handled_gpu_mob {
        let (mut mv, mut mi) = recycled_bufs
            .as_deref_mut()
            .and_then(|pool| pool.pop())
            .unwrap_or_else(|| (Vec::with_capacity(256), Vec::with_capacity(384)));
        mv.clear();
        mi.clear();
        let base_tex: EntityBatchTexture = match *mob_type {
            51 if is_wither_skeleton => {
                build_wither_skeleton_mesh_ex(p, &anim, ent_death, &mut mv, &mut mi);
                EntityBatchTexture::Extra(ExtraEntityTexture::WitherSkeleton)
            }
            54 if is_zombie_villager => {
                build_zombie_villager_mesh_ex(
                    p,
                    &anim,
                    ent.is_baby,
                    ent_death,
                    &mut mv,
                    &mut mi,
                );
                EntityBatchTexture::Extra(ExtraEntityTexture::ZombieVillager)
            }
            56 => {
                build_mob_mesh_with_variant(56, p, &anim, &variant, &mut mv, &mut mi);
                if ext_opt.and_then(|e| e.ghast()).is_some_and(|g| g.attacking) {
                    EntityBatchTexture::Extra(ExtraEntityTexture::GhastShooting)
                } else {
                    EntityBatchTexture::Mob(MobTextureKey::Ghast)
                }
            }
            57 => {
                build_mob_mesh_with_variant(57, p, &anim, &variant, &mut mv, &mut mi);
                EntityBatchTexture::Extra(ExtraEntityTexture::PigZombie)
            }
            58 => {
                let em = ext_opt.and_then(|e| e.enderman());
                let screaming = em.is_some_and(|e| e.screaming);
                let carrying = em.is_some_and(|e| e.is_carrying_block());
                build_enderman_mesh_with_state_ex(
                    enderman_render_pos,
                    &anim,
                    carrying,
                    screaming,
                    ent_death,
                    &mut mv,
                    &mut mi,
                );
                EntityBatchTexture::Mob(MobTextureKey::Enderman)
            }
            59 => {
                build_mob_mesh_with_variant(59, p, &anim, &variant, &mut mv, &mut mi);
                EntityBatchTexture::Extra(ExtraEntityTexture::CaveSpider)
            }
            62 => {
                build_mob_mesh_with_variant(62, p, &anim, &variant, &mut mv, &mut mi);
                EntityBatchTexture::Extra(ExtraEntityTexture::MagmaCube)
            }
            64 => {
                // Exact vanilla `RenderWither.java:24-37` + `ModelWither.java:66-73`:
                // invulnerability spawn scale growth, flashing `wither_invulnerable.png`,
                // and independent side-head targeting via `watched_targets[1..3]`.
                let wither_meta = ext_opt.and_then(|e| e.wither());
                let invul_time = wither_meta.map(|w| w.invul_time).unwrap_or(0);
                let invul_scale = if invul_time > 0 {
                    (2.0 - (invul_time as f32 - partial_ticks) / 220.0 * 0.5)
                        .clamp(1.0, 2.0)
                } else {
                    2.0
                };
                let side_head_angles = wither_meta.map(|w| {
                    let mut angles = [(0.0f32, 0.0f32); 2];
                    for (slot, target_id) in
                        w.watched_targets[1..3].iter().copied().enumerate()
                    {
                        let target_pos_opt = if target_id <= 0 {
                            None
                        } else if target_id == self.self_entity_id {
                            let sp = self.self_interpolated_render_pos(partial_ticks);
                            Some([sp[0] as f32, sp[1] as f32 + 1.62, sp[2] as f32])
                        } else {
                            self.entities.get(target_id).map(|te| {
                                let tp = te.interpolated_pos(partial_ticks);
                                [
                                    tp[0] as f32,
                                    tp[1] as f32 + te.height * 0.85,
                                    tp[2] as f32,
                                ]
                            })
                        };
                        if let Some(tpos) = target_pos_opt {
                            let dx = tpos[0] - p[0];
                            let dy = tpos[1] - (p[1] + 2.2);
                            let dz = tpos[2] - p[2];
                            let horiz = (dx * dx + dz * dz).sqrt().max(1e-4);
                            let yaw_deg = dz.atan2(dx).to_degrees() - 90.0;
                            let pitch_deg = -(dy.atan2(horiz).to_degrees());
                            let rel_yaw =
                                wrap_deg_180(yaw_deg - body_yaw_deg).to_radians();
                            angles[slot] = (pitch_deg.to_radians(), rel_yaw);
                        } else {
                            let hrx = anim.head_pitch_deg.to_radians();
                            let hry = wrap_deg_180(anim.head_yaw_deg - body_yaw_deg)
                                .to_radians();
                            angles[slot] = (
                                hrx * 0.6,
                                hry * 0.5 + if slot == 0 { -0.15 } else { 0.15 },
                            );
                        }
                    }
                    angles
                });
                wither_invul_scale = invul_scale;
                wither_side_head_angles = side_head_angles;
                build_wither_mesh_ex(
                    p,
                    &anim,
                    invul_scale,
                    side_head_angles,
                    ent_death,
                    &mut mv,
                    &mut mi,
                );
                if invul_time > 0 && (invul_time > 80 || (invul_time / 5) % 2 != 1) {
                    EntityBatchTexture::Extra(ExtraEntityTexture::WitherInvulnerable)
                } else {
                    EntityBatchTexture::Mob(MobTextureKey::Wither)
                }
            }
            65 => {
                let hanging = ext_opt.and_then(|e| e.bat()).is_some_and(|b| b.hanging);
                build_bat_mesh_with_death(p, &anim, hanging, ent_death, &mut mv, &mut mi);
                EntityBatchTexture::Mob(MobTextureKey::Bat)
            }
            66 => {
                let holding_item = equip
                    .and_then(|eq| eq.slots[0].as_ref())
                    .is_some_and(|st| st.item_id > 0)
                    || ext_opt.and_then(|e| e.witch()).is_some_and(|w| w.aggressive);
                build_witch_mesh_ex(
                    p,
                    &anim,
                    holding_item,
                    ent.id,
                    ent_death,
                    &mut mv,
                    &mut mi,
                );
                EntityBatchTexture::Mob(MobTextureKey::Witch)
            }
            67 => {
                // Endermite lives in `mobs.rs` (`build_endermite_mesh`), NOT `extra_mobs.rs`!
                build_mob_mesh_with_variant(67, p, &anim, &variant, &mut mv, &mut mi);
                EntityBatchTexture::Extra(ExtraEntityTexture::Endermite)
            }
            68 => {
                let guard_meta = ext_opt.and_then(|e| e.guardian());
                let is_elder = guard_meta.is_some_and(|g| g.is_elder());
                let tail_anim = ext_opt
                    .map(|e| e.guardian_tail_animation(partial_ticks))
                    .unwrap_or(0.0);
                let spikes_anim = ext_opt
                    .map(|e| e.guardian_spikes_animation(partial_ticks))
                    .unwrap_or(1.0);
                let target_pos_opt = guard_meta
                    .filter(|g| g.targeted_entity_id != 0)
                    .and_then(|g| {
                        if g.targeted_entity_id == self.self_entity_id {
                            let sp = self.self_interpolated_render_pos(partial_ticks);
                            Some([sp[0] as f32, sp[1] as f32 + 1.0, sp[2] as f32])
                        } else {
                            self.entities.get(g.targeted_entity_id).map(|te| {
                                let tp = te.interpolated_pos(partial_ticks);
                                [
                                    tp[0] as f32,
                                    tp[1] as f32 + te.height * 0.5,
                                    tp[2] as f32,
                                ]
                            })
                        }
                    });
                // Vanilla `ModelGuardian.setRotationAngles`: tracks targeted entity OR camera viewer eye.
                let eye_target = target_pos_opt.or_else(|| {
                    let sp = self.self_interpolated_render_pos(partial_ticks);
                    Some([sp[0] as f32, sp[1] as f32 + 1.62, sp[2] as f32])
                });
                build_guardian_mesh_full(
                    p,
                    &anim,
                    is_elder,
                    tail_anim,
                    spikes_anim,
                    eye_target,
                    ent_death,
                    &mut mv,
                    &mut mi,
                );
                if let Some(tpos) = target_pos_opt {
                    let eye_start = [p[0], p[1] + ent.height * 0.5, p[2]];
                    let mut gv = Vec::new();
                    let mut gi = Vec::new();
                    let progress = ext_opt
                        .map(|e| e.guardian_attack_scale(partial_ticks))
                        .unwrap_or(0.0);
                    valkyria_models::world_effects::build_guardian_beam_mesh(
                        eye_start,
                        tpos,
                        progress,
                        time_ticks,
                        &mut gv,
                        &mut gi,
                    );
                    if !gv.is_empty() {
                        entity_batches.push(LitEntityBatch::translucent(
                            EntityBatchTexture::Extra(ExtraEntityTexture::GuardianBeam),
                            gv,
                            gi,
                            15,
                            15,
                            false,
                        ));
                    }
                }
                if is_elder {
                    EntityBatchTexture::Extra(ExtraEntityTexture::GuardianElder)
                } else {
                    EntityBatchTexture::Mob(MobTextureKey::Guardian)
                }
            }
            95 => {
                if let Some(ext) = ext_opt
                    && let Some(w) = ext.wolf()
                {
                    // Exact vanilla `EntityWolf.getTailRotation()` (`EntityWolf.java:374-377`):
                    // angry = `1.5393804`, tamed = `(0.55 - (20 - health) * 0.02) * PI`, wild = `PI / 5`.
                    let tail_rad = if w.angry {
                        1.539_380_4
                    } else if w.tamed {
                        (0.55 - (20.0 - w.wolf_health.clamp(0.0, 20.0)) * 0.02)
                            * std::f32::consts::PI
                    } else {
                        std::f32::consts::PI / 5.0
                    };
                    let begging_rad = ext.wolf_begging_angle(partial_ticks);
                    let shake_angles = [
                        ext.wolf_shake_angle(partial_ticks, 0.0),
                        ext.wolf_shake_angle(partial_ticks, -0.08),
                        ext.wolf_shake_angle(partial_ticks, -0.16),
                        ext.wolf_shake_angle(partial_ticks, -0.2),
                    ];
                    let wet_shade = ext.wolf_wet_shading(partial_ticks);
                    build_wolf_mesh_full(
                        p,
                        &anim,
                        w.sitting,
                        w.angry,
                        tail_rad,
                        begging_rad,
                        shake_angles,
                        wet_shade,
                        ent.is_baby,
                        ent_death,
                        &mut mv,
                        &mut mi,
                    );
                    if w.angry {
                        EntityBatchTexture::Extra(ExtraEntityTexture::WolfAngry)
                    } else if w.tamed {
                        EntityBatchTexture::Extra(ExtraEntityTexture::WolfTame)
                    } else {
                        EntityBatchTexture::Mob(MobTextureKey::Wolf)
                    }
                } else {
                    build_mob_mesh_with_variant(95, p, &anim, &variant, &mut mv, &mut mi);
                    EntityBatchTexture::Mob(MobTextureKey::Wolf)
                }
            }
            96 => {
                build_mob_mesh_with_variant(96, p, &anim, &variant, &mut mv, &mut mi);
                EntityBatchTexture::Extra(ExtraEntityTexture::Mooshroom)
            }
            98 => {
                let ocelot_meta = ext_opt.and_then(|e| e.ocelot());
                let is_sitting = ocelot_meta.is_some_and(|o| o.sitting);
                let is_tamed = ocelot_meta.is_some_and(|o| o.tamed);
                build_ocelot_mesh_full(
                    p,
                    &anim,
                    is_sitting,
                    ent.sprinting,
                    ent.is_baby,
                    is_tamed,
                    ent_death,
                    &mut mv,
                    &mut mi,
                );
                match ocelot_meta.map(|o| o.cat_type) {
                    Some(1) => EntityBatchTexture::Extra(ExtraEntityTexture::CatBlack),
                    Some(2) => EntityBatchTexture::Extra(ExtraEntityTexture::CatRed),
                    Some(3) => EntityBatchTexture::Extra(ExtraEntityTexture::CatSiamese),
                    _ => EntityBatchTexture::Mob(MobTextureKey::Ocelot),
                }
            }
            99 => {
                let rose_ticks = if has_golem_rose {
                    self.golem_rose_ticks
                        .get(&ent.id)
                        .copied()
                        .unwrap_or(0)
                        .max(ext_opt.map(|e| e.iron_golem_rose_timer).unwrap_or(0))
                } else {
                    ext_opt.map(|e| e.iron_golem_rose_timer).unwrap_or(0)
                };
                let mut golem_anim = anim;
                if let Some(ext) = ext_opt
                    && ext.iron_golem_attack_timer > 0
                {
                    let sw = 1.0
                        - ((ext.iron_golem_attack_timer as f32 - partial_ticks)
                            .max(0.0)
                            / 10.0);
                    golem_anim.swing_progress = golem_anim.swing_progress.max(sw);
                }
                build_iron_golem_mesh_with_rose_ex(
                    p,
                    &golem_anim,
                    rose_ticks as i32,
                    ent_death,
                    &mut mv,
                    &mut mi,
                );
                EntityBatchTexture::Mob(MobTextureKey::IronGolem)
            }
            100 => {
                let hm = ext_opt.and_then(|e| e.horse());
                let horse_type = hm.map(|h| h.horse_type_id()).unwrap_or(0);
                let flags = HorseVisualFlags {
                    saddled: hm.is_some_and(|h| h.is_saddled()),
                    chested: hm.is_some_and(|h| h.has_chest()),
                    is_donkey_or_mule: hm.is_some_and(|h| h.is_donkey_or_mule()),
                    is_ridden: self.riding.mounted_vehicle_id() == Some(ent.id)
                        || self.extended_entities.riding().rider_of(ent.id).is_some(),
                    is_baby: ent.is_baby,
                    horse_type,
                    rearing: ext_opt
                        .map(|e| e.horse_rearing_amount(partial_ticks))
                        .unwrap_or(0.0),
                    mouth_open: ext_opt
                        .map(|e| e.horse_mouth_openness(partial_ticks))
                        .unwrap_or(0.0),
                    eating: ext_opt
                        .map(|e| e.horse_eating_amount(partial_ticks))
                        .unwrap_or(0.0),
                    tail_swishing: ext_opt.is_some_and(|e| e.horse_tail_swishing()),
                    death_time: ent_death,
                };
                build_horse_mesh_with_flags(p, &anim, &flags, &mut mv, &mut mi);
                let htex = match horse_type {
                    1 => ExtraEntityTexture::HorseDonkey,
                    2 => ExtraEntityTexture::HorseMule,
                    3 => ExtraEntityTexture::HorseZombie,
                    4 => ExtraEntityTexture::HorseSkeleton,
                    _ => match hm.map(|h| h.coat_color()).unwrap_or(3) {
                        0 => ExtraEntityTexture::HorseWhite,
                        1 => ExtraEntityTexture::HorseCreamy,
                        2 => ExtraEntityTexture::HorseChestnut,
                        4 => ExtraEntityTexture::HorseBlack,
                        5 => ExtraEntityTexture::HorseGray,
                        6 => ExtraEntityTexture::HorseDarkBrown,
                        _ => ExtraEntityTexture::HorseBrown,
                    },
                };
                EntityBatchTexture::Extra(htex)
            }
            101 => {
                let jump_comp = ext_opt
                    .map(|e| e.rabbit_jump_completion(partial_ticks))
                    .unwrap_or(0.0);
                build_rabbit_mesh_with_jump(
                    p,
                    &anim,
                    ent.is_baby,
                    jump_comp,
                    ent_death,
                    &mut mv,
                    &mut mi,
                );
                if stripped_custom_name.as_deref() == Some("Toast") {
                    EntityBatchTexture::Extra(ExtraEntityTexture::RabbitToast)
                } else {
                    match ext_opt.and_then(|e| e.rabbit()).map(|r| r.rabbit_type) {
                        Some(1) => EntityBatchTexture::Extra(ExtraEntityTexture::RabbitWhite),
                        Some(2) => EntityBatchTexture::Extra(ExtraEntityTexture::RabbitBlack),
                        Some(3) => EntityBatchTexture::Extra(ExtraEntityTexture::RabbitWhiteSplotched),
                        Some(4) => EntityBatchTexture::Extra(ExtraEntityTexture::RabbitGold),
                        Some(5) => EntityBatchTexture::Extra(ExtraEntityTexture::RabbitSalt),
                        Some(99) => EntityBatchTexture::Extra(ExtraEntityTexture::RabbitCaerbannog),
                        _ => EntityBatchTexture::Mob(MobTextureKey::Rabbit),
                    }
                }
            }
            120 => {
                build_mob_mesh_with_variant(120, p, &anim, &variant, &mut mv, &mut mi);
                match ext_opt.and_then(|e| e.villager()).map(|v| v.profession) {
                    Some(0) => EntityBatchTexture::Extra(ExtraEntityTexture::VillagerFarmer),
                    Some(1) => EntityBatchTexture::Extra(ExtraEntityTexture::VillagerLibrarian),
                    Some(2) => EntityBatchTexture::Extra(ExtraEntityTexture::VillagerPriest),
                    Some(3) => EntityBatchTexture::Extra(ExtraEntityTexture::VillagerSmith),
                    Some(4) => EntityBatchTexture::Extra(ExtraEntityTexture::VillagerButcher),
                    _ => EntityBatchTexture::Mob(MobTextureKey::Villager),
                }
            }
            other => {
                build_mob_mesh_with_variant(other, p, &anim, &variant, &mut mv, &mut mi);
                EntityBatchTexture::Mob(valkyria_models::mob_texture_key(other))
            }
        };
        if is_upside_down {
            apply_upside_down_transform(&mut mv, p, ent.height, body_yaw_deg);
        }
        if !ent.invisible && !mv.is_empty() {
            entity_batches.push(
                LitEntityBatch::opaque(base_tex, mv, mi, bl, sl)
                    .with_overlay_color(mob_overlay),
            );
        } else if let Some(pool) = recycled_bufs.as_deref_mut()
            && pool.len() < 128
            && mv.capacity() <= 8192
            && mi.capacity() <= 16384
        {
            mv.clear();
            mi.clear();
            pool.push((mv, mi));
        }
        // Vanilla 1.8.9 `LayerSlimeGel`: translucent outer gel shell rendered in alpha-blended pass!
        if !ent.invisible && *mob_type == 55 {
            let mut gv = Vec::new();
            let mut gi = Vec::new();
            build_slime_gel_mesh_with_variant(p, &anim, &variant, &mut gv, &mut gi);
            if is_upside_down {
                apply_upside_down_transform(&mut gv, p, ent.height, body_yaw_deg);
            }
            if !gv.is_empty() {
                entity_batches.push(
                    LitEntityBatch::translucent(
                        EntityBatchTexture::Mob(MobTextureKey::Slime),
                        gv,
                        gi,
                        bl,
                        sl,
                        false,
                    )
                    .with_overlay_color(mob_overlay),
                );
            }
        }
        }

        // 2b. Mob equipment (armor + held items) for Skeleton / Zombie / PigZombie
        let equip_batch_start = entity_batches.len();
        if matches!(*mob_type, 51 | 54 | 57) {
            if let Some(equip) = equip {
                let wearer = match *mob_type {
                    51 if is_wither_skeleton => ArmorWearerKind::WitherSkeleton,
                    51 => ArmorWearerKind::Skeleton,
                    54 if is_zombie_villager && ent.is_baby => {
                        ArmorWearerKind::BabyZombieVillager
                    }
                    54 if is_zombie_villager => ArmorWearerKind::ZombieVillager,
                    54 if ent.is_baby => ArmorWearerKind::BabyZombie,
                    54 => ArmorWearerKind::Zombie,
                    57 if ent.is_baby => ArmorWearerKind::BabyPigZombie,
                    _ => ArmorWearerKind::PigZombie,
                };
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
                            let ud_h = if is_upside_down {
                                Some(ent.height)
                            } else {
                                None
                            };
                            let (base_dst, base_ov) = if spec.has_glint {
                                (&mut *gb.glint_armor, None)
                            } else {
                                (&mut *gb.opaque, ov_layer)
                            };
                            append_armor_layer_box_instances(
                                p,
                                &anim,
                                &spec,
                                wearer,
                                ent_riding,
                                ent_death,
                                ud_h,
                                overlay,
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
                                append_armor_layer_box_instances(
                                    p,
                                    &anim,
                                    &ov_spec,
                                    wearer,
                                    ent_riding,
                                    ent_death,
                                    ud_h,
                                    overlay,
                                    bl,
                                    sl,
                                    ov_tex,
                                    None,
                                    64,
                                    gb.opaque,
                                );
                            }
                        } else {
                            Self::push_armor_piece_batch(
                                p,
                                &anim,
                                &spec,
                                wearer,
                                ent_riding,
                                ent_death,
                                bl,
                                sl,
                                overlay,
                                !is_upside_down,
                                recycled_bufs,
                                entity_batches,
                            );
                        }
                    }
                }
                if let Some(helm) = &equip.slots[4]
                    && !matches!(helm.item_id, 298..=317)
                {
                    let head_scale = if *mob_type == 51 && is_wither_skeleton {
                        1.2
                    } else {
                        1.0
                    };
                    self.append_worn_head_item_ex(
                        p,
                        &anim,
                        helm,
                        head_scale,
                        is_zombie_villager,
                        ent.is_baby,
                        ent_death,
                        bl,
                        sl,
                        overlay,
                        if !is_upside_down {
                            gpu_boxes.as_deref_mut()
                        } else {
                            None
                        },
                        Some(&mut *skin_key_to_slot),
                        entity_batches,
                    );
                }
            }
            if let Some(held_st) = effective_held {
                let holder = if *mob_type == 51 && is_wither_skeleton {
                    ThirdPersonHolder::WitherSkeleton
                } else if *mob_type == 51 {
                    ThirdPersonHolder::Skeleton
                } else {
                    ThirdPersonHolder::Zombie
                };
                self.append_third_person_held_item_lit(
                    holder,
                    p,
                    &anim,
                    held_st,
                    ThirdPersonItemVariant::Default,
                    false,
                    ent.is_baby,
                    ent_riding,
                    bl,
                    sl,
                    equip.map(|eq| eq.slot_glint(0)),
                    None,
                    Some(&mut *tp_extruded_gpu_cache),
                    if gpu_boxes.is_some() && !is_upside_down {
                        Some(&mut *extruded_buckets)
                    } else {
                        None
                    },
                    recycled_bufs.as_deref_mut(),
                    entity_batches,
                );
            }
        }
        if is_upside_down {
            for batch in &mut entity_batches[equip_batch_start..] {
                apply_upside_down_transform(&mut batch.verts, p, ent.height, body_yaw_deg);
            }
        }

        // 2c. Separate mob feature & additive overlay layers
        match *mob_type {
            50 => {
                if let Some(ext) = ext_opt
                    && let Some(creeper) = ext.creeper()
                    && creeper.powered
                {
                    let swell = creeper_flash;
                    let mut av = Vec::new();
                    let mut ai = Vec::new();
                    let layer_tex = build_creeper_armor_layer_mesh(
                        p,
                        &anim,
                        swell,
                        ent_death,
                        &mut av,
                        &mut ai,
                    );
                    if is_upside_down {
                        apply_upside_down_transform(&mut av, p, ent.height, body_yaw_deg);
                    }
                    if !av.is_empty() {
                        let tex = match layer_tex {
                            valkyria_models::mobs::ExtraEntityTexture::CreeperArmor => {
                                ExtraEntityTexture::CreeperArmor
                            }
                            _ => ExtraEntityTexture::CreeperArmor,
                        };
                        entity_batches.push(
                            LitEntityBatch::translucent(
                                EntityBatchTexture::Extra(tex),
                                av,
                                ai,
                                15,
                                15,
                                true,
                            )
                            .with_additive(true),
                        );
                    }
                }
            }
            100 => {
                // Vanilla `RenderHorse`: markings & horse armor are part of the horse's
                // layered texture, so hide them when the horse is invisible.
                if !ent.invisible
                    && let Some(hm) = ext_opt.and_then(|e| e.horse())
                {
                    let horse_type = hm.horse_type_id();
                    let flags = HorseVisualFlags {
                        saddled: hm.is_saddled(),
                        chested: hm.has_chest(),
                        is_donkey_or_mule: hm.is_donkey_or_mule(),
                        is_ridden: self.riding.mounted_vehicle_id() == Some(ent.id)
                        || self.extended_entities.riding().rider_of(ent.id).is_some(),
                        is_baby: ent.is_baby,
                        horse_type,
                        rearing: ext_opt
                            .map(|e| e.horse_rearing_amount(partial_ticks))
                            .unwrap_or(0.0),
                        mouth_open: ext_opt
                            .map(|e| e.horse_mouth_openness(partial_ticks))
                            .unwrap_or(0.0),
                        eating: ext_opt
                            .map(|e| e.horse_eating_amount(partial_ticks))
                            .unwrap_or(0.0),
                        tail_swishing: ext_opt
                            .is_some_and(|e| e.horse_tail_swishing()),
                        death_time: ent_death,
                    };
                    if horse_type == 0 {
                        let mark_tex = match hm.markings() {
                            1 => Some(ExtraEntityTexture::HorseMarkingsWhite),
                            2 => Some(ExtraEntityTexture::HorseMarkingsWhitefield),
                            3 => Some(ExtraEntityTexture::HorseMarkingsWhitedots),
                            4 => Some(ExtraEntityTexture::HorseMarkingsBlackdots),
                            _ => None,
                        };
                        if let Some(mtex) = mark_tex {
                            let mut mkv = Vec::new();
                            let mut mki = Vec::new();
                            build_horse_markings_mesh(
                                p, &anim, &flags, &mut mkv, &mut mki,
                            );
                            if is_upside_down {
                                apply_upside_down_transform(
                                    &mut mkv,
                                    p,
                                    ent.height,
                                    body_yaw_deg,
                                );
                            }
                            if !mkv.is_empty() {
                                entity_batches.push(
                                    LitEntityBatch::translucent(
                                        EntityBatchTexture::Extra(mtex),
                                        mkv,
                                        mki,
                                        bl,
                                        sl,
                                        false,
                                    )
                                    .with_overlay_color(mob_overlay),
                                );
                            }
                        }
                        let armor_tex = match hm.armor_id() {
                            1 => Some(ExtraEntityTexture::HorseArmorIron),
                            2 => Some(ExtraEntityTexture::HorseArmorGold),
                            3 => Some(ExtraEntityTexture::HorseArmorDiamond),
                            _ => None,
                        };
                        if let Some(atex) = armor_tex {
                            let mut av = Vec::new();
                            let mut ai = Vec::new();
                            build_horse_armor_mesh(
                                p, &anim, &flags, &mut av, &mut ai,
                            );
                            if is_upside_down {
                                apply_upside_down_transform(
                                    &mut av,
                                    p,
                                    ent.height,
                                    body_yaw_deg,
                                );
                            }
                            if !av.is_empty() {
                                entity_batches.push(
                                    LitEntityBatch::opaque(
                                        EntityBatchTexture::Extra(atex),
                                        av,
                                        ai,
                                        bl,
                                        sl,
                                    )
                                    .with_overlay_color(mob_overlay),
                                );
                            }
                        }
                    }
                }
            }
            52 | 59 => {
                let (mut ev, mut ei) = recycled_bufs
                    .as_deref_mut()
                    .and_then(|pool| pool.pop())
                    .unwrap_or_else(|| (Vec::with_capacity(48), Vec::with_capacity(72)));
                ev.clear();
                ei.clear();
                build_spider_eyes_mesh_ex(
                    p,
                    &anim,
                    *mob_type == 59,
                    ent_death,
                    &mut ev,
                    &mut ei,
                );
                if is_upside_down {
                    apply_upside_down_transform(&mut ev, p, ent.height, body_yaw_deg);
                }
                if !ev.is_empty() {
                    entity_batches.push(
                        LitEntityBatch::translucent(
                            EntityBatchTexture::Extra(ExtraEntityTexture::SpiderEyes),
                            ev,
                            ei,
                            15,
                            15,
                            true,
                        )
                        .with_additive(true),
                    );
                } else if let Some(pool) = recycled_bufs.as_deref_mut()
                    && pool.len() < 128
                {
                    pool.push((ev, ei));
                }
            }
            58 => {
                let em = ext_opt.and_then(|e| e.enderman());
                let screaming = em.is_some_and(|e| e.screaming);
                let mut ev = Vec::new();
                let mut ei = Vec::new();
                build_enderman_eyes_mesh_ex(
                    enderman_render_pos,
                    &anim,
                    screaming,
                    ent_death,
                    &mut ev,
                    &mut ei,
                );
                if is_upside_down {
                    apply_upside_down_transform(&mut ev, p, ent.height, body_yaw_deg);
                }
                if !ev.is_empty() {
                    entity_batches.push(
                        LitEntityBatch::translucent(
                            EntityBatchTexture::Extra(ExtraEntityTexture::EndermanEyes),
                            ev,
                            ei,
                            15,
                            15,
                            true,
                        )
                        .with_additive(true),
                    );
                }
                if let Some(em) = em
                    && let Some((block_id, raw_meta)) = em.carried_block_id_and_meta()
                {
                    let block_meta = if raw_meta != 0 {
                        raw_meta as u16
                    } else {
                        (em.carried_block_data & 0x0F) as u16
                    };
                    let block_state = (block_id << 4) | block_meta;
                    let (face_uvs, _, _) = self.all_six_block_face_uvs(block_state);
                    let mut bv = Vec::new();
                    let mut bi = Vec::new();
                    build_enderman_held_block_mesh_ex(
                        enderman_render_pos,
                        &anim,
                        &face_uvs,
                        ent_death,
                        &mut bv,
                        &mut bi,
                    );
                    if is_upside_down {
                        apply_upside_down_transform(
                            &mut bv,
                            p,
                            ent.height,
                            body_yaw_deg,
                        );
                    }
                    if !bv.is_empty() {
                        entity_batches.push(LitEntityBatch::opaque(
                            EntityBatchTexture::Extra(ExtraEntityTexture::BlockAtlas),
                            bv,
                            bi,
                            bl,
                            sl,
                        ));
                    }
                }
            }
            63 => {
                let mut ev = Vec::new();
                let mut ei = Vec::new();
                build_ender_dragon_eyes_mesh(p, &anim, &mut ev, &mut ei);
                if is_upside_down {
                    apply_upside_down_transform(&mut ev, p, ent.height, body_yaw_deg);
                }
                if !ev.is_empty() {
                    entity_batches.push(
                        LitEntityBatch::translucent(
                            EntityBatchTexture::Extra(ExtraEntityTexture::EnderDragonEyes),
                            ev,
                            ei,
                            15,
                            15,
                            true,
                        )
                        .with_additive(true),
                    );
                }
                let mut nearest_crystal: Option<(f32, [f32; 3], f32)> = None;
                for (_, other) in self.entities.iter() {
                    if matches!(other.kind, EntityKind::Object(51)) {
                        let cp = other.interpolated_pos(partial_ticks);
                        let c = [cp[0] as f32, cp[1] as f32, cp[2] as f32];
                        let d2 = (c[0] - p[0]).powi(2)
                            + (c[1] - p[1]).powi(2)
                            + (c[2] - p[2]).powi(2);
                        if d2 <= 32.0 * 32.0
                            && nearest_crystal.is_none_or(|(best, _, _)| d2 < best)
                        {
                            nearest_crystal = Some((
                                d2,
                                c,
                                ender_crystal_inner_rotation(
                                    other.id,
                                    other.age_ticks,
                                    partial_ticks,
                                ),
                            ));
                        }
                    }
                }
                if let Some((_, c_pos, c_age)) = nearest_crystal {
                    let mut bv = Vec::new();
                    let mut bi = Vec::new();
                    append_dragon_recharge_beam(
                        p,
                        c_pos,
                        c_age,
                        ent.age_ticks as f32 + partial_ticks,
                        &mut bv,
                        &mut bi,
                    );
                    if !bv.is_empty() {
                        entity_batches.push(LitEntityBatch::translucent(
                            EntityBatchTexture::Extra(ExtraEntityTexture::EndercrystalBeam),
                            bv,
                            bi,
                            15,
                            15,
                            true,
                        ));
                    }
                }
                if ent_death > 0.0 {
                    // Vanilla `RenderDragon.renderModel` (`RenderDragon.java:46-55`):
                    // fullbright `dragon_exploding.png` dissolve overlay during 200-tick death sequence.
                    let mut ev = Vec::new();
                    let mut ei = Vec::new();
                    build_ender_dragon_mesh(p, &anim, &mut ev, &mut ei);
                    if is_upside_down {
                        apply_upside_down_transform(
                            &mut ev,
                            p,
                            ent.height,
                            body_yaw_deg,
                        );
                    }
                    if !ev.is_empty() {
                        let alpha = (ent_death / 200.0).clamp(0.05, 1.0);
                        for v in &mut ev {
                            v.pos[0] += v.normal[0] * 0.005;
                            v.pos[1] += v.normal[1] * 0.005;
                            v.pos[2] += v.normal[2] * 0.005;
                            v.color[3] = alpha;
                        }
                        entity_batches.push(LitEntityBatch::translucent(
                            EntityBatchTexture::Extra(
                                ExtraEntityTexture::DragonExploding,
                            ),
                            ev,
                            ei,
                            15,
                            15,
                            true,
                        ));
                    }
                    let mut bv = Vec::new();
                    let mut bi = Vec::new();
                    build_ender_dragon_death_beams_mesh(
                        p,
                        ent_death,
                        &mut bv,
                        &mut bi,
                    );
                    if !bv.is_empty() {
                        entity_batches.push(
                            LitEntityBatch::translucent(
                                EntityBatchTexture::Extra(ExtraEntityTexture::BeaconBeam),
                                bv,
                                bi,
                                15,
                                15,
                                true,
                            )
                            .with_additive(true),
                        );
                    }
                }
            }
            64 => {
                let hp = self.extended_entities.health(ent.id).unwrap_or(300.0);
                if hp <= 150.0 {
                    let mut av = Vec::new();
                    let mut ai = Vec::new();
                    build_wither_aura_mesh_full(
                        p,
                        &anim,
                        ent.age_ticks as f32 + partial_ticks,
                        wither_invul_scale,
                        wither_side_head_angles,
                        ent_death,
                        &mut av,
                        &mut ai,
                    );
                    if is_upside_down {
                        apply_upside_down_transform(
                            &mut av,
                            p,
                            ent.height,
                            body_yaw_deg,
                        );
                    }
                    if !av.is_empty() {
                        entity_batches.push(
                            LitEntityBatch::translucent(
                                EntityBatchTexture::Extra(ExtraEntityTexture::WitherArmor),
                                av,
                                ai,
                                15,
                                15,
                                true,
                            )
                            .with_additive(true),
                        );
                    }
                }
            }
            66 => {
                // Vanilla 1.8.9 `LayerHeldItemWitch.java:24`: only render held potion/item when
                // the Witch actually holds an item (`equip.slots[0]`) or is actively drinking (`DW 21 == 1`).
                let held_witch = equip
                    .and_then(|eq| eq.slots[0].as_ref())
                    .filter(|st| st.item_id > 0);
                let drinking = ext_opt
                    .and_then(|e| e.witch())
                    .is_some_and(|w| w.aggressive);
                if held_witch.is_some() || drinking {
                    let tile = self.item_atlas.get("potion_bottle_drinkable");
                    let uv = [tile.u0, tile.v0, tile.u1, tile.v1];
                    let tint = held_witch
                        .filter(|st| st.item_id == 373)
                        .map(|st| {
                            let c = potion_tint(st.damage);
                            [c[0], c[1], c[2]]
                        })
                        .unwrap_or([0.9, 0.25, 0.75]);
                    let mut pv = Vec::new();
                    let mut pi = Vec::new();
                    build_witch_held_item_mesh_ex(
                        p, &anim, uv, tint, ent_death, &mut pv, &mut pi,
                    );
                    if is_upside_down {
                        apply_upside_down_transform(
                            &mut pv,
                            p,
                            ent.height,
                            body_yaw_deg,
                        );
                    }
                    if !pv.is_empty() {
                        entity_batches.push(LitEntityBatch::opaque(
                            EntityBatchTexture::Extra(ExtraEntityTexture::ItemAtlas),
                            pv,
                            pi,
                            bl,
                            sl,
                        ));
                    }
                }
            }
            90 if ext_opt.and_then(|e| e.pig()).is_some_and(|pig| pig.saddled)
                || (has_saddled_pigs && self.saddled_pigs.contains(&ent.id)) =>
            {
                let mut sv = Vec::new();
                let mut si = Vec::new();
                build_pig_saddle_mesh_ex(p, &anim, ent_death, &mut sv, &mut si);
                if is_upside_down {
                    apply_upside_down_transform(&mut sv, p, ent.height, body_yaw_deg);
                }
                if !sv.is_empty() {
                    entity_batches.push(
                        LitEntityBatch::opaque(
                            EntityBatchTexture::Extra(ExtraEntityTexture::PigSaddle),
                            sv,
                            si,
                            bl,
                            sl,
                        )
                        .with_overlay_color(overlay),
                    );
                }
            }
            91 => {
                let sheared = ext_opt.and_then(|e| e.sheep()).is_some_and(|s| s.sheared);
                if !sheared && !ent.invisible {
                    // Exact vanilla `LayerSheepWool.java:28-37`: smooth RGB lerp between
                    // consecutive dye colors every 25 ticks for `jeb_` sheep!
                    let wool_rgb = if stripped_custom_name
                        .as_deref()
                        .is_some_and(is_name_tag_rainbow_sheep)
                    {
                        let idx = (ent.age_ticks as u64 / 25).wrapping_add(ent.id as u64);
                        let c0 = sheep_dye_rgb((idx % 16) as u8);
                        let c1 = sheep_dye_rgb(((idx + 1) % 16) as u8);
                        let f = ((ent.age_ticks % 25) as f32 + partial_ticks) / 25.0;
                        [
                            c0[0] * (1.0 - f) + c1[0] * f,
                            c0[1] * (1.0 - f) + c1[1] * f,
                            c0[2] * (1.0 - f) + c1[2] * f,
                        ]
                    } else {
                        let color_idx = ext_opt
                            .and_then(|e| e.sheep())
                            .map(|s| s.wool_color)
                            .unwrap_or(0);
                        sheep_dye_rgb(color_idx & 0x0F)
                    };
                    if let Some(gb) = gpu_boxes.as_deref_mut() {
                        append_sheep_wool_box_instances(
                            p,
                            &anim,
                            wool_rgb,
                            ent.is_baby,
                            ent_death,
                            variant.sheep_head_y_drop,
                            ud_h,
                            overlay,
                            bl,
                            sl,
                            entity_box_layers::SHEEP_FUR,
                            gb.opaque,
                        );
                    } else {
                        let mut wv = Vec::new();
                        let mut wi = Vec::new();
                        let layer_tex = build_sheep_wool_layer_mesh_ex(
                            p,
                            &anim,
                            wool_rgb,
                            ent.is_baby,
                            ent_death,
                            variant.sheep_head_y_drop,
                            &mut wv,
                            &mut wi,
                        );
                        if is_upside_down {
                            apply_upside_down_transform(
                                &mut wv,
                                p,
                                ent.height,
                                body_yaw_deg,
                            );
                        }
                        if !wv.is_empty() {
                            let tex = match layer_tex {
                                valkyria_models::mobs::ExtraEntityTexture::SheepFur => {
                                    ExtraEntityTexture::SheepFur
                                }
                                _ => ExtraEntityTexture::SheepFur,
                            };
                            entity_batches.push(
                                LitEntityBatch::opaque(
                                    EntityBatchTexture::Extra(tex),
                                    wv,
                                    wi,
                                    bl,
                                    sl,
                                )
                                .with_overlay_color(overlay),
                            );
                        }
                    }
                }
            }
            95 => {
                if let Some(ext) = ext_opt
                    && let Some(wolf) = ext.wolf()
                    && wolf.tamed
                    && !ent.invisible
                {
                    // Exact vanilla `EntityWolf.getCollarColor()` (`EnumDyeColor.byDyeDamage(dw20 & 15)`)
                    // -> `LayerWolfCollar.doRenderLayer`: `meta = 15 - (dw20 & 15)` -> `EntitySheep.getDyeRgb(meta)`.
                    let collar_meta = 15u8.saturating_sub(wolf.collar_color & 0x0F);
                    let mut cv = Vec::new();
                    let mut ci = Vec::new();
                    let layer_tex = build_wolf_collar_layer_mesh_ex(
                        p,
                        &anim,
                        sheep_dye_rgb(collar_meta),
                        wolf.sitting,
                        ent.is_baby,
                        ext.wolf_shake_angle(partial_ticks, -0.08),
                        ent_death,
                        &mut cv,
                        &mut ci,
                    );
                    if is_upside_down {
                        apply_upside_down_transform(
                            &mut cv,
                            p,
                            ent.height,
                            body_yaw_deg,
                        );
                    }
                    if !cv.is_empty() {
                        let tex = match layer_tex {
                            valkyria_models::mobs::ExtraEntityTexture::WolfCollar => {
                                ExtraEntityTexture::WolfCollar
                            }
                            _ => ExtraEntityTexture::WolfCollar,
                        };
                        entity_batches.push(
                            LitEntityBatch::opaque(
                                EntityBatchTexture::Extra(tex),
                                cv,
                                ci,
                                bl,
                                sl,
                            )
                            .with_overlay_color(overlay),
                        );
                    }
                }
            }
            96 => {
                // Exact vanilla `LayerMooshroomMushroom.java:20, 62`: hidden when baby or invisible,
                // and `shouldCombineTextures() == true` (combines red hurt/death flash).
                if !ent.is_baby && !ent.invisible {
                    let tile = self.block_atlas.get("mushroom_red");
                    let uv = [tile.u0, tile.v0, tile.u1, tile.v1];
                    let mut mv2 = Vec::new();
                    let mut mi2 = Vec::new();
                    build_mooshroom_mushrooms_mesh_ex(
                        p,
                        &anim,
                        ent.is_baby,
                        uv,
                        ent_death,
                        &mut mv2,
                        &mut mi2,
                    );
                    if is_upside_down {
                        apply_upside_down_transform(
                            &mut mv2,
                            p,
                            ent.height,
                            body_yaw_deg,
                        );
                    }
                    if !mv2.is_empty() {
                        entity_batches.push(
                            LitEntityBatch::opaque(
                                EntityBatchTexture::Extra(
                                    ExtraEntityTexture::BlockAtlas,
                                ),
                                mv2,
                                mi2,
                                bl,
                                sl,
                            )
                            .with_overlay_color(overlay),
                        );
                    }
                }
            }
            97 => {
                // Exact vanilla `LayerSnowmanHead.java:21, 37`: hidden when invisible,
                // and `shouldCombineTextures() == true` (combines red hurt/death flash).
                if !ent.invisible {
                    let (face_uvs, _, _) = self.all_six_block_face_uvs(86u16 << 4);
                    let mut sv = Vec::new();
                    let mut si = Vec::new();
                    build_snowman_head_mesh_ex(
                        p, &anim, &face_uvs, ent_death, &mut sv, &mut si,
                    );
                    if is_upside_down {
                        apply_upside_down_transform(
                            &mut sv,
                            p,
                            ent.height,
                            body_yaw_deg,
                        );
                    }
                    if !sv.is_empty() {
                        entity_batches.push(
                            LitEntityBatch::opaque(
                                EntityBatchTexture::Extra(
                                    ExtraEntityTexture::BlockAtlas,
                                ),
                                sv,
                                si,
                                bl,
                                sl,
                            )
                            .with_overlay_color(overlay),
                        );
                    }
                }
            }
            99 => {
                let ticks = if has_golem_rose {
                    self.golem_rose_ticks
                        .get(&ent.id)
                        .copied()
                        .unwrap_or(0)
                        .max(ext_opt.map(|e| e.iron_golem_rose_timer).unwrap_or(0))
                } else {
                    ext_opt.map(|e| e.iron_golem_rose_timer).unwrap_or(0)
                };
                if ticks > 0 {
                    let tile = self.block_atlas.get("flower_rose");
                    let uv = [tile.u0, tile.v0, tile.u1, tile.v1];
                    let mut fv = Vec::new();
                    let mut fi = Vec::new();
                    build_iron_golem_flower_mesh_ex(
                        p,
                        &anim,
                        ticks as f32,
                        uv,
                        ent_death,
                        &mut fv,
                        &mut fi,
                    );
                    if is_upside_down {
                        apply_upside_down_transform(
                            &mut fv,
                            p,
                            ent.height,
                            body_yaw_deg,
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
        _ => {}
    }
    if let Some(m_key) = mob_cache_key
        && let Some((opaque_start, trans_start, out_start)) = mob_rec_starts
        && !(*mob_type == 91
            && stripped_custom_name
                .as_deref()
                .is_some_and(is_name_tag_rainbow_sheep))
        && let Some(gb) = gpu_boxes.as_deref()
    {
        let cpu_batches: Vec<CachedMobCpuBatch> = entity_batches[out_start..]
            .iter()
            .map(|b| CachedMobCpuBatch {
                texture: b.texture,
                verts: b.verts.clone(),
                indices: b.indices.clone(),
                bl: b.block_light,
                sl: b.sky_light,
                translucent: b.translucent,
                fullbright: b.fullbright,
                unshaded: b.unshaded,
                additive: b.additive,
            })
            .collect();
        if mob_cache.len() >= 1024 {
            mob_cache.clear();
        }
        let opaque_end = cached_undead_static_end.unwrap_or(gb.opaque.len());
        mob_cache.insert(
            ent.id,
            CachedMobGpu {
                key: m_key,
                opaque_boxes: gb.opaque[opaque_start..opaque_end].to_vec(),
                translucent_boxes: gb.translucent[trans_start..].to_vec(),
                cpu_batches,
                undead_arms: cached_undead_arms,
            },
        );
    }
    }
}

/// Exact vanilla 1.8.9 `RenderDragon.drawRechargeRay` (`RenderDragon.java:80-117`):
/// 8-sided tapered glowing beam connecting the Ender Dragon (`y + 2.0`) to a healing Ender Crystal.
pub(super) fn append_dragon_recharge_beam(
    dragon_pos: [f32; 3],
    crystal_pos: [f32; 3],
    crystal_age_ticks: f32,
    dragon_age_ticks: f32,
    verts: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut bob = (crystal_age_ticks * 0.2).sin() * 0.5 + 0.5;
    bob = (bob * bob + bob) * 0.2;
    let start = glam::Vec3::new(dragon_pos[0], dragon_pos[1] + 2.0, dragon_pos[2]);
    let end = glam::Vec3::new(crystal_pos[0], crystal_pos[1] + bob - 1.0, crystal_pos[2]);
    let dir = end - start;
    let dist = dir.length();
    if dist < 0.05 {
        return;
    }
    let fwd = dir / dist;
    let up_ref = if fwd.y.abs() < 0.98 {
        glam::Vec3::Y
    } else {
        glam::Vec3::X
    };
    let right = fwd.cross(up_ref).normalize();
    let up = right.cross(fwd).normalize();

    let v_end = -(dragon_age_ticks * 0.01);
    let v_start = dist / 32.0 - dragon_age_ticks * 0.01;
    let c_dragon = [0.25, 0.15, 0.35, 0.85];
    let c_crystal = [0.95, 0.85, 1.0, 0.95];

    const SIDES: usize = 8;
    for i in 0..SIDES {
        let a0 = (i as f32) * std::f32::consts::TAU / (SIDES as f32);
        let a1 = ((i + 1) as f32) * std::f32::consts::TAU / (SIDES as f32);
        let u0 = (i as f32) / (SIDES as f32);
        let u1 = ((i + 1) as f32) / (SIDES as f32);
        let off0 = (right * a0.sin() + up * a0.cos()) * 0.75;
        let off1 = (right * a1.sin() + up * a1.cos()) * 0.75;

        let p00 = start + off0 * 0.2;
        let p01 = start + off1 * 0.2;
        let p11 = end + off1;
        let p10 = end + off0;
        let n = ((off0 + off1) * 0.5).normalize_or_zero().to_array();
        let base = verts.len() as u32;
        verts.push(EntityVertex {
            pos: p00.to_array(),
            uv: [u0, v_start],
            normal: n,
            color: c_dragon,
        });
        verts.push(EntityVertex {
            pos: p01.to_array(),
            uv: [u1, v_start],
            normal: n,
            color: c_dragon,
        });
        verts.push(EntityVertex {
            pos: p11.to_array(),
            uv: [u1, v_end],
            normal: n,
            color: c_crystal,
        });
        verts.push(EntityVertex {
            pos: p10.to_array(),
            uv: [u0, v_end],
            normal: n,
            color: c_crystal,
        });
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

