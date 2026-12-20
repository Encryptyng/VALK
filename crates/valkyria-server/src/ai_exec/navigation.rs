use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_entities::mob_ai::{
    MOB_ID_CHICKEN, MOB_ID_CREEPER, MOB_ID_ENDERMAN, MOB_ID_PIG, MOB_ID_SPIDER, MOB_ID_VILLAGER,
    MOB_ID_ZOMBIE, PathBlockKind, VANILLA_LIGHT_BRIGHTNESS_TABLE,
};
use valkyria_nbt::ItemStack;

use super::LiveMobAiCtx;
use crate::*;
/// Run one full 1-to-1 vanilla 1.8.9 AI & AABB Physics tick for a living mob!
/// Returns `true` if the mob exploded (Creeper) and should be removed from `survivors`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_vanilla_mob_ai_and_physics_tick(
    mob: &mut ServerMob,
    ai: &mut MobAiController,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    player_snaps: &[AiPlayerSnap],
    mob_snaps: &[AiMobSnap],
    next_entity_id: &mut i32,
    spec: &MobSpec,
    difficulty: u8,
    daytime: i64,
    is_day: bool,
    is_raining: bool,
    open_sky: bool,
    in_water: bool,
    body_in_water: bool,
    in_lava: bool,
    body_in_lava: bool,
    mob_griefing: bool,
    is_wither_skel: bool,
    has_helmet: bool,
    slime_size: u8,
    eff_speed_mult: f64,
    eff_dmg_mult: f32,
    eff_dmg_bonus: f32,
    pigzombie_anger: i32,
    mob_width: f64,
    mob_height: f64,
    eye_h: f64,
    effects: &mut AiTickEffects<'_>,
) -> bool {
    // 1. Tick internal AI cooldowns
    ai.revenge_ticks = ai.revenge_ticks.saturating_sub(1);
    if ai.revenge_ticks == 0 {
        ai.revenge_target = None;
    }
    ai.leap_cooldown = ai.leap_cooldown.saturating_sub(1);
    ai.rabbit_hop_delay = ai.rabbit_hop_delay.saturating_sub(1);
    ai.villager_breed_cooldown = ai.villager_breed_cooldown.saturating_sub(1);

    // EntityLiving.onEntityUpdate rolls once a tick, then resets the
    // counter to a negative, species-dependent quiet interval.
    let previous = ai.living_sound_timer;
    ai.living_sound_timer += 1;
    if (world.rng.next_int(1000) as i16) < previous {
        ai.living_sound_timer = -match mob.mob_type {
            100 => 400,
            68 => 160,
            90..=99 | 101 => 120,
            _ => 80,
        };
        let bat_silent = mob.mob_type == 65 && ai.bat_hanging && world.rng.next_int(4) != 0;
        if !bat_silent
            && let Some(amb_snd) = mob_ambient_sound_for(
                mob,
                in_water,
                world.mob_extra.get(&mob.entity_id),
                &mut world.rng,
            )
        {
            let vol = mob_sound_volume(mob.mob_type, slime_size);
            let pitch = mob_sound_pitch(mob.mob_type, mob.is_baby, &mut world.rng);
            broadcast_sound_near(players, mob.dimension, amb_snd, mob.x, mob.y, mob.z, vol, pitch);
        }
    }

    // 3. Villager auto-closes recently opened door (`EntityAIOpenDoor`)
    if mob.mob_type == MOB_ID_VILLAGER
        && let Some((dpos, ticks_left)) = ai.opened_door
    {
        if ticks_left > 0 {
            ai.opened_door = Some((dpos, ticks_left - 1));
        } else {
            let ddx = (f64::from(dpos.x) + 0.5) - mob.x;
            let ddz = (f64::from(dpos.z) + 0.5) - mob.z;
            if ddx * ddx + ddz * ddz >= 1.44 {
                let dst = world.get_block_in_dim(mob.dimension, dpos);
                if matches!(dst >> 4, 64 | 193..=197) && (dst & 4) != 0 {
                    let closed_st = dst & !4;
                    world.set_block_in_dim(mob.dimension, dpos, closed_st);
                    broadcast_dim(players, mob.dimension, &pkt_block_change(dpos, closed_st));
                    broadcast_effect_near(players, mob.dimension, 1006, dpos, 0);
                }
                ai.opened_door = None;
            }
        }
    }

    let can_open_doors = mob.mob_type == MOB_ID_VILLAGER;
    let is_flying_mob = matches!(mob.mob_type, 56 | 63 | 64 | 65);
    let prev_x = mob.x;
    let prev_z = mob.z;

    // 4. Ridden Horse/Pig & Leash overrides (evaluated before `EntityAITasks` like vanilla!)
    let mut leash_or_rider_handled = false;
    let mut override_nav_goal: Option<(BlockPos, f64)> = None;
    let mut override_direct_dir: Option<(f64, f64, f64)> = None;

    if mob.mob_type == 100
        && let Some(rcid) = mob.rider_conn_id
    {
        if let Some(rp) = players.get(&rcid)
            && !rp.is_dead
            && rp.riding_entity_id == Some(mob.entity_id)
        {
            if mob.tamed && mob.saddled {
                mob.yaw = rp.yaw;
                mob.head_yaw = rp.yaw;
                mob.path.clear();
                ai.move_helper.clear();
                leash_or_rider_handled = true;
            }
        } else {
            mob.rider_conn_id = None;
        }
    }
    if mob.mob_type == MOB_ID_PIG
        && let Some(rcid) = mob.rider_conn_id
    {
        if let Some(rp) = players.get(&rcid)
            && !rp.is_dead
            && rp.riding_entity_id == Some(mob.entity_id)
        {
            let holding_carrot_stick = rp.held_item().is_some_and(|s| s.item_id == 398);
            if holding_carrot_stick || mob.boost_ticks > 0 {
                // Exact vanilla `EntityAIControlledByPlayer.java:53-81, 145-157`:
                // gradual yaw steering (<= 5 deg/tick), 0.01 speed ramp toward maxSpeed 0.3,
                // sine boost curve `1.0 + 1.15 * sin(t / max_t * PI)`, and 0.006F passive rod wear!
                let dyaw = (wrap_deg_180(rp.yaw - mob.yaw) * 0.5).clamp(-5.0, 5.0);
                mob.yaw = wrap_deg_180(mob.yaw + dyaw);
                mob.head_yaw = mob.yaw;
                const PIG_MAX_STEER_SPEED: f32 = 0.3;
                if ai.pig_steer_speed < PIG_MAX_STEER_SPEED {
                    ai.pig_steer_speed += (PIG_MAX_STEER_SPEED - ai.pig_steer_speed) * 0.01;
                }
                if ai.pig_steer_speed > PIG_MAX_STEER_SPEED {
                    ai.pig_steer_speed = PIG_MAX_STEER_SPEED;
                }
                let mut cur_speed = ai.pig_steer_speed;
                if mob.boost_ticks > 0 {
                    let max_t = ai.pig_boost_max_ticks.max(mob.boost_ticks).max(1);
                    let elapsed = max_t.saturating_sub(mob.boost_ticks).saturating_add(1);
                    let frac = (f32::from(elapsed) / f32::from(max_t)).clamp(0.0, 1.0);
                    cur_speed += cur_speed * 1.15 * (frac * std::f32::consts::PI).sin();
                } else {
                    ai.pig_boost_max_ticks = 0;
                    if rp.gamemode != 1
                        && holding_carrot_stick
                        && ai.pig_steer_speed >= PIG_MAX_STEER_SPEED * 0.5
                        && world.rng.next_float() < 0.006
                    {
                        effects.pending_pig_rod_wear.push(rcid);
                    }
                }
                let rad = f64::from(mob.yaw).to_radians();
                let mult = (f64::from(cur_speed) / 0.25).max(0.25);
                override_direct_dir = Some((-rad.sin(), rad.cos(), mult));
                leash_or_rider_handled = true;
            } else {
                ai.pig_steer_speed = 0.0;
            }
        } else {
            mob.rider_conn_id = None;
            ai.pig_steer_speed = 0.0;
        }
    } else if mob.mob_type == MOB_ID_PIG {
        ai.pig_steer_speed = 0.0;
    }
    if !leash_or_rider_handled
        && let Some(holder_cid) = mob.leashed_to_player
    {
        if let Some(p) = players.get(&holder_cid)
            && p.dimension == mob.dimension
            && !p.is_dead
        {
            let dx = p.x - mob.x;
            let dy = p.y - mob.y;
            let dz = p.z - mob.z;
            let distance_sq = dx * dx + dy * dy + dz * dz;
            if mob.tamed && mob.sitting {
                // Vanilla `EntityCreature.java:74-80`: sitting tamed pets skip pull & navigation; snap only at >10.0 blocks!
                if distance_sq > 100.0 {
                    mob.leashed_to_player = None;
                    broadcast_dim(players, mob.dimension, &pkt_entity_attach(mob.entity_id, -1, true));
                    spawn_dropped_item_at_in_dim(
                        mob.dimension,
                        mob.x,
                        mob.y + 0.5,
                        mob.z,
                        ItemStack::new(420, 1, 0),
                        10,
                        world,
                        players,
                        next_entity_id,
                    );
                }
            } else if distance_sq > 100.0 {
                mob.leashed_to_player = None;
                broadcast_dim(players, mob.dimension, &pkt_entity_attach(mob.entity_id, -1, true));
                spawn_dropped_item_at_in_dim(
                    mob.dimension,
                    mob.x,
                    mob.y + 0.5,
                    mob.z,
                    ItemStack::new(420, 1, 0),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            } else if distance_sq > 36.0 {
                // Vanilla `EntityCreature.java:96-103`: quadratic pull `delta/d * |delta/d| * 0.4`
                let d = distance_sq.sqrt().max(0.01);
                let nx = dx / d;
                let ny = dy / d;
                let nz = dz / d;
                mob.vx += nx * nx.abs() * 0.4;
                mob.vy += ny * ny.abs() * 0.4;
                mob.vz += nz * nz.abs() * 0.4;
                override_nav_goal = Some((
                    BlockPos::new(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32),
                    1.0,
                ));
                leash_or_rider_handled = true;
            } else if distance_sq > 16.0 {
                override_nav_goal = Some((
                    BlockPos::new(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32),
                    1.0,
                ));
                leash_or_rider_handled = true;
            }
        } else {
            mob.leashed_to_player = None;
            broadcast_dim(players, mob.dimension, &pkt_entity_attach(mob.entity_id, -1, true));
            spawn_dropped_item_at_in_dim(
                mob.dimension,
                mob.x,
                mob.y + 0.5,
                mob.z,
                ItemStack::new(420, 1, 0),
                10,
                world,
                players,
                next_entity_id,
            );
        }
    } else if !leash_or_rider_handled
        && let Some((fpos, knot_eid)) = mob.leashed_to_fence
    {
        let knot_alive = world
            .leash_knots
            .get(&(mob.dimension as i8, fpos))
            .copied()
            == Some(knot_eid);
        if !knot_alive {
            mob.leashed_to_fence = None;
            broadcast_dim(players, mob.dimension, &pkt_entity_attach(mob.entity_id, -1, true));
            spawn_dropped_item_at_in_dim(
                mob.dimension,
                mob.x,
                mob.y + 0.5,
                mob.z,
                ItemStack::new(420, 1, 0),
                10,
                world,
                players,
                next_entity_id,
            );
        } else {
            let dx = (f64::from(fpos.x) + 0.5) - mob.x;
            let dy = (f64::from(fpos.y) + 0.5) - mob.y;
            let dz = (f64::from(fpos.z) + 0.5) - mob.z;
            let distance_sq = dx * dx + dy * dy + dz * dz;
            if mob.tamed && mob.sitting {
                // Sitting tamed pets: exempt from pull, snap only at >10.0 blocks!
                if distance_sq > 100.0 {
                    mob.leashed_to_fence = None;
                    broadcast_dim(players, mob.dimension, &pkt_entity_attach(mob.entity_id, -1, true));
                    spawn_dropped_item_at_in_dim(
                        mob.dimension,
                        mob.x,
                        mob.y + 0.5,
                        mob.z,
                        ItemStack::new(420, 1, 0),
                        10,
                        world,
                        players,
                        next_entity_id,
                    );
                }
            } else if distance_sq > 100.0 {
                // 3D >10.0 block snap + Lead drop (matching player-leashed)
                mob.leashed_to_fence = None;
                broadcast_dim(players, mob.dimension, &pkt_entity_attach(mob.entity_id, -1, true));
                spawn_dropped_item_at_in_dim(
                    mob.dimension,
                    mob.x,
                    mob.y + 0.5,
                    mob.z,
                    ItemStack::new(420, 1, 0),
                    10,
                    world,
                    players,
                    next_entity_id,
                );
            } else if distance_sq > 36.0 {
                let d = distance_sq.sqrt().max(0.01);
                let nx = dx / d;
                let ny = dy / d;
                let nz = dz / d;
                mob.vx += nx * nx.abs() * 0.4;
                mob.vy += ny * ny.abs() * 0.4;
                mob.vz += nz * nz.abs() * 0.4;
                override_direct_dir = Some((nx, nz, 1.0));
                leash_or_rider_handled = true;
            } else if distance_sq > 16.0 {
                let d = distance_sq.sqrt().max(0.01);
                override_direct_dir = Some((dx / d, dz / d, 1.0));
                leash_or_rider_handled = true;
            }
        }
    }

    // EntityCreeper advances last tick's state before running its goals.
    // Flint and steel force that state immediately. A naturally acquired
    // target can only start advancing the fuse on the next tick.
    if mob.mob_type == MOB_ID_CREEPER {
        let extra = world.mob_extra.get(&mob.entity_id);
        if mob.boost_ticks > 0 || extra.is_some_and(|e| e.creeper_swelling) {
            if mob.creeper_fuse == 0 {
                broadcast_sound_near(players, mob.dimension, "creeper.primed", mob.x, mob.y, mob.z, 1.0, 0.5);
            }
            mob.creeper_fuse = mob.creeper_fuse.saturating_add(1);
            if mob.creeper_fuse >= 30 {
                let charged = extra.is_some_and(|e| e.creeper_charged);
                effects.pending_explosions.push((
                    mob.dimension, mob.x, mob.y, mob.z,
                    if charged { 6.0 } else { 3.0 }, mob_griefing, charged, Some(mob.entity_id),
                ));
                world.mob_extra.remove(&mob.entity_id);
                broadcast_dim(players, mob.dimension, &pkt_destroy_entities(&[mob.entity_id]));
                return true;
            }
        } else {
            mob.creeper_fuse = mob.creeper_fuse.saturating_sub(1);
        }
    }

    // 5. Run target and action schedulers.
    let mut nav_goal = override_nav_goal;
    let mut direct_move_dir = override_direct_dir;
    let mut guardian_swim_target: Option<(f64, f64, f64, f64)> = None;

    if !leash_or_rider_handled {
        // Temporarily move schedulers out of `ai` so `LiveMobAiCtx` can borrow `ai` mutably cleanly!
        let mut target_sched = std::mem::take(&mut ai.target_tasks);
        let mut task_sched = std::mem::take(&mut ai.tasks);

        let exploded = {
            let mut ctx = LiveMobAiCtx {
                mob,
                ai,
                world,
                players,
                player_snaps,
                mob_snaps,
                next_entity_id,
                spec,
                difficulty,
                daytime,
                is_day,
                is_raining,
                open_sky,
                in_water,
                in_lava,
                mob_griefing,
                is_wither_skel,
                has_helmet,
                slime_size,
                eff_dmg_mult,
                eff_dmg_bonus,
                pigzombie_anger,
                can_open_doors,
                is_flying_mob,
                mob_width,
                mob_height,
                eye_h,
                creeper_exploded: false,
                nav_goal: None,
                direct_move_dir: None,
                guardian_swim_target: None,
                effects: &mut *effects,
            };
            target_sched.on_update_tasks(&mut ctx);
            task_sched.on_update_tasks(&mut ctx);
            nav_goal = ctx.nav_goal;
            direct_move_dir = ctx.direct_move_dir;
            guardian_swim_target = ctx.guardian_swim_target;
            ctx.creeper_exploded
        };

        ai.target_tasks = target_sched;
        ai.tasks = task_sched;

        if exploded {
            return true;
        }
    }

    // Exact vanilla `EntityWither.updateAITasks` (`EntityWither.java:282-286`):
    // clear `DW 17` back to `0` whenever Wither has no attack target!
    if mob.mob_type == 64 && ai.attack_target.is_none() && ai.wither_main_target != 0 {
        ai.wither_main_target = 0;
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_md_int(mob.entity_id, 17, 0),
        );
    }

    // Exact vanilla `EntityWolf.setAttackTarget` (`EntityWolf.java:92-93, 174-176`):
    // clear `wolf_angry` (`DW 16 &= !0x02`) when a Wolf has no attack target!
    if mob.mob_type == 95
        && ai.attack_target.is_none()
        && world
            .mob_extra
            .get(&mob.entity_id)
            .is_some_and(|e| e.wolf_angry)
    {
        world.mob_extra.entry(mob.entity_id).or_default().wolf_angry = false;
        let dw16 = (if mob.sitting { 0x01u8 } else { 0 }) | (if mob.tamed { 0x04u8 } else { 0 });
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_metadata_byte(mob.entity_id, 16, dw16),
        );
    }


    // 6. Guardian (68) water breathing + exact dry-land flop (`EntityGuardian.java:317-326`)
    if mob.mob_type == 68 {
        if in_water {
            mob.air_ticks = 300;
        } else if mob.on_ground {
            mob.vy += 0.5;
            mob.vx += f64::from((world.rng.next_float() * 2.0 - 1.0) * 0.4);
            mob.vz += f64::from((world.rng.next_float() * 2.0 - 1.0) * 0.4);
            mob.yaw = wrap_deg_180(world.rng.next_float() * 360.0);
            mob.head_yaw = mob.yaw;
            mob.on_ground = false;
        }
    }

    // 7. Exact vanilla 1.8.9 `PathNavigate.pathFollow()` + `isDirectPathBetweenPoints` string-pulling -> `EntityMoveHelper`!
    // Exact `PathNavigateGround.canNavigate()` (`PathNavigateGround.java:31-35`): non-swimming ground mobs
    // (Iron Golem, Snow Golem, Blaze) cannot navigate mid-water while sinking!
    let can_swim_nav = !matches!(mob.mob_type, 61 | 97 | 99);
    if !is_flying_mob && mob.mob_type != 68 && (in_water || in_lava) && !mob.on_ground && !can_swim_nav {
        nav_goal = None;
        mob.path.clear();
    }
    let can_navigate = mob.on_ground || (can_swim_nav && (in_water || in_lava));
    if !can_navigate && !is_flying_mob && mob.path.is_empty()
        && !matches!(mob.mob_type, MOB_ID_SPIDER | 59)
    {
        nav_goal = None;
    }
    let mut is_navigating = false;
    if let Some((goal, speed_mult)) = nav_goal {
        is_navigating = true;
        let goal_changed = ai.last_nav_goal != Some(goal);
        let ranged = matches!(mob.mob_type, 51 | 66 | 97)
            && ai.tasks.is_goal_active(|g| matches!(g, VanillaAiGoal::ArrowAttack { .. }));
        let half = f64::from(mob_width as f32 * 0.5);
        let start = BlockPos::new(
            (mob.x - half).floor() as i32, (mob.y + 0.5).floor() as i32,
            (mob.z - half).floor() as i32,
        );
        let refresh = std::mem::take(&mut ai.request_repath) || ranged;
        if (refresh && can_navigate && (goal_changed || ai.last_nav_start != Some(start)))
            || (mob.path.is_empty() && (goal_changed || mob.path_recalc_ticks == 0))
            || (goal_changed && mob.path_recalc_ticks == 0)
        {
            let allow_water_override = ai
                .tasks
                .is_goal_active(|g| matches!(g, VanillaAiGoal::Tempt { .. } | VanillaAiGoal::FollowOwner { .. }));
            let max_fall_height = if mob.mob_type == MOB_ID_CREEPER && ai.attack_target.is_some() {
                3 + (mob.hp - 1.0).max(0.0) as i32
            } else {
                3
            };
            mob.path = find_path_from_position(
                world,
                mob.dimension,
                [mob.x, mob.y, mob.z],
                goal,
                can_open_doors,
                mob.mob_type,
                (mob_width, mob_height),
                allow_water_override,
                max_fall_height,
            );
            ai.last_nav_goal = Some(goal);
            ai.last_nav_start = Some(start);
            mob.path_recalc_ticks = 10;
        }

        // PathNavigate.pathFollow compares center distance with width^2
        // and only skips nodes on the same level. While airborne the next
        // node remains active unless the mob has passed directly above it.
        let current_y = (mob.y + 0.5).floor();
        if mob.on_ground || (can_swim_nav && (in_water || in_lava)) {
            let radius_sq = f64::from((mob_width as f32).powi(2));
            let same_y = mob.path.iter().take_while(|p| f64::from(p.y) == current_y).count();
            let reached = mob.path[..same_y].iter().rposition(|&p| {
                let [wx, _, wz] = mob_waypoint_center(p, mob_width);
                (wx - mob.x).powi(2) + (wz - mob.z).powi(2) < radius_sq
            }).map_or(0, |k| k + 1);
            let mut skip = reached;
            for k in (reached + 1..same_y).rev() {
                let [wx, wy, wz] = mob_waypoint_center(mob.path[k], mob_width);
                if is_direct_path_between_points(
                    world, mob.dimension, mob.x, current_y, mob.z, wx, wy, wz,
                    mob_width, mob_height, in_water,
                ) {
                    skip = k;
                    break;
                }
            }
            mob.path.drain(..skip);
        } else if let Some(&p) = mob.path.first()
            && current_y > f64::from(p.y)
            && mob.x.floor() as i32 == p.x && mob.z.floor() as i32 == p.z
        {
            mob.path.remove(0);
        }

        if let Some(&wp) = mob.path.first() {
            let [wx, wy, wz] = mob_waypoint_center(wp, mob_width);
            ai.move_helper.set_move_to(wx, wy, wz, speed_mult);
        } else {
            // When A* returns empty (unreachable / blocked), do NOT blindly ram into walls or lava:
            // only allow a direct straight-line step if horizontal distance < 2.5 blocks AND the
            // next block ahead is passable (not solid/fence/lava, or water for Enderman/Blaze).
            let gx = f64::from(goal.x) + 0.5;
            let gy = f64::from(goal.y);
            let gz = f64::from(goal.z) + 0.5;
            let dx = gx - mob.x;
            let dz = gz - mob.z;
            let hdist_sq = dx * dx + dz * dz;
            let avoids_water = matches!(
                mob.mob_type,
                58 | 61 | 90 | 91 | 92 | 95 | 96 | 97 | 98 | 99 | 100 | 101 | 120
            ) && !ai
                .tasks
                .is_goal_active(|g| matches!(g, VanillaAiGoal::Tempt { .. } | VanillaAiGoal::FollowOwner { .. }));
            // Exact vanilla `PathNavigateClimber.java:38-55`: Spiders & Cave Spiders still steer directly
            // into vertical walls when A* has no walkable path so `isOnLadder` climbs up to targets on ledges!
            let spider_climb_direct = matches!(mob.mob_type, MOB_ID_SPIDER | 59)
                && (gy > mob.y || hdist_sq >= mob_width * mob_width)
                && hdist_sq <= 256.0
                && (gy - mob.y).abs() <= 16.0;
            let direct_ok = if spider_climb_direct {
                true
            } else if hdist_sq < 2.5 * 2.5 {
                let hdist = hdist_sq.sqrt();
                if hdist < 0.05 {
                    true
                } else {
                    let step_x = (mob.x + (dx / hdist) * 0.75).floor() as i32;
                    let step_y = mob.y.floor() as i32;
                    let step_z = (mob.z + (dz / hdist) * 0.75).floor() as i32;
                    let ahead_pos = BlockPos::new(step_x, step_y, step_z);
                    let ahead_kind = classify_path_block(world, mob.dimension, ahead_pos);
                    let ahead_feet_ok =
                        is_mob_block_passable(world, mob.dimension, ahead_pos, can_open_doors)
                            && !(avoids_water && ahead_kind == PathBlockKind::Water);
                    let ahead_head_ok = mob_height <= 1.0
                        || is_mob_block_passable(
                            world,
                            mob.dimension,
                            BlockPos::new(step_x, step_y + 1, step_z),
                            can_open_doors,
                        );
                    let floor_kind = classify_path_block(
                        world,
                        mob.dimension,
                        BlockPos::new(step_x, step_y - 1, step_z),
                    );
                    let ahead_floor_safe = floor_kind != PathBlockKind::Hazard
                        && !(avoids_water && floor_kind == PathBlockKind::Water);
                    ahead_feet_ok && ahead_head_ok && ahead_floor_safe
                }
            } else {
                false
            };
            if direct_ok {
                ai.move_helper.set_move_to(gx, gy, gz, speed_mult);
            } else {
                ai.move_helper.clear();
                is_navigating = false;
                // Abandon unreachable non-combat Wander/Panic/etc. goals immediately instead of
                // standing frozen motionless for the entire remaining `active_goal_timer`!
                if ai.active_goal_pos == Some(goal) {
                    ai.active_goal_pos = None;
                    ai.active_goal_timer = 0;
                }
            }
        }
    } else if let Some((ddx, ddz, speed_mult)) = direct_move_dir {
        ai.last_nav_goal = None;
        is_navigating = true;
        ai.move_helper
            .set_move_to(mob.x + ddx * 2.0, mob.y, mob.z + ddz * 2.0, speed_mult);
    } else if !is_flying_mob
        && !matches!(mob.mob_type, 55 | 62)
        && mob.ai_timer > 0
        && (mob.wander_dir.0.abs() > 0.01 || mob.wander_dir.1.abs() > 0.01)
    {
        ai.last_nav_goal = None;
        mob.ai_timer -= 1;
        is_navigating = true;
        ai.move_helper
            .set_move_to(mob.x + mob.wander_dir.0 * 2.0, mob.y, mob.z + mob.wander_dir.1 * 2.0, 0.6);
    } else {
        ai.last_nav_goal = None;
    }

    // 8. Run `EntityMoveHelper` (or `GuardianMoveHelper`) + Rabbit Hopping + `EntityJumpHelper` -> Full 3D AABB Physics!
    let base_speed = if let Some(stats) = world.mob_extra.get(&mob.entity_id)
        .and_then(|ex| ex.horse_attributes.as_deref())
    {
        stats.movement_speed
    } else if matches!(mob.mob_type, 55 | 62) {
        // Exact vanilla `EntitySlime.java:56`: `0.2F + 0.1F * size`
        0.2 + 0.1 * f64::from(slime_size.max(1))
    } else if mob.mob_type == MOB_ID_ENDERMAN && ai.attack_target.is_some() {
        // P1-11: Exact vanilla `EntityEnderman.attackingSpeedBoostModifier` (`+0.15` additive: `0.30 -> 0.45`)!
        vanilla_base_move_speed(mob.mob_type, mob.is_baby) + 0.15000000596046448
    } else if mob.mob_type == 57 && !mob.is_baby && pigzombie_anger > 0 {
        // Exact vanilla `EntityPigZombie.java:25, 68-74`: `+0.05` additive speed boost when adult & angry!
        vanilla_base_move_speed(mob.mob_type, mob.is_baby) + 0.05
    } else {
        vanilla_base_move_speed(mob.mob_type, mob.is_baby)
    };
    let (mut move_fwd, move_strafe, mut ai_spd, helper_jump) = if mob.mob_type == 68 {
        ai.move_helper.clear();
        if in_water
            && let Some((gx, gy, gz, gspeed)) = guardian_swim_target
        {
            // Exact vanilla `EntityGuardian.GuardianMoveHelper` (`EntityGuardian.java:527-569`)
            let dx = gx - mob.x;
            let dy = gy - mob.y;
            let dz = gz - mob.z;
            let dist = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-4);
            let ny = dy / dist;
            let target_yaw = (dz.atan2(dx).to_degrees() as f32) - 90.0;
            mob.yaw = limit_angle(mob.yaw, target_yaw, 30.0);
            ai.body_helper.render_yaw_offset = mob.yaw;
            ai.body_helper.initialized = true;
            let is_elder = world
                .mob_extra
                .get(&mob.entity_id)
                .is_some_and(|e| e.is_elder);
            let g_base = if is_elder { 0.30000001192092896 } else { 0.5 };
            let desired_spd = gspeed * g_base * eff_speed_mult;
            ai.guardian_ai_speed += (desired_spd - ai.guardian_ai_speed) * 0.125;
            let phase = f64::from(mob.age_ticks.wrapping_add(mob.entity_id as u32));
            let yaw_rad = f64::from(mob.yaw).to_radians();
            let cos_y = yaw_rad.cos();
            let sin_y = yaw_rad.sin();
            let w_lat = (phase * 0.5).sin() * 0.05;
            mob.vx += w_lat * cos_y;
            mob.vz += w_lat * sin_y;
            let w_vert = (phase * 0.75).sin() * 0.05;
            mob.vy += w_vert * (sin_y + cos_y) * 0.25;
            mob.vy += ai.guardian_ai_speed * ny * 0.1;
            let lx_t = mob.x + (dx / dist) * 2.0;
            let ly_t = mob.y + eye_h + (ny / dist) * 1.0;
            let lz_t = mob.z + (dz / dist) * 2.0;
            let (cur_lx, cur_ly, cur_lz) = if ai.look_helper.is_looking {
                (ai.look_helper.pos_x, ai.look_helper.pos_y, ai.look_helper.pos_z)
            } else {
                (lx_t, ly_t, lz_t)
            };
            ai.look_helper.set_look_position(
                cur_lx + (lx_t - cur_lx) * 0.125,
                cur_ly + (ly_t - cur_ly) * 0.125,
                cur_lz + (lz_t - cur_lz) * 0.125,
                10.0,
                40.0,
            );
            (ai.guardian_ai_speed, 0.0, ai.guardian_ai_speed, false)
        } else {
            ai.guardian_ai_speed = 0.0;
            (0.0, 0.0, 0.0, false)
        }
    } else {
        ai.move_helper.on_update(mob, base_speed, eff_speed_mult)
    };

    // Exact vanilla `EntityRabbit` hopping movement (`EntityRabbit.java:74-210, 500-582`):
    // `EnumMoveType` hop impulses (`0.2` HOP, `0.45`/`0.5` STEP, `0.4` SPRINT, `0.7` ATTACK),
    // broadcasting `S19(1)` + `"mob.rabbit.hop"` sound on hop start!
    let mut wants_jump = helper_jump || ai.jump_helper.take_jumping();
    if mob.mob_type == 101 && !in_water && !in_lava {
        if mob.on_ground && ai.rabbit_in_air {
            ai.rabbit_hop_delay = ai.rabbit_move_type.duration();
            ai.rabbit_in_air = false;
        } else if !mob.on_ground {
            ai.rabbit_in_air = true;
        }
        if move_fwd.abs() > 0.01 {
            if mob.on_ground {
                if ai.rabbit_hop_delay == 0 {
                    let step_up = helper_jump || ai.move_helper.pos_y > mob.y + 0.5;
                    let mt = if mob.rabbit_type == 99 && ai.attack_target.is_some() {
                        RabbitMoveType::Attack
                    } else if step_up {
                        RabbitMoveType::Step
                    } else if ai.move_helper.speed_mult > 0.8 || mob.panic_ticks > 0 {
                        RabbitMoveType::Sprint
                    } else {
                        RabbitMoveType::Hop
                    };
                    ai.rabbit_move_type = mt;
                    let hop_vy = if mt == RabbitMoveType::Step && ai.move_helper.pos_y > mob.y + 0.5 {
                        0.5
                    } else {
                        mt.jump_vy()
                    };
                    let hop_spd = base_speed * (1.5 * mt.speed()) * eff_speed_mult;
                    move_fwd = hop_spd;
                    ai_spd = hop_spd;
                    mob.vy = hop_vy;
                    wants_jump = true;
                    ai.rabbit_hop_delay = mt.duration();
                    broadcast_dim(players, mob.dimension, &pkt_entity_status(mob.entity_id, 1));
                    let pitch = ((world.rng.next_float() - world.rng.next_float()) * 0.2 + 1.0) * 0.8;
                    broadcast_sound_near(
                        players,
                        mob.dimension,
                        "mob.rabbit.hop",
                        mob.x,
                        mob.y,
                        mob.z,
                        1.0,
                        pitch,
                    );
                } else {
                    move_fwd = 0.0;
                    ai_spd = 0.0;
                    wants_jump = false;
                }
            }
        }
    }

    let is_hard_zombie_chasing = difficulty == 3
        && mob.mob_type == MOB_ID_ZOMBIE
        && ai.attack_target.is_some()
        && world
            .mob_extra
            .get(&mob.entity_id)
            .is_some_and(|e| e.can_break_doors);

    let move_res = step_mob_vanilla_physics(
        mob,
        mob_width,
        mob_height,
        move_fwd,
        move_strafe,
        ai_spd,
        wants_jump,
        is_flying_mob,
        can_open_doors,
        is_hard_zombie_chasing,
        in_water,
        body_in_water,
        in_lava,
        body_in_lava,
        world,
        players,
        &mut ai.opened_door,
    );

    // P0-5: Exact vanilla `EntitySpider.onUpdate` (`EntitySpider.java:58-68, 111-113, 129-142`):
    // unconditionally climb whenever horizontally collided (NOT gated on `attack_target.is_some()`!),
    // track `spider_climbing`, and broadcast `DW 16` bit `0` on state transitions!
    if matches!(mob.mob_type, MOB_ID_SPIDER | 59) {
        let now_climbing = move_res.collided_x || move_res.collided_z;
        if now_climbing {
            mob.vy = 0.2;
            mob.on_ground = false;
        }
        let changed = {
            let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
            let diff = mob_extra.spider_climbing != now_climbing;
            mob_extra.spider_climbing = now_climbing;
            diff
        };
        if changed {
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_entity_metadata_byte(mob.entity_id, 16, u8::from(now_climbing)),
            );
        }
    }

    // Feed Zombie Hard-mode `BreakDoor` task when colliding with a closed wooden door!
    // Keep `door_break_pos` alive while the zombie stands within 2.5 blocks of that still-closed door!
    if mob.mob_type == MOB_ID_ZOMBIE {
        if let Some(dpos) = move_res.blocked_wooden_door {
            if ai.door_break_pos != Some(dpos) {
                ai.door_break_pos = Some(dpos);
                ai.door_break_ticks = 0;
            }
        } else if let Some(dpos) = ai.door_break_pos {
            let dst = world.get_block_in_dim(mob.dimension, dpos);
            let still_closed_door = matches!(dst >> 4, 64 | 193..=197) && (dst & 0x04) == 0;
            // Exact vanilla `EntityAIBreakDoor.java:37`: door distance squared `< 4.0` (2.0 blocks)!
            let dist_sq = (f64::from(dpos.x) + 0.5 - mob.x).powi(2)
                + (f64::from(dpos.z) + 0.5 - mob.z).powi(2);
            if !still_closed_door || dist_sq >= 4.0 {
                ai.door_break_pos = None;
                ai.door_break_ticks = 0;
            }
        }
    }

    // Detect walls / tree trunks / stalled navigation so mobs never ram endlessly into flat obstacles!
    let moved_horiz_sq = (mob.x - prev_x).powi(2) + (mob.z - prev_z).powi(2);
    if is_navigating && (move_res.collided_x || move_res.collided_z || moved_horiz_sq < 4e-4) {
        ai.stuck_ticks = ai.stuck_ticks.saturating_add(1);
    } else {
        ai.stuck_ticks = 0;
    }
    if (move_res.collided_x && move_res.collided_z) || ai.stuck_ticks >= 20 {
        ai.stuck_ticks = 0;
        mob.path.clear();
        mob.path_recalc_ticks = 0;
        if ai.active_goal_pos.is_some() {
            ai.active_goal_pos = None;
            ai.active_goal_timer = 0;
        }
    }

    // 9. Guardian DW 16 moving flag (`bit 2 = moving`, `bit 4 = is_elder`) + `-0.005` idle sink (`EntityGuardian.java:436-438`)
    if mob.mob_type == 68 {
        let now_moving = in_water && guardian_swim_target.is_some();
        if in_water && !now_moving && ai.attack_target.is_none() {
            mob.vy -= 0.005;
        }
        let (changed, flags) = {
            let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
            let diff = mob_extra.guardian_moving != now_moving;
            mob_extra.guardian_moving = now_moving;
            let fl = (if now_moving { 2i32 } else { 0i32 }) | (if mob_extra.is_elder { 4i32 } else { 0i32 });
            (diff, fl)
        };
        if changed {
            broadcast_dim(players, mob.dimension, &pkt_md_int(mob.entity_id, 16, flags));
        }
    }
    if move_res.landed_fall_distance > 0.0 && !move_res.landed_on_slime {
        // Exact vanilla `BlockFarmland.onFallenUpon` (`BlockFarmland.java:61-70`):
        // living mob landing on Farmland (`60`) tramples it to Dirt when `mobGriefing` is enabled
        // and `rand.nextFloat() < fallDistance - 0.5F`!
        if mob_griefing && world.rng.next_float() < move_res.landed_fall_distance - 0.5 {
            let under_pos = BlockPos::new(
                mob.x.floor() as i32,
                (mob.y - 0.20000000298023224).floor() as i32,
                mob.z.floor() as i32,
            );
            if (0..256).contains(&under_pos.y)
                && (world.get_block_in_dim(mob.dimension, under_pos) >> 4) == 60
            {
                world.set_block_in_dim(mob.dimension, under_pos, block_states::DIRT);
                broadcast_dim(
                    players,
                    mob.dimension,
                    &pkt_block_change(under_pos, block_states::DIRT),
                );
                if mob.y < f64::from(under_pos.y + 1) {
                    mob.y = f64::from(under_pos.y + 1);
                }
                on_block_changed_in_dim(mob.dimension, under_pos, world, players, next_entity_id);
            }
        }
        // Vanilla `EntityCreeper.java:56-62`: fall advances fuse by `fallDistance * 1.5` (capped at 25)!
        if mob.mob_type == MOB_ID_CREEPER {
            mob.creeper_fuse =
                (mob.creeper_fuse.saturating_add((move_res.landed_fall_distance * 1.5).min(25.0) as u8))
                    .min(25);
        }
        // Vanilla `EntityLivingBase.java:810-825` & `EntityGolem.java:13`: fall-exempt mobs (including Snow Golem 97!) take 0 fall damage.
        let fall_exempt = matches!(
            mob.mob_type,
            MOB_ID_CHICKEN | 56 | 61 | 62 | 63 | 64 | 65 | 97 | 98 | 99
        );
        if !fall_exempt {
            let raw_fall = if mob.mob_type == 100 {
                // Exact vanilla `EntityHorse.fall` (`EntityHorse.java:353`):
                // `MathHelper.ceiling_float_int((distance * 0.5F - 3.0F) * damageMultiplier)` (starts at > 6 blocks, no Jump Boost subtraction)!
                (move_res.landed_fall_distance * 0.5 - 3.0).ceil()
            } else {
                let jump_boost = world
                    .mob_extra
                    .get(&mob.entity_id)
                    .and_then(|e| e.effects.get(&8))
                    .map(|eff| f32::from(eff.amplifier.saturating_add(1)))
                    .unwrap_or(0.0);
                (move_res.landed_fall_distance - 3.0 - jump_boost).ceil()
            };
            if raw_fall >= 1.0 {
                effects.pending_mob_fall_damage.push((mob.entity_id, raw_fall));
            }
        }
    }

    // 10. Run exact vanilla `EntityLookHelper` + `EntityBodyHelper`!
    if mob.rider_conn_id.is_none() && ai.sheep_eat_ticks == 0 && !matches!(mob.mob_type, 55 | 62 | 63 | 65 | 94) {
        let render_yaw = if ai.body_helper.initialized {
            ai.body_helper.render_yaw_offset
        } else {
            mob.yaw
        };
        ai.look_helper.on_update_look(mob, eye_h, render_yaw, is_navigating);
        ai.body_helper.update_render_angles(mob, prev_x, prev_z);
        // Exact vanilla `EntityGuardian.java:328-330`: lock body yaw to head yaw when targeting an entity!
        if mob.mob_type == 68
            && (ai.attack_target.is_some()
                || world
                    .mob_extra
                    .get(&mob.entity_id)
                    .is_some_and(|e| e.guardian_beam_ticks >= 10))
        {
            mob.yaw = mob.head_yaw;
        }
    } else if matches!(mob.mob_type, 55 | 62) {
        mob.head_yaw = mob.yaw;
        ai.body_helper.render_yaw_offset = mob.yaw;
        ai.body_helper.initialized = true;
    }

    let _ = (move_res.shoreline_hop, move_res.climbable_ledge);
    false
}

/// Vanilla 1.8.9 `Entity.getBrightness(1.0F)` approximation (`max(sky_light - skylight_sub, block_light) / 15.0`).
pub(crate) fn mob_brightness_at(world: &ServerWorld, dimension: i32, pos: BlockPos) -> f32 {
    let Some((sky, blk)) = loaded_sky_block_light_in_dim(world, dimension, pos) else {
        return 0.0;
    };
    let eff_sky = if dimension == 0 {
        sky.saturating_sub(skylight_subtracted(world.time_of_day, world.weather))
    } else {
        0
    };
    // P0-6: Exact vanilla `WorldProvider.lightBrightnessTable` (`VANILLA_LIGHT_BRIGHTNESS_TABLE`):
    // light 11 = `0.4074 < 0.5` (Spiders hostile), light 12 = `0.5 >= 0.5` (Spiders neutral)!
    VANILLA_LIGHT_BRIGHTNESS_TABLE[(eff_sky.max(blk).min(15)) as usize]
}
