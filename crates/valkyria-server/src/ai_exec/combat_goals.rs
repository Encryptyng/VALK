use valkyria_core::BlockPos;
use valkyria_entities::mob_ai::{
    MOB_ID_CREEPER, MOB_ID_ENDERMAN, MOB_ID_SKELETON, MOB_ID_SPIDER,
};
use valkyria_nbt::combat_and_enchants::{
    DamageSourceKind, EnchantmentId, applied_enchantment_level, weapon_damage_bonus,
};

use super::LiveMobAiCtx;
use crate::*;

/// An entity goal uses its continuous position, whereas a block goal uses
/// the block center. Quantize after subtracting the mover's half-width.
fn chase_goal(x: f64, y: f64, z: f64, width: f64) -> BlockPos {
    let half = f64::from(width as f32 * 0.5);
    let offset = (0.5 - half).floor() as i32;
    BlockPos::new(
        (x - half).floor() as i32 - offset,
        y.floor() as i32,
        (z - half).floor() as i32 - offset,
    )
}

impl<'a, 'e> LiveMobAiCtx<'a, 'e> {
    pub(super) fn goal_update_task(&mut self, goal: VanillaAiGoal) {
        match goal {
            // targetTasks have no per-tick steering
            VanillaAiGoal::HurtByTarget { .. }
            | VanillaAiGoal::OwnerHurtByTarget
            | VanillaAiGoal::OwnerHurtTarget
            | VanillaAiGoal::NearestAttackablePlayer
            | VanillaAiGoal::NearestAttackableVillager
            | VanillaAiGoal::NearestAttackableHostile { .. }
            | VanillaAiGoal::NearestAttackablePrey
            | VanillaAiGoal::NearestAttackableMob { .. }
            | VanillaAiGoal::NearestAttackableNonUndead
            | VanillaAiGoal::DefendVillage => {}

            VanillaAiGoal::Swim => {
                if self.world.rng.next_float() < 0.8 {
                    self.ai.jump_helper.set_jumping();
                }
            }
            VanillaAiGoal::Sit => {
                self.mob.path.clear();
                self.ai.move_helper.clear();
            }
            VanillaAiGoal::Panic { speed_mult } | VanillaAiGoal::FleeSun { speed_mult } => {
                if let Some(gpos) = self.ai.active_goal_pos {
                    let dx = (f64::from(gpos.x) + 0.5) - self.mob.x;
                    let dz = (f64::from(gpos.z) + 0.5) - self.mob.z;
                    if dx * dx + dz * dz <= 1.0 {
                        self.ai.active_goal_pos = None;
                        self.ai.active_goal_timer = 0;
                    } else {
                        self.ai.active_goal_timer = self.ai.active_goal_timer.saturating_sub(1);
                        self.nav_goal = Some((gpos, speed_mult));
                    }
                }
            }
            VanillaAiGoal::AvoidEntity { kind, radius, far_speed, near_speed } => {
                if let Some((d2, tx, tz)) = self.nearest_avoid_threat(kind, radius + 2.0) {
                    let spd = if d2 < 49.0 { near_speed } else { far_speed };
                    self.ai.active_goal_timer = self.ai.active_goal_timer.saturating_sub(1);
                    if let Some(gpos) = self.ai.active_goal_pos {
                        let gx = (f64::from(gpos.x) + 0.5) - self.mob.x;
                        let gz = (f64::from(gpos.z) + 0.5) - self.mob.z;
                        if gx * gx + gz * gz > 1.0 {
                            self.nav_goal = Some((gpos, spd));
                            return;
                        }
                    }
                    let fdx = self.mob.x - tx;
                    let fdz = self.mob.z - tz;
                    let fd = (fdx * fdx + fdz * fdz).sqrt().max(0.001);
                    self.direct_move_dir = Some((fdx / fd, fdz / fd, spd));
                }
            }
            VanillaAiGoal::CreeperSwell => {
                let mut swelling = self.mob.boost_ticks > 0;
                if let Some(tgt) = self.ai.attack_target
                    && let Some((tx, ty, tz, te, _, _)) = self.resolve_target(tgt)
                {
                    self.ai.look_helper.set_look_position(tx, ty + te, tz, 30.0, 30.0);
                    let d2 = (tx - self.mob.x).powi(2)
                        + (ty - self.mob.y).powi(2)
                        + (tz - self.mob.z).powi(2);
                    swelling |= d2 <= 49.0 && has_line_of_sight_in_dim(
                        self.world, self.mob.dimension,
                        [self.mob.x, self.mob.y + self.eye_h, self.mob.z],
                        [tx, ty + te, tz],
                    );
                }
                self.set_creeper_swelling(swelling);
            }
            VanillaAiGoal::LeapAtTarget { .. } => {}
            VanillaAiGoal::BreakDoor => {
                if let Some(dpos) = self.ai.door_break_pos {
                    let prev_stage = ((f32::from(self.ai.door_break_ticks) / 240.0) * 10.0) as i8;
                    self.ai.door_break_ticks = self.ai.door_break_ticks.saturating_add(1);
                    let cur_stage = ((f32::from(self.ai.door_break_ticks) / 240.0) * 10.0).min(9.0) as i8;
                    if cur_stage != prev_stage || self.ai.door_break_ticks == 1 {
                        broadcast_dim_near(
                            self.players,
                            self.mob.dimension,
                            f64::from(dpos.x),
                            f64::from(dpos.y),
                            f64::from(dpos.z),
                            32.0,
                            &pkt_block_break_anim(self.mob.entity_id, dpos, cur_stage),
                        );
                    }
                    if self.ai.door_break_ticks.is_multiple_of(20) {
                        broadcast_effect_near(self.players, self.mob.dimension, 1010, dpos, 0);
                    }
                    if self.ai.door_break_ticks >= 240 {
                        broadcast_dim_near(
                            self.players,
                            self.mob.dimension,
                            f64::from(dpos.x),
                            f64::from(dpos.y),
                            f64::from(dpos.z),
                            32.0,
                            &pkt_block_break_anim(self.mob.entity_id, dpos, -1),
                        );
                        if self.mob_griefing {
                            let dst = self.world.get_block_in_dim(self.mob.dimension, dpos);
                            let dbid = dst >> 4;
                            if matches!(dbid, 64 | 193..=197) {
                                self.world.set_block_in_dim(self.mob.dimension, dpos, block_states::AIR);
                                broadcast_dim(
                                    self.players,
                                    self.mob.dimension,
                                    &pkt_block_change(dpos, block_states::AIR),
                                );
                                let upos = BlockPos::new(dpos.x, dpos.y + 1, dpos.z);
                                if (self.world.get_block_in_dim(self.mob.dimension, upos) >> 4) == dbid {
                                    self.world.set_block_in_dim(self.mob.dimension, upos, block_states::AIR);
                                    broadcast_dim(
                                        self.players,
                                        self.mob.dimension,
                                        &pkt_block_change(upos, block_states::AIR),
                                    );
                                }
                                broadcast_effect_near(self.players, self.mob.dimension, 1012, dpos, 0);
                                broadcast_effect_near(
                                    self.players,
                                    self.mob.dimension,
                                    2001,
                                    dpos,
                                    i32::from(dbid) | (i32::from(dst & 0x0F) << 12),
                                );
                            }
                        }
                        self.ai.door_break_pos = None;
                        self.ai.door_break_ticks = 0;
                    }
                }
            }
            VanillaAiGoal::AttackOnCollide { speed_mult } => {
                let Some(tgt) = self.ai.attack_target else {
                    return;
                };
                let Some((tx, ty, tz, te, _, _)) = self.resolve_target(tgt) else {
                    return;
                };
                let dx = tx - self.mob.x;
                let dy = ty - self.mob.y;
                let dz = tz - self.mob.z;
                let d2 = dx * dx + dy * dy + dz * dz;
                let dist = d2.sqrt().max(0.001);
                self.ai.look_helper.set_look_position(tx, ty + te, tz, 30.0, 30.0);

                if self.mob.mob_type == MOB_ID_ENDERMAN && dist > 16.0 && self.mob.age_ticks.is_multiple_of(40) {
                    teleport_enderman_toward(self.mob, tx, ty, tz, self.world, self.players);
                    return;
                }

                // Exact vanilla 1.8.9 melee reach squared:
                // - `EntitySpider.AISpiderAttack`: `4.0 + target.width`
                // - `EntityAIOcelotAttack`: `(width * 2.0)^2` + dynamic speed `1.33 / 0.6 / 0.8`
                // - `EntityAIAttackOnCollide.func_179512_a`: `(width * 2.0)^2 + target.width`
                let target_w = self.target_width(tgt);
                let reach_sq = if matches!(self.mob.mob_type, MOB_ID_SPIDER | 59) {
                    4.0 + target_w
                } else if self.mob.mob_type == 98 {
                    (self.mob_width * 2.0).powi(2)
                } else {
                    (self.mob_width * 2.0).powi(2) + target_w
                };

                let chase_speed = if self.mob.mob_type == 98 {
                    if d2 > reach_sq && d2 < 16.0 {
                        1.33
                    } else if d2 < 225.0 {
                        0.6
                    } else {
                        0.8
                    }
                } else {
                    speed_mult
                };

                let stop_d = if self.mob.mob_type == 99 { 1.8 } else { 1.1 };
                if dist > stop_d {
                    // Refresh on first sight, substantial displacement, or
                    // a low-probability retry after the normal cooldown.
                    self.ai.melee_repath_delay = self.ai.melee_repath_delay.saturating_sub(1);
                    if self.ai.melee_repath_delay == 0
                        && has_line_of_sight_in_dim(
                            self.world, self.mob.dimension,
                            [self.mob.x, self.mob.y + self.eye_h, self.mob.z],
                            [tx, ty + te, tz],
                        )
                        && (self.ai.last_melee_target_pos.is_none_or(|[x, y, z]| {
                            (tx - x).powi(2) + (ty - y).powi(2) + (tz - z).powi(2) >= 1.0
                        }) || self.world.rng.next_float() < 0.05)
                    {
                        self.ai.last_melee_target_pos = Some([tx, ty, tz]);
                        let extra = if d2 > 1024.0 { 10 } else if d2 > 256.0 { 5 } else { 0 };
                        self.ai.melee_repath_delay = 4 + self.world.rng.next_int(7) as u8 + extra;
                        self.ai.request_repath = true;
                    }
                    self.nav_goal = Some((
                        chase_goal(tx, ty, tz, self.mob_width),
                        chase_speed,
                    ));
                }

                if d2 <= reach_sq && self.mob.attack_cooldown == 0 && self.mob.mob_type != MOB_ID_CREEPER {
                    self.mob.attack_cooldown = 20;
                    if self.mob.mob_type == 99 {
                        // Iron Golem launch attack (`7 + rng(15)`, `S19(4)`, `+0.4` launch, difficulty-scaled vs players!)
                        let raw_dmg = 7.0 + (self.world.rng.next_int(15) as f32);
                        let damage = if matches!(tgt, VanillaAiTarget::Player(_)) {
                            scale_mob_damage(raw_dmg, self.difficulty)
                        } else {
                            raw_dmg
                        };
                        broadcast_dim(
                            self.players,
                            self.mob.dimension,
                            &pkt_entity_status(self.mob.entity_id, 4),
                        );
                        broadcast_sound_near(
                            self.players,
                            self.mob.dimension,
                            "mob.irongolem.throw",
                            self.mob.x,
                            self.mob.y,
                            self.mob.z,
                            1.0,
                            1.0,
                        );
                        self.deal_melee_damage(tgt, damage, dx, dz, 0.4000000059604645);
                    } else if self.mob.mob_type == 95 {
                        // Exact vanilla `EntityWolf.java:72, 86, 268`: both wild & tamed wolves deal 4.0 base damage!
                        let base = 4.0;
                        let damage = if matches!(tgt, VanillaAiTarget::Player(_)) {
                            scale_mob_damage(base, self.difficulty)
                        } else {
                            base
                        };
                        self.deal_melee_damage(tgt, damage, dx, dz, 0.25);
                    } else if self.mob.mob_type == 101 {
                        // Exact vanilla `EntityRabbit.attackEntityAsMob` (`EntityRabbit.java:253-260`):
                        // Killer Bunny (`rabbit_type == 99`) plays `"mob.attack"` and deals `8.0F` (normal `3.0F`).
                        let base = if self.mob.rabbit_type == 99 {
                            let pitch = (self.world.rng.next_float() - self.world.rng.next_float()) * 0.2 + 1.0;
                            broadcast_sound_near(
                                self.players,
                                self.mob.dimension,
                                "mob.attack",
                                self.mob.x,
                                self.mob.y,
                                self.mob.z,
                                1.0,
                                pitch,
                            );
                            8.0
                        } else {
                            3.0
                        };
                        let damage = if matches!(tgt, VanillaAiTarget::Player(_)) {
                            scale_mob_damage(base, self.difficulty)
                        } else {
                            base
                        };
                        self.deal_melee_damage(tgt, damage, dx, dz, 0.25);
                    } else if self.mob.mob_type == 98 {
                        self.deal_melee_damage(tgt, 3.0, dx, dz, 0.2);
                    } else if self.spec.melee_damage > 0.0 {
                        let held_bonus = self
                            .world
                            .mob_extra
                            .get(&self.mob.entity_id)
                            .and_then(|e| e.equipment[0].as_ref())
                            .map(|st| weapon_damage_bonus(st.item_id))
                            .unwrap_or(0.0);
                        let base = if self.mob.mob_type == MOB_ID_SKELETON && self.is_wither_skel {
                            4.0 + held_bonus
                        } else {
                            self.spec.melee_damage + held_bonus
                        };
                        let damage = if matches!(tgt, VanillaAiTarget::Player(_)) {
                            scale_mob_damage(
                                ((base + self.eff_dmg_bonus) * self.eff_dmg_mult).max(0.0),
                                self.difficulty,
                            )
                        } else {
                            ((base + self.eff_dmg_bonus) * self.eff_dmg_mult).max(0.0)
                        };
                        self.deal_melee_damage(tgt, damage, dx, dz, 0.28);
                    }
                }
            }
            VanillaAiGoal::ArrowAttack { speed_mult, max_range } => {
                let Some(tgt) = self.ai.attack_target else {
                    return;
                };
                let Some((tx, ty, tz, te, tgt_eid, p_state)) = self
                    .resolve_target(tgt)
                    .map(|(x, y, z, e, id, po)| {
                        (
                            x,
                            y,
                            z,
                            e,
                            id,
                            po.map(|p| (p.health, p.has_slowness, p.has_poison, p.has_weakness)),
                        )
                    })
                else {
                    return;
                };
                let dx = tx - self.mob.x;
                let dy = ty - self.mob.y;
                let dz = tz - self.mob.z;
                let dist = (dx * dx + dy * dy + dz * dz).sqrt().max(0.001);
                let target_yaw = (-dx).atan2(dz).to_degrees() as f32;
                self.ai.look_helper.set_look_position(tx, ty + te, tz, 30.0, 30.0);
                let visible = has_line_of_sight(
                    self.world,
                    self.mob.dimension,
                    self.mob.x,
                    self.mob.y + self.eye_h,
                    self.mob.z,
                    tx,
                    ty + te,
                    tz,
                );
                let has_los = dist <= max_range && visible;

                match self.mob.mob_type {
                    MOB_ID_SKELETON => {
                        // Exact vanilla 1.8.9 `EntityAIArrowAttack(1.0, 20, 60, 15.0F)`:
                        // NO 1.9 circle-strafing — stop moving when `dist <= 15` and `seeTime >= 20`,
                        // scale fire cooldown linearly `20..60` ticks by `dist / 15`,
                        // and scale arrow base damage by `clamp(dist/15, 0.1, 1.0) * 2.0 + gaussian*0.25 + diff*0.11`.
                        if has_los {
                            self.ai.strafe_timer = self.ai.strafe_timer.saturating_add(1);
                        } else {
                            self.ai.strafe_timer = 0;
                        }
                        if dist <= 15.0 && self.ai.strafe_timer >= 20 {
                            self.mob.path.clear();
                            self.ai.move_helper.clear();
                        } else {
                            self.nav_goal = Some((
                                chase_goal(tx, ty, tz, self.mob_width),
                                speed_mult,
                            ));
                        }
                        // P1-12: Exact vanilla `EntityAIArrowAttack.java:12, 88-91` initial `20..60` tick draw delay!
                        let draw_inited = self
                            .world
                            .mob_extra
                            .get(&self.mob.entity_id)
                            .is_some_and(|e| e.skeleton_draw_initialized);
                        if !draw_inited {
                            let init_cd =
                                (20.0 + (dist / 15.0).clamp(0.0, 1.0) * 40.0).floor().clamp(20.0, 60.0) as u8;
                            self.mob.attack_cooldown = self.mob.attack_cooldown.max(init_cd);
                            self.world
                                .mob_extra
                                .entry(self.mob.entity_id)
                                .or_default()
                                .skeleton_draw_initialized = true;
                        } else if has_los && self.mob.attack_cooldown == 0 {
                            let dist_frac = (dist / 15.0).clamp(0.1, 1.0);
                            let cd = (20.0 + (dist / 15.0).clamp(0.0, 1.0) * 40.0).floor() as u8;
                            self.mob.attack_cooldown = cd.clamp(20, 60);
                            let (bow_power, bow_punch, bow_flame) = self
                                .world
                                .mob_extra
                                .get(&self.mob.entity_id)
                                .and_then(|e| e.equipment[0].as_ref())
                                .map(|b| {
                                    let pwr = applied_enchantment_level(b, EnchantmentId::Power)
                                        .clamp(0, 127) as u8;
                                    let pch = applied_enchantment_level(b, EnchantmentId::Punch)
                                        .clamp(0, 127) as u8;
                                    let flm = applied_enchantment_level(b, EnchantmentId::Flame) > 0;
                                    (pwr, pch, flm)
                                })
                                .unwrap_or((0, 0, false));
                            let arrow_entity_id = *self.next_entity_id;
                            *self.next_entity_id += 1;
                            let sy = self.mob.y + 1.5;
                            let hdist = (dx * dx + dz * dz).sqrt();
                            let aim_dy = (ty + te / 3.0) - sy + hdist * 0.2;
                            let aim_len = (dx * dx + aim_dy * aim_dy + dz * dz).sqrt().max(0.01);
                            let inacc = f64::from(14i32 - i32::from(self.difficulty) * 4).max(0.0) * 0.0075;
                            let gx = (self.world.rng.next_double() - self.world.rng.next_double()) * inacc;
                            let gy = (self.world.rng.next_double() - self.world.rng.next_double()) * inacc;
                            let gz = (self.world.rng.next_double() - self.world.rng.next_double()) * inacc;
                            let (avx, avy, avz) = (
                                (dx / aim_len + gx) * 1.6,
                                (aim_dy / aim_len + gy) * 1.6,
                                (dz / aim_len + gz) * 1.6,
                            );
                            let gauss = (self.world.rng.next_double() - self.world.rng.next_double()) * 0.25;
                            // Note: `bow_power` is added by `compute_arrow_hit_damage` / `tick_projectiles`
                            // so `eye_target_x` holds only the un-powered distance+difficulty base!
                            let skel_base_dmg =
                                (dist_frac * 2.0 + gauss + f64::from(self.difficulty) * 0.11).max(0.1);
                            broadcast_dim(
                                self.players,
                                self.mob.dimension,
                                &pkt_spawn_object(arrow_entity_id, 60, self.mob.x, sy, self.mob.z, 0.0, target_yaw, self.mob.entity_id, avx, avy, avz),
                            );
                            let bow_pitch = 1.0 / (self.world.rng.next_float() * 0.4 + 0.8);
                            broadcast_sound_near(
                                self.players,
                                self.mob.dimension,
                                "random.bow",
                                self.mob.x,
                                sy,
                                self.mob.z,
                                1.0,
                                bow_pitch,
                            );
                            self.world.projectile_shooters.insert(arrow_entity_id, (self.mob.entity_id, self.mob.mob_type));
                            self.world.projectiles.push(ActiveProjectile {
                                entity_id: arrow_entity_id,
                                kind: ProjectileKind::Arrow,
                                owner_conn_id: 0,
                                dimension: self.mob.dimension,
                                x: self.mob.x,
                                y: sy,
                                z: self.mob.z,
                                vx: avx,
                                vy: avy,
                                vz: avz,
                                yaw: target_yaw,
                                pitch: 0.0,
                                gravity: 0.05,
                                drag: 0.99,
                                age_ticks: 0,
                                potion_damage: 0,
                                bow_power,
                                bow_punch,
                                bow_flame,
                                eye_target_x: skel_base_dmg,
                                eye_target_y: 0.0,
                                eye_target_z: 0.0,
                                eye_drop_on_despawn: false,
                                in_ground: false,
                                stuck_block: None,
                                can_pickup: false,
                                ticks_in_ground: 0,
                            });
                        }
                    }
                    97 => {
                        // Snow Golem: throw Snowball at hostile mob
                        self.mob.yaw = limit_angle(self.mob.yaw, target_yaw, 30.0);
                        if self.ai.advance_ranged_attack(20, has_los) {
                            let snowball_id = *self.next_entity_id;
                            *self.next_entity_id += 1;
                            let sy = self.mob.y + 1.6;
                            let hdist = (dx * dx + dz * dz).sqrt();
                            let aim_dy = (ty + 0.9) - sy + hdist * 0.2;
                            let len = (dx * dx + aim_dy * aim_dy + dz * dz).sqrt().max(0.01);
                            let (svx, svy, svz) = ((dx / len) * 1.6, (aim_dy / len) * 1.6, (dz / len) * 1.6);
                            broadcast_dim(
                                self.players,
                                self.mob.dimension,
                                &pkt_spawn_object(snowball_id, 61, self.mob.x, sy, self.mob.z, 0.0, target_yaw, self.mob.entity_id, svx, svy, svz),
                            );
                            let throw_pitch = 1.0 / (self.world.rng.next_float() * 0.4 + 0.8);
                            broadcast_sound_near(
                                self.players,
                                self.mob.dimension,
                                "random.bow",
                                self.mob.x,
                                sy,
                                self.mob.z,
                                1.0,
                                throw_pitch,
                            );
                            self.world.projectile_shooters.insert(snowball_id, (self.mob.entity_id, self.mob.mob_type));
                            self.world.projectiles.push(ActiveProjectile {
                                entity_id: snowball_id,
                                kind: ProjectileKind::Snowball,
                                owner_conn_id: 0,
                                dimension: self.mob.dimension,
                                x: self.mob.x,
                                y: sy,
                                z: self.mob.z,
                                vx: svx,
                                vy: svy,
                                vz: svz,
                                yaw: target_yaw,
                                pitch: 0.0,
                                gravity: 0.03,
                                drag: 0.99,
                                age_ticks: 0,
                                potion_damage: 0,
                                bow_power: 0,
                                bow_punch: 0,
                                bow_flame: false,
                                eye_target_x: 0.0,
                                eye_target_y: 0.0,
                                eye_target_z: 0.0,
                                eye_drop_on_despawn: false,
                                in_ground: false,
                                stuck_block: None,
                                can_pickup: false,
                                ticks_in_ground: 0,
                            });
                        }
                    }
                    66 => {
                        // Witch: Splash Potions (suppressed while drinking a self-potion per `EntityWitch.java:174`)
                        let is_drinking = self
                            .world
                            .mob_extra
                            .get(&self.mob.entity_id)
                            .is_some_and(|e| e.witch_drink_ticks > 0);
                        self.ai.strafe_timer = if visible {
                            self.ai.strafe_timer.saturating_add(1)
                        } else {
                            0
                        };
                        if dist <= max_range && self.ai.strafe_timer >= 20 {
                            self.mob.path.clear();
                            self.ai.move_helper.clear();
                        } else {
                            self.nav_goal = Some((
                                chase_goal(tx, ty, tz, self.mob_width),
                                speed_mult,
                            ));
                        }
                        if self.ai.advance_ranged_attack(60, has_los) && !is_drinking {
                            let hdist = (dx * dx + dz * dz).sqrt();
                            let potion_dmg: i16 = if let Some((p_hp, p_slow, p_pois, p_weak)) = p_state {
                                if hdist >= 8.0 && !p_slow {
                                    32698
                                } else if p_hp >= 8.0 && !p_pois {
                                    32660
                                } else if hdist <= 3.0 && !p_weak && self.world.rng.next_float() < 0.25 {
                                    32696
                                } else {
                                    32732
                                }
                            } else {
                                32732
                            };
                            let potion_entity_id = *self.next_entity_id;
                            *self.next_entity_id += 1;
                            let sy = self.mob.y + 1.5;
                            let aim_dy = (ty + 1.1) - sy + hdist * 0.2;
                            let len = (dx * dx + aim_dy * aim_dy + dz * dz).sqrt().max(0.01);
                            let (pvx, pvy, pvz) = ((dx / len) * 0.75, (aim_dy / len) * 0.75, (dz / len) * 0.75);
                            let throw_pitch = 0.4 / (self.world.rng.next_float() * 0.4 + 0.8);
                            broadcast_sound_near(
                                self.players,
                                self.mob.dimension,
                                "random.bow",
                                self.mob.x,
                                sy,
                                self.mob.z,
                                1.0,
                                throw_pitch,
                            );
                            broadcast_dim(
                                self.players,
                                self.mob.dimension,
                                &pkt_spawn_object(potion_entity_id, 73, self.mob.x, sy, self.mob.z, 0.0, target_yaw, i32::from(potion_dmg), pvx, pvy, pvz),
                            );
                            self.world.projectile_shooters.insert(potion_entity_id, (self.mob.entity_id, self.mob.mob_type));
                            self.world.projectiles.push(ActiveProjectile {
                                entity_id: potion_entity_id,
                                kind: ProjectileKind::SplashPotion,
                                owner_conn_id: 0,
                                dimension: self.mob.dimension,
                                x: self.mob.x,
                                y: sy,
                                z: self.mob.z,
                                vx: pvx,
                                vy: pvy,
                                vz: pvz,
                                yaw: target_yaw,
                                pitch: 0.0,
                                gravity: 0.05,
                                drag: 0.99,
                                age_ticks: 0,
                                potion_damage: potion_dmg,
                                bow_power: 0,
                                bow_punch: 0,
                                bow_flame: false,
                                eye_target_x: 0.0,
                                eye_target_y: 0.0,
                                eye_target_z: 0.0,
                                eye_drop_on_despawn: false,
                                in_ground: false,
                                stuck_block: None,
                                can_pickup: false,
                                ticks_in_ground: 0,
                            });
                        }
                    }
                    68 => {
                        // AIGuardianAttack starts at -10. Store elapsed ticks so
                        // DW 17 starts at 10 and damage lands at 70 or 90.
                        self.ai.look_helper.set_look_position(tx, ty + te, tz, 90.0, 90.0);
                        self.mob.path.clear();
                        self.ai.move_helper.clear();
                        if !visible {
                            self.ai.attack_target = None;
                            return;
                        }
                        let extra = self.world.mob_extra.entry(self.mob.entity_id).or_default();
                        let is_elder = extra.is_elder;
                        extra.guardian_beam_ticks += 1;
                        let bt = extra.guardian_beam_ticks;
                        if bt == 10 {
                            broadcast_dim(self.players, self.mob.dimension, &pkt_entity_status(self.mob.entity_id, 21));
                            broadcast_dim(self.players, self.mob.dimension, &pkt_md_int(self.mob.entity_id, 17, tgt_eid));
                        }
                        if bt >= if is_elder { 70 } else { 90 } {
                            // Exact vanilla `EntityGuardian.java:495-509`:
                            // `causeIndirectMagicDamage` is NOT difficulty-scaled (1.0 + HARD?2.0 + elder?2.0),
                            // whereas `causeMobDamage` (6.0 / 8.0) IS difficulty-scaled; clear attack target after firing!
                            let magic_dmg = if self.difficulty >= 3 { 3.0 } else { 1.0 }
                                + if is_elder { 2.0 } else { 0.0 };
                            let melee_dmg = scale_mob_damage(if is_elder { 8.0 } else { 6.0 }, self.difficulty);
                            if let VanillaAiTarget::Player(cid) = tgt {
                                let gname = if is_elder { "Elder Guardian" } else { "Guardian" };
                                self.effects.pending_player_hits.push(PendingPlayerHit {
                                    conn_id: cid,
                                    damage: magic_dmg,
                                    source: DamageSourceKind::Magic,
                                    reason: format!("was killed by {gname}"),
                                    attacker_eid: Some(self.mob.entity_id),
                                    knockback: None,
                                    on_hit_effect: None,
                                    on_hit_fire: None,
                                });
                                self.effects.pending_player_hits.push(PendingPlayerHit {
                                    conn_id: cid,
                                    damage: melee_dmg,
                                    source: DamageSourceKind::Melee,
                                    reason: format!("was killed by {gname}"),
                                    attacker_eid: Some(self.mob.entity_id),
                                    knockback: Some((dx, dz, 0.0)),
                                    on_hit_effect: None,
                                    on_hit_fire: None,
                                });
                            } else {
                                self.deal_melee_damage(tgt, melee_dmg + magic_dmg, dx, dz, 0.2);
                            }
                            self.ai.attack_target = None;
                        }
                    }
                    56 => {
                        // Ghast charge advances only with sight, decays one
                        // tick at a time behind cover, and restarts at -40.
                        let desired_y = (ty + 8.0).clamp(10.0, 120.0);
                        self.mob.vy += ((desired_y - self.mob.y).clamp(-4.0, 4.0) * 0.02 - self.mob.vy) * 0.15;
                        if dist > 28.0 {
                            self.direct_move_dir = Some((dx / dist, dz / dist, speed_mult));
                        } else if dist < 12.0 {
                            self.direct_move_dir = Some((-dx / dist, -dz / dist, speed_mult));
                        }
                        let can_charge = visible && dist < 64.0;
                        let timer = &mut self.world.mob_extra.entry(self.mob.entity_id).or_default().ghast_charge_ticks;
                        let was_attacking = *timer > 10;
                        if can_charge {
                            *timer += 1;
                        } else if *timer > 0 {
                            *timer -= 1;
                        }
                        if can_charge && *timer == 10 {
                            let gpos = BlockPos::new(
                                self.mob.x.floor() as i32,
                                self.mob.y.floor() as i32,
                                self.mob.z.floor() as i32,
                            );
                            broadcast_effect_near(self.players, self.mob.dimension, 1007, gpos, 0);
                        }
                        let fire = *timer == 20;
                        if fire {
                            *timer = -40;
                        }
                        let attacking = *timer > 10;
                        if was_attacking != attacking {
                            broadcast_dim(self.players, self.mob.dimension, &pkt_entity_metadata_byte(self.mob.entity_id, 16, u8::from(attacking)));
                        }
                        if fire {
                            let fireball_id = *self.next_entity_id;
                            *self.next_entity_id += 1;
                            // EntityLivingBase.getLook uses head yaw, even when
                            // the body has already turned towards the target.
                            let angle = -self.mob.head_yaw * 0.017453292_f32 - std::f32::consts::PI;
                            let pitch_cos = valkyria_core::jmath::cos(-self.mob.pitch * 0.017453292_f32);
                            let sx = self.mob.x - f64::from(valkyria_core::jmath::sin(angle) * pitch_cos) * 4.0;
                            let sz = self.mob.z - f64::from(valkyria_core::jmath::cos(angle) * pitch_cos) * 4.0;
                            let sy = self.mob.y + 2.5;
                            let dx = tx - sx;
                            let dz = tz - sz;
                            let ddy = (ty + 0.9) - sy;
                            let d3 = (dx * dx + ddy * ddy + dz * dz).sqrt().max(0.1);
                            let (fvx, fvy, fvz) = ((dx / d3) * 0.8, (ddy / d3) * 0.8, (dz / d3) * 0.8);
                            let gpos = BlockPos::new(
                                self.mob.x.floor() as i32,
                                self.mob.y.floor() as i32,
                                self.mob.z.floor() as i32,
                            );
                            broadcast_dim(
                                self.players,
                                self.mob.dimension,
                                &pkt_spawn_object(fireball_id, 63, sx, sy, sz, 0.0, target_yaw, self.mob.entity_id, fvx, fvy, fvz),
                            );
                            broadcast_effect_near(self.players, self.mob.dimension, 1008, gpos, 0);
                            self.world.projectile_shooters.insert(fireball_id, (self.mob.entity_id, self.mob.mob_type));
                            self.world.projectiles.push(ActiveProjectile {
                                entity_id: fireball_id,
                                kind: ProjectileKind::Fireball,
                                owner_conn_id: 0,
                                dimension: self.mob.dimension,
                                x: sx,
                                y: sy,
                                z: sz,
                                vx: fvx,
                                vy: fvy,
                                vz: fvz,
                                yaw: target_yaw,
                                pitch: 0.0,
                                gravity: 0.0,
                                drag: 1.0,
                                age_ticks: 0,
                                potion_damage: 1,
                                bow_power: 1,
                                bow_punch: 0,
                                bow_flame: true,
                                eye_target_x: 0.0,
                                eye_target_y: 0.0,
                                eye_target_z: 0.0,
                                eye_drop_on_despawn: false,
                                in_ground: false,
                                stuck_block: None,
                                can_pickup: false,
                                ticks_in_ground: 0,
                            });
                        }
                    }
                    61 => {
                        // Blaze 3-fireball burst (`EntityBlaze.java:208, 226-236`):
                        // tracks up to 48 blocks, flies closer when `dist >= 16`, ONLY shoots within 16 blocks with Gaussian spread `sqrt(dist)*0.5`!
                        if self.mob.y < ty + 0.5 {
                            self.mob.vy += (0.3 - self.mob.vy) * 0.25;
                        }
                        if dist > 12.0 {
                            self.direct_move_dir = Some((dx / dist, dz / dist, speed_mult));
                        }
                        let extra = self.world.mob_extra.entry(self.mob.entity_id).or_default();
                        extra.blaze_charge_ticks = extra.blaze_charge_ticks.saturating_sub(1);
                        let ready = self.mob.attack_cooldown == 0 && extra.blaze_charge_ticks == 0;
                        if dist < 2.0 && ready {
                            self.mob.attack_cooldown = 20;
                            let damage = scale_mob_damage(
                                ((self.spec.melee_damage + self.eff_dmg_bonus) * self.eff_dmg_mult)
                                    .max(0.0),
                                self.difficulty,
                            );
                            self.deal_melee_damage(tgt, damage, dx, dz, 0.25);
                        } else if (2.0..16.0).contains(&dist) && ready {
                            // One charge, three shots six ticks apart, then
                            // the unlit cooldown starts six ticks later.
                            let (fire_now, set_meta) = match extra.blaze_burst_left {
                                0 => {
                                    extra.blaze_charge_ticks = 60;
                                    extra.blaze_burst_left = 4;
                                    (false, Some(1u8))
                                }
                                1 => {
                                    extra.blaze_burst_left = 0;
                                    self.mob.attack_cooldown = 100;
                                    (false, Some(0u8))
                                }
                                _ => {
                                    extra.blaze_burst_left -= 1;
                                    self.mob.attack_cooldown = 6;
                                    (true, None)
                                }
                            };
                            if let Some(flag) = set_meta {
                                broadcast_dim(self.players, self.mob.dimension, &pkt_entity_metadata_byte(self.mob.entity_id, 16, flag));
                            }
                            if fire_now {
                                let fireball_id = *self.next_entity_id;
                                *self.next_entity_id += 1;
                                let sy = self.mob.y + 1.4;
                                let spread = dist.sqrt() * 0.5;
                                let sdx = dx + (self.world.rng.next_double() - self.world.rng.next_double()) * spread;
                                let ddy = (ty + 1.0) - sy;
                                let sdz = dz + (self.world.rng.next_double() - self.world.rng.next_double()) * spread;
                                let d3 = (sdx * sdx + ddy * ddy + sdz * sdz).sqrt().max(0.1);
                                let (fvx, fvy, fvz) = ((sdx / d3) * 0.7, (ddy / d3) * 0.7, (sdz / d3) * 0.7);
                                broadcast_dim(
                                    self.players,
                                    self.mob.dimension,
                                    &pkt_spawn_object(fireball_id, 64, self.mob.x, sy, self.mob.z, 0.0, target_yaw, self.mob.entity_id, fvx, fvy, fvz),
                                );
                                // Vanilla `EntityBlaze.java:227`: `S28(1009)` quiet fireball shoot sound!
                                let bpos = BlockPos::new(
                                    self.mob.x.floor() as i32,
                                    self.mob.y.floor() as i32,
                                    self.mob.z.floor() as i32,
                                );
                                broadcast_effect_near(self.players, self.mob.dimension, 1009, bpos, 0);
                                self.world.projectile_shooters.insert(fireball_id, (self.mob.entity_id, self.mob.mob_type));
                                self.world.projectiles.push(ActiveProjectile {
                                    entity_id: fireball_id,
                                    kind: ProjectileKind::Fireball,
                                    owner_conn_id: 0,
                                    dimension: self.mob.dimension,
                                    x: self.mob.x,
                                    y: sy,
                                    z: self.mob.z,
                                    vx: fvx,
                                    vy: fvy,
                                    vz: fvz,
                                    yaw: target_yaw,
                                    pitch: 0.0,
                                    gravity: 0.0,
                                    drag: 1.0,
                                    age_ticks: 0,
                                    potion_damage: 0,
                                    bow_power: 0,
                                    bow_punch: 0,
                                    bow_flame: true,
                                    eye_target_x: 0.0,
                                    eye_target_y: 0.0,
                                    eye_target_z: 0.0,
                                    eye_drop_on_despawn: false,
                                    in_ground: false,
                                    stuck_block: None,
                                    can_pickup: false,
                                    ticks_in_ground: 0,
                                });
                            }
                        }
                    }
                    64 => {
                        // Exact vanilla 1.8.9 `EntityWither.onLivingUpdate` (`EntityWither.java:108-133`)
                        // + `EntityAIArrowAttack(1.0, 40, 20.0F)` (`EntityWither.java:61, 282-286, 378-404`):
                        // - Hover `+5.0` above target while unarmored, descend to `ty` once armored (`hp <= 150.0`)!
                        // - Accelerate `(0.5 - vy) * 0.6` upward and `(dir * 0.5 - v) * 0.6` horizontally when `hdist^2 > 9.0`.
                        let is_armored = self.mob.hp <= 150.0;
                        if self.mob.y < ty || (!is_armored && self.mob.y < ty + 5.0) {
                            if self.mob.vy < 0.0 {
                                self.mob.vy = 0.0;
                            }
                            self.mob.vy += (0.5 - self.mob.vy) * 0.6000000238418579;
                        }
                        let hdist_sq = dx * dx + dz * dz;
                        if hdist_sq > 9.0 {
                            let hdist = hdist_sq.sqrt().max(0.001);
                            self.mob.vx += (dx / hdist * 0.5 - self.mob.vx) * 0.6000000238418579;
                            self.mob.vz += (dz / hdist * 0.5 - self.mob.vz) * 0.6000000238418579;
                        }
                        if self.mob.vx * self.mob.vx + self.mob.vz * self.mob.vz > 0.05000000074505806 {
                            self.mob.yaw =
                                (self.mob.vz.atan2(self.mob.vx).to_degrees() as f32) - 90.0;
                        }
                        if self.ai.wither_main_target != tgt_eid {
                            self.ai.wither_main_target = tgt_eid;
                            broadcast_dim(
                                self.players,
                                self.mob.dimension,
                                &pkt_md_int(self.mob.entity_id, 17, tgt_eid),
                            );
                        }
                        if self.ai.advance_ranged_attack(40, has_los) {
                            let is_blue = self.world.rng.next_int(1000) == 0;
                            let skull_id = *self.next_entity_id;
                            *self.next_entity_id += 1;
                            // Exact `EntityWither.func_82208_v(0)`: `posY + 3.0`
                            let sy = self.mob.y + 3.0;
                            let ddy = (ty + te * 0.5) - sy;
                            let d3 = (dx * dx + ddy * ddy + dz * dz).sqrt().max(0.1);
                            let (wvx, wvy, wvz) = ((dx / d3) * 0.85, (ddy / d3) * 0.85, (dz / d3) * 0.85);
                            let wpos = BlockPos::new(
                                self.mob.x.floor() as i32,
                                sy.floor() as i32,
                                self.mob.z.floor() as i32,
                            );
                            broadcast_effect_near(self.players, self.mob.dimension, 1014, wpos, 0);
                            broadcast_dim(
                                self.players,
                                self.mob.dimension,
                                &pkt_spawn_object(skull_id, 66, self.mob.x, sy, self.mob.z, 0.0, target_yaw, self.mob.entity_id, wvx, wvy, wvz),
                            );
                            if is_blue {
                                self.world.blue_wither_skulls.insert(skull_id);
                                broadcast_dim(self.players, self.mob.dimension, &pkt_entity_metadata_byte(skull_id, 10, 1));
                            }
                            self.world.projectile_shooters.insert(skull_id, (self.mob.entity_id, self.mob.mob_type));
                            self.world.projectiles.push(ActiveProjectile {
                                entity_id: skull_id,
                                kind: ProjectileKind::WitherSkull,
                                owner_conn_id: 0,
                                dimension: self.mob.dimension,
                                x: self.mob.x,
                                y: sy,
                                z: self.mob.z,
                                vx: wvx,
                                vy: wvy,
                                vz: wvz,
                                yaw: target_yaw,
                                pitch: 0.0,
                                gravity: 0.0,
                                drag: 1.0,
                                age_ticks: 0,
                                potion_damage: 0,
                                bow_power: 0,
                                bow_punch: 0,
                                bow_flame: false,
                                eye_target_x: 0.0,
                                eye_target_y: 0.0,
                                eye_target_z: 0.0,
                                eye_drop_on_despawn: false,
                                in_ground: false,
                                stuck_block: None,
                                can_pickup: false,
                                ticks_in_ground: 0,
                            });
                        }
                    }
                    _ => {}
                }
            }
            other => self.update_passive_goal(other),
        }
    }
}
