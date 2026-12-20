use valkyria_core::BlockPos;
use valkyria_nbt::ItemStack;
use valkyria_nbt::commands_and_loot::{BlockLootContext, compute_block_drops};

use super::LiveMobAiCtx;
use crate::*;

impl<'a, 'e> LiveMobAiCtx<'a, 'e> {
    pub(super) fn update_passive_goal(&mut self, goal: VanillaAiGoal) {
        match goal {
            VanillaAiGoal::Mate { speed_mult } => {
                if let Some((_, lx, ly, lz)) = self.find_nearest_love_partner() {
                    self.ai.look_helper.set_look_position(lx, ly + 0.8, lz, 10.0, 20.0);
                    self.nav_goal = Some((
                        BlockPos::new(lx.floor() as i32, ly.floor() as i32, lz.floor() as i32),
                        speed_mult,
                    ));
                }
            }
            VanillaAiGoal::Tempt { speed_mult, .. } => {
                if let Some((d2, tp)) = self.find_tempting_player() {
                    let (px, py, pz, pe) = (tp.x, tp.y, tp.z, tp.eye_height);
                    self.ai.look_helper.set_look_position(px, py + pe, pz, 30.0, 30.0);
                    if d2 >= 6.25 {
                        self.nav_goal = Some((
                            BlockPos::new(px.floor() as i32, py.floor() as i32, pz.floor() as i32),
                            speed_mult,
                        ));
                    }
                }
            }
            VanillaAiGoal::FollowParent { speed_mult } => {
                if let Some((d2, parent)) = self.find_nearest_parent()
                    && d2 >= 9.0
                {
                    let (px, py, pz) = (parent.x, parent.y, parent.z);
                    self.nav_goal = Some((
                        BlockPos::new(px.floor() as i32, py.floor() as i32, pz.floor() as i32),
                        speed_mult,
                    ));
                }
            }
            VanillaAiGoal::FollowOwner { speed_mult, max_dist, .. } => {
                if let Some(o) = self.find_owner_snap() {
                    let (ox, oy, oz, oe) = (o.x, o.y, o.z, o.eye_height);
                    let d2 = (ox - self.mob.x).powi(2) + (oy - self.mob.y).powi(2) + (oz - self.mob.z).powi(2);
                    self.ai.look_helper.set_look_position(ox, oy + oe, oz, 10.0, 20.0);
                    let is_leashed = self.mob.leashed_to_player.is_some()
                        || self.mob.leashed_to_fence.is_some();
                    if d2 > 144.0 && !is_leashed {
                        let (oxi, oyi, ozi) = (ox.floor() as i32, oy.floor() as i32, oz.floor() as i32);
                        'tp: for dxi in -2..=2i32 {
                            for dzi in -2..=2i32 {
                                if dxi.abs() < 2 && dzi.abs() < 2 {
                                    continue;
                                }
                                let below = BlockPos::new(oxi + dxi, oyi - 1, ozi + dzi);
                                let feet = BlockPos::new(oxi + dxi, oyi, ozi + dzi);
                                let head = BlockPos::new(oxi + dxi, oyi + 1, ozi + dzi);
                                let below_block_id = self.world.get_block_in_dim(self.mob.dimension, below) >> 4;
                                let feet_block_id = self.world.get_block_in_dim(self.mob.dimension, feet) >> 4;
                                let head_block_id = self.world.get_block_in_dim(self.mob.dimension, head) >> 4;
                                let safe_hazard = |block_id: u16| !matches!(block_id, 8 | 9 | 10 | 11 | 51 | 81);
                                if (0..254).contains(&below.y)
                                    && is_projectile_blocking(below_block_id)
                                    && safe_hazard(below_block_id)
                                    && !is_projectile_blocking(feet_block_id)
                                    && safe_hazard(feet_block_id)
                                    && !is_projectile_blocking(head_block_id)
                                    && safe_hazard(head_block_id)
                                {
                                    self.mob.x = f64::from(feet.x) + 0.5;
                                    self.mob.y = f64::from(feet.y);
                                    self.mob.z = f64::from(feet.z) + 0.5;
                                    self.mob.path.clear();
                                    break 'tp;
                                }
                            }
                        }
                    } else if d2 > max_dist * max_dist {
                        self.nav_goal = Some((
                            BlockPos::new(ox.floor() as i32, oy.floor() as i32, oz.floor() as i32),
                            speed_mult,
                        ));
                    }
                }
            }
            VanillaAiGoal::OcelotSit { speed_mult } => {
                if let Some(sit_pos) = self.ai.cat_sit_target {
                    self.ai.cat_sit_ticks = self.ai.cat_sit_ticks.saturating_add(1);
                    let dx = (f64::from(sit_pos.x) + 0.5) - self.mob.x;
                    let dz = (f64::from(sit_pos.z) + 0.5) - self.mob.z;
                    if dx * dx + dz * dz <= 1.0 {
                        // Sit atop Chest / Lit Furnace / Bed Foot (`EntityAIOcelotSit.java:49`: `DW 16 |= 0x01`)!
                        self.mob.path.clear();
                        self.ai.move_helper.clear();
                        self.set_cat_perch_sitting(true);
                    } else {
                        self.set_cat_perch_sitting(false);
                        self.nav_goal = Some((sit_pos, speed_mult));
                    }
                }
            }
            VanillaAiGoal::MoveIndoors => {
                if let Some(gpos) = self.ai.active_goal_pos {
                    let dx = (f64::from(gpos.x) + 0.5) - self.mob.x;
                    let dz = (f64::from(gpos.z) + 0.5) - self.mob.z;
                    if dx * dx + dz * dz <= 1.0 {
                        self.ai.active_goal_pos = None;
                        self.ai.active_goal_timer = 0;
                    } else {
                        self.ai.active_goal_timer = self.ai.active_goal_timer.saturating_sub(1);
                        self.nav_goal = Some((gpos, 0.6));
                    }
                }
            }
            VanillaAiGoal::HarvestFarmland { speed_mult } => {
                let vpos = BlockPos::new(
                    self.mob.x.floor() as i32,
                    self.mob.y.floor() as i32,
                    self.mob.z.floor() as i32,
                );
                for dx_c in -1..=1 {
                    for dz_c in -1..=1 {
                        for dy_c in 0..=1 {
                            let candidate_pos = BlockPos::new(vpos.x + dx_c, vpos.y + dy_c, vpos.z + dz_c);
                            let cst = self.world.get_block_in_dim(self.mob.dimension, candidate_pos);
                            let cbid = cst >> 4;
                            if matches!(cbid, 59 | 141 | 142) && (cst & 0x0F) == 7 {
                                let replanted = cbid << 4;
                                self.world.set_block_in_dim(self.mob.dimension, candidate_pos, replanted);
                                broadcast_dim(self.players, self.mob.dimension, &pkt_block_change(candidate_pos, replanted));
                                broadcast_effect_near(
                                    self.players,
                                    self.mob.dimension,
                                    2001,
                                    candidate_pos,
                                    i32::from(cbid) | (7 << 12),
                                );
                                self.ai.active_goal_pos = None;
                                self.ai.active_goal_timer = 0;
                                return;
                            }
                        }
                    }
                }
                if let Some(gpos) = self.ai.active_goal_pos {
                    self.ai.active_goal_timer = self.ai.active_goal_timer.saturating_sub(1);
                    self.nav_goal = Some((gpos, speed_mult));
                }
            }
            VanillaAiGoal::RaidGarden { speed_mult } => {
                if let Some(cpos) = self.ai.active_goal_pos {
                    let dx = (f64::from(cpos.x) + 0.5) - self.mob.x;
                    let dz = (f64::from(cpos.z) + 0.5) - self.mob.z;
                    if dx * dx + dz * dz <= 2.25 {
                        let st = self.world.get_block_in_dim(self.mob.dimension, cpos);
                        // Exact vanilla 1.8.9 `EntityRabbit.AIRaidFarm` (`EntityRabbit.java:472-476`):
                        // destroys mature age-7 carrot block to air (decrementing age was a 1.9+ change)!
                        if (st >> 4) == 141 && (st & 0x0F) == 7 {
                            self.world.set_block_in_dim(self.mob.dimension, cpos, block_states::AIR);
                            broadcast_dim(self.players, self.mob.dimension, &pkt_block_change(cpos, block_states::AIR));
                            broadcast_effect_near(self.players, self.mob.dimension, 2001, cpos, 141 | (7 << 12));
                            if self.world.gamerules.do_tile_drops {
                                let ctx = BlockLootContext::new(141, 7);
                                let drops = compute_block_drops(&ctx, &mut self.world.rng);
                                for d in drops.items {
                                    spawn_dropped_item_at_in_dim(
                                        self.mob.dimension,
                                        f64::from(cpos.x) + 0.5,
                                        f64::from(cpos.y) + 0.5,
                                        f64::from(cpos.z) + 0.5,
                                        ItemStack::new(d.item_id, d.count, d.metadata),
                                        10,
                                        self.world,
                                        self.players,
                                        self.next_entity_id,
                                    );
                                }
                            }
                        }
                        self.ai.active_goal_pos = None;
                        self.ai.active_goal_timer = 0;
                    } else {
                        self.ai.active_goal_timer = self.ai.active_goal_timer.saturating_sub(1);
                        self.nav_goal = Some((cpos, speed_mult));
                    }
                }
            }
            VanillaAiGoal::EatGrass => {
                self.ai.sheep_eat_ticks = self.ai.sheep_eat_ticks.saturating_sub(1);
                self.mob.pitch = 40.0;
                self.mob.path.clear();
                self.ai.move_helper.clear();
                if self.ai.sheep_eat_ticks == 4 {
                    let sbx = self.mob.x.floor() as i32;
                    let sby = self.mob.y.floor() as i32;
                    let sbz = self.mob.z.floor() as i32;
                    let sfeet = BlockPos::new(sbx, sby, sbz);
                    let sbelow = BlockPos::new(sbx, sby - 1, sbz);
                    let fst = self.world.get_block_in_dim(self.mob.dimension, sfeet);
                    let below_state = self.world.get_block_in_dim(self.mob.dimension, sbelow);
                    let ate_tall = (fst >> 4) == 31 && (fst & 0x0F) == 1;
                    let ate_grass = !ate_tall && (below_state >> 4) == 2;
                    if ate_tall || ate_grass {
                        if self.mob_griefing {
                            if ate_tall {
                                self.world.set_block_in_dim(self.mob.dimension, sfeet, block_states::AIR);
                                broadcast_dim(self.players, self.mob.dimension, &pkt_block_change(sfeet, block_states::AIR));
                                broadcast_effect_near(self.players, self.mob.dimension, 2001, sfeet, 31 | (1 << 12));
                            } else {
                                broadcast_effect_near(self.players, self.mob.dimension, 2001, sbelow, 2);
                                self.world.set_block_in_dim(self.mob.dimension, sbelow, 3 << 4);
                                broadcast_dim(self.players, self.mob.dimension, &pkt_block_change(sbelow, 3 << 4));
                            }
                        }
                        if self.mob.sheared {
                            self.mob.sheared = false;
                            broadcast_dim(
                                self.players,
                                self.mob.dimension,
                                &pkt_entity_metadata_sheep(self.mob.entity_id, self.mob.sheep_color, false),
                            );
                        }
                        if self.mob.is_baby {
                            self.mob.growth_ticks = (self.mob.growth_ticks + 1200).min(0);
                        }
                    }
                }
            }
            VanillaAiGoal::EndermanBlockCarry => {
                if !self.mob_griefing {
                    return;
                }
                let carried = self
                    .world
                    .mob_extra
                    .get(&self.mob.entity_id)
                    .and_then(|e| e.enderman_carried_block)
                    .or(self.ai.enderman_carried_block);
                if let Some((cbid, cmeta)) = carried {
                    // Exact `EntityEnderman.AIPlaceBlock`: 1/2000 chance per tick
                    if self.world.rng.next_int(2000) == 0 {
                        let px = (self.mob.x - 1.0 + self.world.rng.next_double() * 2.0).floor() as i32;
                        let py = (self.mob.y + self.world.rng.next_double() * 2.0).floor() as i32;
                        let pz = (self.mob.z - 1.0 + self.world.rng.next_double() * 2.0).floor() as i32;
                        if (1..254).contains(&py) {
                            let target = BlockPos::new(px, py, pz);
                            let below = BlockPos::new(px, py - 1, pz);
                            if (self.world.get_block_in_dim(self.mob.dimension, target) >> 4) == 0
                                && is_projectile_blocking(self.world.get_block_in_dim(self.mob.dimension, below) >> 4)
                            {
                                let st = (cbid << 4) | u16::from(cmeta & 0x0F);
                                self.world.set_block_in_dim(self.mob.dimension, target, st);
                                broadcast_dim(self.players, self.mob.dimension, &pkt_block_change(target, st));
                                self.ai.enderman_carried_block = None;
                                self.world
                                    .mob_extra
                                    .entry(self.mob.entity_id)
                                    .or_default()
                                    .enderman_carried_block = None;
                                broadcast_dim(self.players, self.mob.dimension, &pkt_md_short(self.mob.entity_id, 16, 0));
                                broadcast_dim(self.players, self.mob.dimension, &pkt_entity_metadata_byte(self.mob.entity_id, 17, 0));
                            }
                        }
                    }
                } else if self.world.rng.next_int(20) == 0 {
                    // Exact `EntityEnderman.AITakeBlock`: 1/20 chance per tick
                    let px = (self.mob.x - 2.0 + self.world.rng.next_double() * 4.0).floor() as i32;
                    let py = (self.mob.y + self.world.rng.next_double() * 3.0).floor() as i32;
                    let pz = (self.mob.z - 2.0 + self.world.rng.next_double() * 4.0).floor() as i32;
                    if (1..254).contains(&py) {
                        let block_pos = BlockPos::new(px, py, pz);
                        let st = self.world.get_block_in_dim(self.mob.dimension, block_pos);
                        let block_id = st >> 4;
                        if is_enderman_carriable(block_id) {
                            let meta = (st & 0x0F) as u8;
                            self.world.set_block_in_dim(self.mob.dimension, block_pos, block_states::AIR);
                            broadcast_dim(self.players, self.mob.dimension, &pkt_block_change(block_pos, block_states::AIR));
                            self.ai.enderman_carried_block = Some((block_id, meta));
                            self.world
                                .mob_extra
                                .entry(self.mob.entity_id)
                                .or_default()
                                .enderman_carried_block = Some((block_id, meta));
                            // Exact vanilla `EntityEnderman.java:281` + `Block.java:123`: DW 16 encodes `(meta << 12) | bid`!
                            let packed_state = ((u16::from(meta & 0x0F) << 12) | block_id) as i16;
                            broadcast_dim(self.players, self.mob.dimension, &pkt_md_short(self.mob.entity_id, 16, packed_state));
                            broadcast_dim(self.players, self.mob.dimension, &pkt_entity_metadata_byte(self.mob.entity_id, 17, meta));
                        }
                    }
                }
            }
            VanillaAiGoal::BatRoost => {
                // Exact vanilla 1.8.9 `EntityBat.java:86-142`
                let bx = self.mob.x.floor() as i32;
                let by = self.mob.y.floor() as i32;
                let bz = self.mob.z.floor() as i32;
                let bat_pos = BlockPos::new(bx, by, bz);
                let above_solid = is_projectile_blocking(
                    self.world
                        .get_block_in_dim(self.mob.dimension, BlockPos::new(bx, (by + 1).min(255), bz))
                        >> 4,
                );
                let player_near = self.player_snaps.iter().any(|p| {
                    p.dim == self.mob.dimension
                        && !p.is_dead
                        && (p.x - self.mob.x).powi(2) + (p.y - self.mob.y).powi(2) + (p.z - self.mob.z).powi(2) <= 16.0
                });
                if self.ai.bat_hanging {
                    if !above_solid || player_near {
                        self.ai.bat_hanging = false;
                        broadcast_dim(self.players, self.mob.dimension, &pkt_entity_metadata_byte(self.mob.entity_id, 16, 0));
                        broadcast_effect_near(self.players, self.mob.dimension, 1015, bat_pos, 0);
                    } else {
                        self.mob.vx = 0.0;
                        self.mob.vy = 0.0;
                        self.mob.vz = 0.0;
                        self.mob.y = self.mob.y.floor() + 1.0 - self.mob_height;
                        if self.world.rng.next_int(200) == 0 {
                            self.mob.head_yaw = wrap_deg_180(self.world.rng.next_int(360) as f32);
                        }
                        return;
                    }
                }
                // Free 3D Bat flight (`EntityBat.java:116-140`)
                if let Some(sp) = self.ai.bat_spawn_pos
                    && (sp.y < 1 || (self.world.get_block_in_dim(self.mob.dimension, sp) >> 4) != 0)
                {
                    self.ai.bat_spawn_pos = None;
                }
                let need_new_sp = match self.ai.bat_spawn_pos {
                    None => true,
                    Some(sp) => {
                        let ddx = sp.x - (self.mob.x as i32);
                        let ddy = sp.y - (self.mob.y as i32);
                        let ddz = sp.z - (self.mob.z as i32);
                        self.world.rng.next_int(30) == 0
                            || (ddx * ddx + ddy * ddy + ddz * ddz) < 4
                    }
                };
                if need_new_sp {
                    let sx = (self.mob.x as i32)
                        + self.world.rng.next_int(7) as i32
                        - self.world.rng.next_int(7) as i32;
                    let sy = ((self.mob.y as i32) + self.world.rng.next_int(6) as i32 - 2).clamp(2, 240);
                    let sz = (self.mob.z as i32)
                        + self.world.rng.next_int(7) as i32
                        - self.world.rng.next_int(7) as i32;
                    self.ai.bat_spawn_pos = Some(BlockPos::new(sx, sy, sz));
                }
                if let Some(sp) = self.ai.bat_spawn_pos {
                    let dx = f64::from(sp.x) + 0.5 - self.mob.x;
                    let dy = f64::from(sp.y) + 0.1 - self.mob.y;
                    let dz = f64::from(sp.z) + 0.5 - self.mob.z;
                    let sgn = |v: f64| if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 };
                    self.mob.vx += (sgn(dx) * 0.5 - self.mob.vx) * 0.10000000149011612;
                    self.mob.vy += (sgn(dy) * 0.699999988079071 - self.mob.vy) * 0.10000000149011612;
                    self.mob.vz += (sgn(dz) * 0.5 - self.mob.vz) * 0.10000000149011612;
                    if self.mob.vx * self.mob.vx + self.mob.vz * self.mob.vz > 1e-8 {
                        let yaw = (self.mob.vz.atan2(self.mob.vx).to_degrees() as f32) - 90.0;
                        let dyaw = wrap_deg_180(yaw - self.mob.yaw);
                        self.mob.yaw = wrap_deg_180(self.mob.yaw + dyaw);
                        self.mob.head_yaw = self.mob.yaw;
                    }
                }
                if self.world.rng.next_int(100) == 0 && above_solid {
                    self.ai.bat_hanging = true;
                    self.mob.vx = 0.0;
                    self.mob.vy = 0.0;
                    self.mob.vz = 0.0;
                    self.mob.y = self.mob.y.floor() + 1.0 - self.mob_height;
                    broadcast_dim(self.players, self.mob.dimension, &pkt_entity_metadata_byte(self.mob.entity_id, 16, 1));
                }
            }
            VanillaAiGoal::SlimeHop => {
                // Exact vanilla 1.8.9 `EntitySlime` & `EntityMagmaCube` (`AISlimeFloat`, `AISlimeAttack`,
                // `AISlimeFaceRandom`, `AISlimeHop`, `SlimeMoveHelper`)
                let size = self.slime_size.max(1);
                let can_hurt = self.mob.mob_type == 62 || size > 1;
                let range2 = (0.6 * f64::from(size)).powi(2);
                let base_damage = f32::from(size) + if self.mob.mob_type == 62 { 2.0 } else { 0.0 };
                if can_hurt {
                    // EntityPlayer checks all nearby entities every tick.
                    // Contact is independent of the selected target. The
                    // victim's damage immunity throttles repeated hits.
                    let extent = f64::from(0.51000005_f32 * f32::from(size));
                    let reach = extent * 0.5 + f64::from(0.3_f32) + 1.0;
                    for p in self.player_snaps {
                        if p.dim != self.mob.dimension || p.is_dead || !matches!(p.gamemode, 0 | 2) {
                            continue;
                        }
                        let dx = p.x - self.mob.x;
                        let dy = p.y - self.mob.y;
                        let dz = p.z - self.mob.z;
                        if dx.abs() >= reach || dz.abs() >= reach
                            || dy >= extent + 0.5 || dy <= -f64::from(1.8_f32) - 0.5
                            || dx * dx + dy * dy + dz * dz >= range2
                        {
                            continue;
                        }
                        if has_line_of_sight_in_dim(
                            self.world, self.mob.dimension,
                            [self.mob.x, self.mob.y + self.eye_h, self.mob.z],
                            [p.x, p.y + p.eye_height, p.z],
                        ) {
                            let damage = scale_mob_damage(base_damage, self.difficulty);
                            self.deal_melee_damage(VanillaAiTarget::Player(p.conn_id), damage, dx, dz, 0.25);
                        }
                    }
                }
                let mut aggressive = false;
                if let Some(tgt) = self.ai.attack_target
                    && let Some((tx, ty, tz, te, _, _)) = self.resolve_target(tgt)
                {
                    let dx = tx - self.mob.x;
                    let dy = ty - self.mob.y;
                    let dz = tz - self.mob.z;
                    let tyaw = (dz.atan2(dx).to_degrees() as f32) - 90.0;
                    self.mob.yaw = limit_angle(self.mob.yaw, tyaw, 30.0);
                    self.mob.head_yaw = self.mob.yaw;
                    aggressive = can_hurt;
                    if can_hurt && matches!(tgt, VanillaAiTarget::Mob(_))
                        && dx * dx + dy * dy + dz * dz < range2
                        && has_line_of_sight_in_dim(
                            self.world, self.mob.dimension,
                            [self.mob.x, self.mob.y + self.eye_h, self.mob.z],
                            [tx, ty + te, tz],
                        )
                    {
                        self.deal_melee_damage(tgt, base_damage, dx, dz, 0.25);
                    }
                } else if self.mob.on_ground || self.in_water || self.in_lava {
                    // `AISlimeFaceRandom` (`EntitySlime.java:359-366`)
                    if self.ai.slime_face_timer == 0 {
                        self.ai.slime_face_timer = 40 + self.world.rng.next_int(60) as u16;
                        self.ai.slime_target_yaw = wrap_deg_180(self.world.rng.next_int(360) as f32);
                    } else {
                        self.ai.slime_face_timer -= 1;
                    }
                    self.mob.yaw = limit_angle(self.mob.yaw, self.ai.slime_target_yaw, 30.0);
                    self.mob.head_yaw = self.mob.yaw;
                }

                let yaw_rad = f64::from(self.mob.yaw).to_radians();
                let (fwd_x, fwd_z) = (-yaw_rad.sin(), yaw_rad.cos());
                if self.in_water || self.in_lava {
                    // `AISlimeFloat` (`EntitySlime.java:369-391`): hop-swim at speed 1.2
                    if self.world.rng.next_float() < 0.8 {
                        self.ai.jump_helper.set_jumping();
                    }
                    self.direct_move_dir = Some((fwd_x, fwd_z, 1.2));
                } else if self.mob.on_ground {
                    if self.mob.ai_timer == 0 {
                        // Exact vanilla `getJumpDelay`: Slime `10..30`, MagmaCube 4x (`40..120`), `/ 3` when attacking
                        let mut delay = 10 + self.world.rng.next_int(20);
                        if self.mob.mob_type == 62 {
                            delay *= 4;
                        }
                        if aggressive {
                            delay /= 3;
                        }
                        self.mob.ai_timer = delay.max(1) as u16;
                        self.ai.jump_helper.set_jumping();
                        self.direct_move_dir = Some((fwd_x, fwd_z, 1.0));
                        let hop_snd = if self.mob.mob_type == 62 {
                            if self.slime_size > 1 {
                                "mob.magmacube.big"
                            } else {
                                "mob.magmacube.small"
                            }
                        } else if self.slime_size > 1 {
                            "mob.slime.big"
                        } else {
                            "mob.slime.small"
                        };
                        let vol = 0.4 * f32::from(self.slime_size.max(1));
                        let pitch = ((self.world.rng.next_float() - self.world.rng.next_float()) * 0.2 + 1.0) * 0.8;
                        broadcast_sound_near(
                            self.players,
                            self.mob.dimension,
                            hop_snd,
                            self.mob.x,
                            self.mob.y,
                            self.mob.z,
                            vol,
                            pitch,
                        );
                    } else {
                        self.mob.ai_timer -= 1;
                    }
                } else {
                    self.direct_move_dir = Some((fwd_x, fwd_z, 1.0));
                }
            }
            VanillaAiGoal::SilverfishSummon => {
                // Exact vanilla `EntitySilverfish.AISummonSilverfish.updateTask` (`EntitySilverfish.java:208-235`):
                // after 20 ticks, spiral-scan `±5 Y, ±10 XZ` for `Blocks.monster_egg` (97); break + spawn
                // Silverfish if `mobGriefing`, else revert to model block; 50% early stop per egg!
                let ready = {
                    let mob_extra = self.world.mob_extra.entry(self.mob.entity_id).or_default();
                    if mob_extra.silverfish_summon_ticks > 0 {
                        mob_extra.silverfish_summon_ticks -= 1;
                        mob_extra.silverfish_summon_ticks == 0
                    } else {
                        false
                    }
                };
                if ready {
                    let ox = self.mob.x.floor() as i32;
                    let oy = self.mob.y.floor() as i32;
                    let oz = self.mob.z.floor() as i32;
                    let mut dy = 0i32;
                    'spiral: while (-5..=5).contains(&dy) {
                        let by = oy + dy;
                        if (1..255).contains(&by) {
                            let mut dx = 0i32;
                            while (-10..=10).contains(&dx) {
                                let mut dz = 0i32;
                                while (-10..=10).contains(&dz) {
                                    let block_pos = BlockPos::new(ox + dx, by, oz + dz);
                                    if is_chunk_loaded_in_dim(
                                        self.world,
                                        self.mob.dimension,
                                        block_pos.x >> 4,
                                        block_pos.z >> 4,
                                    ) {
                                        let st = self.world.get_block_in_dim(self.mob.dimension, block_pos);
                                        if (st >> 4) == 97 {
                                            let meta = st & 0x0F;
                                            if self.mob_griefing {
                                                self.world.set_block_in_dim(
                                                    self.mob.dimension,
                                                    block_pos,
                                                    block_states::AIR,
                                                );
                                                broadcast_dim(
                                                    self.players,
                                                    self.mob.dimension,
                                                    &pkt_block_change(block_pos, block_states::AIR),
                                                );
                                                broadcast_effect_near(
                                                    self.players,
                                                    self.mob.dimension,
                                                    2001,
                                                    block_pos,
                                                    97 | (i32::from(meta) << 12),
                                                );
                                                if self.world.gamerules.do_tile_drops {
                                                    self.effects.pending_silverfish_spawns.push((
                                                        self.mob.dimension,
                                                        f64::from(block_pos.x) + 0.5,
                                                        f64::from(block_pos.y),
                                                        f64::from(block_pos.z) + 0.5,
                                                    ));
                                                    broadcast_dim(
                                                        self.players,
                                                        self.mob.dimension,
                                                        &pkt_particles(
                                                            0,
                                                            false,
                                                            (f64::from(block_pos.x) + 0.5) as f32,
                                                            (f64::from(block_pos.y) + 0.25) as f32,
                                                            (f64::from(block_pos.z) + 0.5) as f32,
                                                            0.2,
                                                            0.2,
                                                            0.2,
                                                            0.02,
                                                            10,
                                                            &[],
                                                        ),
                                                    );
                                                }
                                            } else {
                                                let reverted: u16 = match meta {
                                                    0 => 1 << 4,
                                                    1 => 4 << 4,
                                                    2 => 98 << 4,
                                                    3 => (98 << 4) | 1,
                                                    4 => (98 << 4) | 2,
                                                    5 => (98 << 4) | 3,
                                                    _ => 1 << 4,
                                                };
                                                self.world.set_block_in_dim(
                                                    self.mob.dimension,
                                                    block_pos,
                                                    reverted,
                                                );
                                                broadcast_dim(
                                                    self.players,
                                                    self.mob.dimension,
                                                    &pkt_block_change(block_pos, reverted),
                                                );
                                            }
                                            if self.world.rng.next_int(2) == 0 {
                                                break 'spiral;
                                            }
                                        }
                                    }
                                    dz = if dz <= 0 { 1 - dz } else { -dz };
                                }
                                dx = if dx <= 0 { 1 - dx } else { -dx };
                            }
                        }
                        dy = if dy <= 0 { 1 - dy } else { -dy };
                    }
                }
            }
            VanillaAiGoal::SilverfishHideInStone => {
                if let Some(gpos) = self.ai.active_goal_pos {
                    let dx = (f64::from(gpos.x) + 0.5) - self.mob.x;
                    let dz = (f64::from(gpos.z) + 0.5) - self.mob.z;
                    if dx * dx + dz * dz <= 1.0 {
                        self.ai.active_goal_pos = None;
                        self.ai.active_goal_timer = 0;
                    } else {
                        self.ai.active_goal_timer = self.ai.active_goal_timer.saturating_sub(1);
                        self.nav_goal = Some((gpos, 1.0));
                    }
                }
            }
            VanillaAiGoal::Wander { speed_mult, .. } => {
                if self.is_flying_mob {
                    if self.mob.mob_type == 56 {
                        self.mob.vy += ((self.world.rng.next_double() - 0.5) * 0.04 - self.mob.vy) * 0.1;
                    } else if self.mob.mob_type == 64 {
                        // Gently keep idle Wither hovering above the ground (`+3..+5` blocks) so it never scrapes dirt.
                        let wx = self.mob.x.floor() as i32;
                        let wz = self.mob.z.floor() as i32;
                        let wy = self.mob.y.floor() as i32;
                        let mut floor_y = (wy - 6).max(2);
                        for y in (floor_y..=wy).rev() {
                            if is_projectile_blocking(
                                self.world.get_block_in_dim(self.mob.dimension, BlockPos::new(wx, y, wz)) >> 4,
                            ) {
                                floor_y = y + 1;
                                break;
                            }
                        }
                        let hover_y = f64::from(floor_y) + 4.0;
                        if self.mob.y < hover_y {
                            self.mob.vy += (0.25 - self.mob.vy) * 0.3;
                        }
                    }
                    self.ai.active_goal_timer = self.ai.active_goal_timer.saturating_sub(1);
                    if let Some(gpos) = self.ai.active_goal_pos {
                        let dx = (f64::from(gpos.x) + 0.5) - self.mob.x;
                        let dz = (f64::from(gpos.z) + 0.5) - self.mob.z;
                        let d = (dx * dx + dz * dz).sqrt().max(0.001);
                        if d <= 1.5 {
                            self.ai.active_goal_pos = None;
                            self.ai.active_goal_timer = 0;
                        } else {
                            self.direct_move_dir = Some((dx / d, dz / d, speed_mult));
                        }
                    }
                } else if self.mob.mob_type == 68 && self.in_water {
                    self.ai.active_goal_timer = self.ai.active_goal_timer.saturating_sub(1);
                    if let Some(gpos) = self.ai.active_goal_pos {
                        let gx = f64::from(gpos.x) + 0.5;
                        let gy = f64::from(gpos.y) + 0.5;
                        let gz = f64::from(gpos.z) + 0.5;
                        let dx = gx - self.mob.x;
                        let dy = gy - self.mob.y;
                        let dz = gz - self.mob.z;
                        let d = (dx * dx + dy * dy + dz * dz).sqrt().max(0.001);
                        if d <= 1.5 {
                            self.ai.active_goal_pos = None;
                            self.ai.active_goal_timer = 0;
                        } else {
                            self.guardian_swim_target = Some((gx, gy, gz, speed_mult));
                        }
                    }
                } else if let Some(gpos) = self.ai.active_goal_pos {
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
            VanillaAiGoal::Beg { min_dist } => {
                self.ai.beg_ticks = self.ai.beg_ticks.saturating_sub(1);
                if let Some(p) = self.find_beg_player(min_dist) {
                    let (px, py, pz, pe) = (p.x, p.y, p.z, p.eye_height);
                    self.ai.look_helper.set_look_position(px, py + pe, pz, 10.0, 40.0);
                }
            }
            VanillaAiGoal::TradePlayer => {
                self.mob.path.clear();
                self.ai.move_helper.clear();
                if let Some(p) = self.find_trading_customer() {
                    let (px, py, pz, pe) = (p.x, p.y, p.z, p.eye_height);
                    self.ai.look_helper.set_look_position(px, py + pe, pz, 10.0, 40.0);
                }
            }
            VanillaAiGoal::WatchClosest { max_dist } => {
                self.ai.watch_ticks = self.ai.watch_ticks.saturating_sub(1);
                let r2 = max_dist * max_dist;
                if let Some((lx, ly, lz)) = self
                    .player_snaps
                    .iter()
                    .filter(|p| p.dim == self.mob.dimension && !p.is_dead && p.gamemode != 3)
                    .filter_map(|p| {
                        let d2 = (p.x - self.mob.x).powi(2) + (p.y - self.mob.y).powi(2) + (p.z - self.mob.z).powi(2);
                        (d2 <= r2).then_some((d2, p.x, p.y + p.eye_height, p.z))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .map(|(_, x, y, z)| (x, y, z))
                {
                    self.ai.look_helper.set_look_position(lx, ly, lz, 10.0, 10.0);
                }
            }
            VanillaAiGoal::LookIdle => {
                self.ai.look_idle_ticks = self.ai.look_idle_ticks.saturating_sub(1);
                self.ai.look_helper.set_look_position(
                    self.mob.x + self.ai.look_idle_dx,
                    self.mob.y + self.eye_h,
                    self.mob.z + self.ai.look_idle_dz,
                    10.0,
                    10.0,
                );
            }
            _ => {}
        }
    }
}
