use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_nbt::commands_and_loot::{BlockLootContext, compute_block_drops};
use valkyria_nbt::ItemStack;

use super::combat_damage::start_mob_death;
use crate::*;

/// Construct the vanilla 1.8.9 End Exit Portal centered at `(0, 64, 0)` (helper wrapper).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn construct_end_exit_portal(
    dimension: i32,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    construct_end_exit_portal_at(dimension, 0, 0, world, players);
}

/// Exact vanilla 1.8.9 `EntityDragon.generatePortal` (`EntityDragon.java:530-567`):
/// Generates the End Exit Portal at `(center_x, 64, center_z)` with `r^2 <= 12.25` (`dx, dz in -4..=4`)
/// and clears air for `dy = 1..=32` (`y = 65..=96`), bedrock basin at `y = 63` (`r^2 <= 6.25`),
/// bedrock rim (`r^2 > 6.25`) + End Portal (`119`) at `y = 64`, 4-high central bedrock pillar (`y = 64..=67`),
/// 4 torches (`50`) at `y = 66`, and Dragon Egg (`122`) at `y = 68`.
pub(crate) fn construct_end_exit_portal_at(
    dimension: i32,
    center_x: i32,
    center_z: i32,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let origin_y = 64i32;
    // Record floor Y (`63`) so `portal_y + 1 == 64` (portal blocks) and `portal_y + 5 == 68` (Dragon Egg).
    world.end_exit_portal_y = Some(origin_y - 1);

    let mut place = |block_pos: BlockPos, block_state: u16| {
        if (0..256).contains(&block_pos.y) {
            if block_state == block_states::AIR && world.get_block_in_dim(dimension, block_pos) == block_states::AIR {
                return;
            }
            world.set_block_in_dim(dimension, block_pos, block_state);
            broadcast_dim(players, dimension, &pkt_block_change(block_pos, block_state));
        }
    };

    for dy in -1..=32i32 {
        for dx in -4..=4i32 {
            for dz in -4..=4i32 {
                let r2 = f64::from(dx * dx + dz * dz);
                if r2 <= 12.25 {
                    let block_pos = BlockPos::new(center_x + dx, origin_y + dy, center_z + dz);
                    if dy < 0 {
                        if r2 <= 6.25 {
                            place(block_pos, block_states::BEDROCK);
                        }
                    } else if dy > 0 {
                        place(block_pos, block_states::AIR);
                    } else if r2 > 6.25 {
                        place(block_pos, block_states::BEDROCK);
                    } else {
                        place(block_pos, 119 << 4);
                    }
                }
            }
        }
    }

    // Central bedrock pillar (`y = 64..=67`), 4 torches at `y = 66`, Dragon Egg at `y = 68` (`EntityDragon.java:557-566`).
    place(BlockPos::new(center_x, origin_y, center_z), block_states::BEDROCK);
    place(BlockPos::new(center_x, origin_y + 1, center_z), block_states::BEDROCK);
    place(BlockPos::new(center_x, origin_y + 2, center_z), block_states::BEDROCK);
    place(BlockPos::new(center_x - 1, origin_y + 2, center_z), (50 << 4) | 1);
    place(BlockPos::new(center_x + 1, origin_y + 2, center_z), (50 << 4) | 2);
    place(BlockPos::new(center_x, origin_y + 2, center_z - 1), (50 << 4) | 3);
    place(BlockPos::new(center_x, origin_y + 2, center_z + 1), (50 << 4) | 4);
    place(BlockPos::new(center_x, origin_y + 3, center_z), block_states::BEDROCK);
    place(BlockPos::new(center_x, origin_y + 4, center_z), 122 << 4);
}


/// Dedicated 1-to-1 Ender Dragon (`EntityDragon`, mob_type == 63) boss AI, physics & 200-tick death sequence.
/// Returns `true` if the dragon remains alive/dying in `survivors`, or `false` once finished dying.
#[allow(clippy::too_many_arguments)]
pub(super) fn tick_ender_dragon_mob(
    mob: &mut ServerMob,
    player_targets: &[AiPlayerSnap],
    alive_mobs: &[AiMobSnap],
    pending_xp_orbs: &mut Vec<(i32, f64, f64, f64, i16)>,
    pending_exit_portals: &mut Vec<(i32, i32, i32)>,
    effects: &mut DragonEffects,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) -> bool {
    // Trigger 200-tick death sequence from ANY lethal damage source if hp <= 0.0!
    if mob.hp <= 0.0 && mob.dragon_death_ticks == 0 {
        start_mob_death(mob, 0, world, players);
    }

    // 1. Vanilla `EntityDragon.onDeathUpdate`: 200-tick rising/spinning death animation, 12,000 XP in dim, Exit Portal!
    if mob.dragon_death_ticks > 0 && !mob.dragon.as_ref().is_some_and(|d| d.alive_at_tick_start) {
        let dt = mob.dragon_death_ticks;
        mob.on_ground = false;

        // Exact vanilla `EntityDragon.onDeathUpdate` (`EntityDragon.java:507-509`):
        // global S28(1018) dragon death sound broadcasts on `deathTicks == 1`!
        if dt == 1 {
            broadcast_all(
                players,
                &pkt_effect(
                    1018,
                    BlockPos::new(
                        mob.x.floor() as i32,
                        mob.y.floor() as i32,
                        mob.z.floor() as i32,
                    ),
                    0,
                    true,
                ),
            );
        }

        let rng = &mut mob.dragon.as_mut().expect("EntityDragon state").rng;
        let mut particle = |particle_id, y: f64| {
            let ox = f64::from((rng.next_float() - 0.5) * 8.0);
            let oy = f64::from((rng.next_float() - 0.5) * 4.0);
            let oz = f64::from((rng.next_float() - 0.5) * 8.0);
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_particles(
                    particle_id,
                    true,
                    (mob.x + ox) as f32,
                    (y + 2.0 + oy) as f32,
                    (mob.z + oz) as f32,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    1,
                    &[],
                ),
            );
        };
        if (180..=200).contains(&dt) {
            particle(2, mob.y);
        }

        // Exact `EntityDragon.java:497-505`: 1000 XP split via `EntityXPOrb.getXPSplit` every 5 ticks for deathTicks > 150!
        if dt > 150 && dt.is_multiple_of(5) && world.gamerules.do_mob_loot {
            let mut rem = 1000i32;
            while rem > 0 {
                let sp = vanilla_xp_split(rem);
                rem -= sp;
                pending_xp_orbs.push((mob.dimension, mob.x, mob.y, mob.z, sp as i16));
            }
        }

        // The last 2000 XP are emitted after the upward move. onLivingUpdate
        // also emits EXPLOSION_LARGE once per tick, including the final tick.
        mob.y += f64::from(0.1f32);
        mob.yaw += 20.0;
        mob.head_yaw = mob.yaw;
        particle(1, mob.y);
        if dt >= 200 {
            // Exact `EntityDragon.java:514-527`: final 2000 XP split via `EntityXPOrb.getXPSplit` (total 12,000 XP), Exit Portal, destroy entity!
            if world.gamerules.do_mob_loot {
                let mut rem = 2000i32;
                while rem > 0 {
                    let sp = vanilla_xp_split(rem);
                    rem -= sp;
                    pending_xp_orbs.push((mob.dimension, mob.x, mob.y, mob.z, sp as i16));
                }
            }
            pending_exit_portals.push((
                mob.dimension,
                mob.x.floor() as i32,
                mob.z.floor() as i32,
            ));
            world.mob_extra.remove(&mob.entity_id);
            broadcast_dim(players, mob.dimension, &pkt_destroy_entities(&[mob.entity_id]));
            if let Some(killer_cid) = mob.last_attacker
                && let Some(kp) = players.get_mut(&killer_cid)
            {
                *kp.stats_kill_entity
                    .entry("EnderDragon".to_string())
                    .or_insert(0) += 1;
                kp.add_stat("stat.mobKills", 1);
                kp.score = kp.score.saturating_add(1);
            }
            for p in players.values_mut() {
                if p.dimension == mob.dimension {
                    grant_achievement(p, "achievement.theEnd2");
                }
            }
            return false;
        }

        mob.dragon_death_ticks = dt.saturating_add(1);
        sync_mob_entity_tracker(mob, players, false);
        return true;
    }

    dragon_flight(mob, player_targets, alive_mobs, world, players, effects);
    sync_mob_entity_tracker(mob, players, false);
    true
}

/// Wither Boss (`EntityWither`, mob_type == 64): invuln countdown, natural regen, side heads & block breaking.
/// Returns `true` if the Wither is still in its spawn invulnerability countdown and should skip normal AI/physics.
#[allow(clippy::too_many_arguments)]
pub(super) fn tick_wither_boss_mob(
    mob: &mut ServerMob,
    mob_griefing: bool,
    difficulty: u8,
    player_targets: &[AiPlayerSnap],
    alive_mob_snaps: &[AiMobSnap],
    pending_explosions: &mut Vec<(i32, f64, f64, f64, f32, bool, bool, Option<i32>)>,
    pending_item_drops: &mut Vec<(i32, f64, f64, f64, ItemStack)>,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    let (prev_invuln, w_invuln, w_break_ready) = {
        let extra = world.mob_extra.entry(mob.entity_id).or_default();
        let prev = extra.wither_invuln;
        let mut break_now = false;
        if extra.wither_invuln > 0 {
            extra.wither_invuln -= 1;
        } else if extra.wither_block_break_timer > 0 {
            extra.wither_block_break_timer -= 1;
            if extra.wither_block_break_timer == 0 {
                break_now = true;
            }
        }
        (prev, extra.wither_invuln, break_now)
    };
    if prev_invuln > 0 {
        mob.vx = 0.0;
        mob.vy = 0.0;
        mob.vz = 0.0;
        broadcast_dim(players, mob.dimension, &pkt_md_int(mob.entity_id, 20, w_invuln));
        if w_invuln > 0 {
            if w_invuln % 10 == 0 && mob.hp < 300.0 {
                mob.hp = (mob.hp + 10.0).min(300.0);
                broadcast_dim(
                    players,
                    mob.dimension,
                    &pkt_entity_metadata_health(mob.entity_id, mob.hp),
                );
            }
            sync_mob_entity_tracker(mob, players, false);
            return true;
        } else {
            // Exact `EntityWither.updateAITasks`: when invuln hits 0, spawn explosion + global S28(1013)!
            // Pass `Some(mob.entity_id)` so the Wither excludes itself from its own spawn blast!
            pending_explosions.push((
                mob.dimension,
                mob.x,
                mob.y + mob_eye_height(64, false, 1),
                mob.z,
                7.0,
                mob_griefing,
                false,
                Some(mob.entity_id),
            ));
            broadcast_all(
                players,
                &pkt_effect(
                    1013,
                    BlockPos::new(
                        mob.x.floor() as i32,
                        mob.y.floor() as i32,
                        mob.z.floor() as i32,
                    ),
                    0,
                    true,
                ),
            );
        }
    }
    if mob.age_ticks.is_multiple_of(20) && mob.hp > 0.0 && mob.hp < 300.0 {
        mob.hp = (mob.hp + 1.0).min(300.0);
        broadcast_dim(players, mob.dimension, &pkt_entity_metadata_health(mob.entity_id, mob.hp));
    }
    // Wither 2 independent side heads (`EntityWither.java:229-286`, `DW 18` & `DW 19`, blue skulls after 15 idle ticks on Normal/Hard)!
    if difficulty > 0 {
        for head_idx in 0..2usize {
            let fire_ready = {
                let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
                if mob_extra.wither_side_cooldowns[head_idx] > 0 {
                    mob_extra.wither_side_cooldowns[head_idx] -= 1;
                    false
                } else {
                    true
                }
            };
            if fire_ready {
                // Exact `EntityWither.java:243-278`: check watched target (distance <= 30 & line-of-sight),
                // else randomly choose any visible non-undead mob or Survival/Adventure player in ±20 XZ / ±8 Y!
                let cur_watched = world
                    .mob_extra
                    .get(&mob.entity_id)
                    .map(|e| e.wither_side_targets[head_idx])
                    .unwrap_or(0);
                let eye_y = mob.y + mob_eye_height(64, false, 1);
                let mut side_target: Option<(i32, f64, f64, f64)> = None;
                if cur_watched > 0 {
                    let existing = alive_mob_snaps
                        .iter()
                        .find(|m| {
                            m.entity_id == cur_watched
                                && m.dim == mob.dimension
                                && !matches!(m.mob_type, 51 | 54 | 57 | 64)
                        })
                        .map(|m| (m.entity_id, m.x, m.y + m.eye_h * 0.5, m.z, m.y + m.eye_h))
                        .or_else(|| {
                            player_targets
                                .iter()
                                .find(|p| {
                                    p.entity_id == cur_watched
                                        && p.dim == mob.dimension
                                        && !p.is_dead
                                        && (p.gamemode == 0 || p.gamemode == 2)
                                })
                                .map(|p| (p.entity_id, p.x, p.y + p.eye_height * 0.5, p.z, p.y + p.eye_height))
                        });
                    if let Some((teid, tx, ty, tz, los_y)) = existing {
                        let distance_sq = (tx - mob.x).powi(2) + (ty - mob.y).powi(2) + (tz - mob.z).powi(2);
                        if distance_sq <= 900.0
                            && has_line_of_sight(world, mob.dimension, mob.x, eye_y, mob.z, tx, los_y, tz)
                        {
                            side_target = Some((teid, tx, ty, tz));
                        }
                    }
                }
                if side_target.is_none() {
                    let mut cands: Vec<(i32, f64, f64, f64, f64)> = Vec::new();
                    for m in alive_mob_snaps {
                        if m.entity_id != mob.entity_id
                            && m.dim == mob.dimension
                            && !matches!(m.mob_type, 51 | 54 | 57 | 64)
                            && (m.x - mob.x).abs() <= 20.0
                            && (m.y - mob.y).abs() <= 8.0
                            && (m.z - mob.z).abs() <= 20.0
                        {
                            cands.push((m.entity_id, m.x, m.y + m.eye_h * 0.5, m.z, m.y + m.eye_h));
                        }
                    }
                    for p in player_targets {
                        if p.dim == mob.dimension
                            && !p.is_dead
                            && (p.gamemode == 0 || p.gamemode == 2)
                            && (p.x - mob.x).abs() <= 20.0
                            && (p.y - mob.y).abs() <= 8.0
                            && (p.z - mob.z).abs() <= 20.0
                        {
                            cands.push((p.entity_id, p.x, p.y + p.eye_height * 0.5, p.z, p.y + p.eye_height));
                        }
                    }
                    for _ in 0..10 {
                        if cands.is_empty() {
                            break;
                        }
                        let pick = world.rng.next_int(cands.len() as u32) as usize;
                        let (teid, tx, ty, tz, los_y) = cands.swap_remove(pick);
                        if has_line_of_sight(world, mob.dimension, mob.x, eye_y, mob.z, tx, los_y, tz) {
                            side_target = Some((teid, tx, ty, tz));
                            break;
                        }
                    }
                }
                let dw_idx = 18u8 + head_idx as u8;
                if let Some((teid, tx, ty, tz)) = side_target {
                    // Exact `EntityWither.java:251-254`: reset idle counter when firing at a valid target!
                    let prev_tgt = {
                        let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
                        let prev = mob_extra.wither_side_targets[head_idx];
                        mob_extra.wither_side_targets[head_idx] = teid;
                        mob_extra.wither_side_cooldowns[head_idx] =
                            40 + world.rng.next_int(20) as u16;
                        mob_extra.wither_idle_ticks[head_idx] = 0;
                        prev
                    };
                    if prev_tgt != teid {
                        broadcast_dim(players, mob.dimension, &pkt_md_int(mob.entity_id, dw_idx, teid));
                    }
                    let ws_entity_id = *next_entity_id;
                    *next_entity_id += 1;
                    // Exact vanilla `EntityWither.java:345-361`: `angle = (renderYawOffset + 180 * head_idx) * PI / 180`
                    let rad = f64::from(mob.yaw + 180.0 * (head_idx as f32)).to_radians();
                    let sx = mob.x + rad.cos() * 1.3;
                    let sy = mob.y + 2.2;
                    let sz = mob.z + rad.sin() * 1.3;
                    let dx = tx - sx;
                    let dy = ty - sy;
                    let dz = tz - sz;
                    let d3 = (dx * dx + dy * dy + dz * dz).sqrt().max(0.1);
                    let (wvx, wvy, wvz) = ((dx / d3) * 0.85, (dy / d3) * 0.85, (dz / d3) * 0.85);
                    let wpos = BlockPos::new(sx.floor() as i32, sy.floor() as i32, sz.floor() as i32);
                    broadcast_effect_near(players, mob.dimension, 1014, wpos, 0);
                    broadcast_dim(
                        players,
                        mob.dimension,
                        &pkt_spawn_object(ws_entity_id, 66, sx, sy, sz, 0.0, mob.yaw, mob.entity_id, wvx, wvy, wvz),
                    );
                    world.projectile_shooters.insert(ws_entity_id, (mob.entity_id, mob.mob_type));
                    world.projectiles.push(ActiveProjectile {
                        entity_id: ws_entity_id,
                        kind: ProjectileKind::WitherSkull,
                        owner_conn_id: 0,
                        dimension: mob.dimension,
                        x: sx,
                        y: sy,
                        z: sz,
                        vx: wvx,
                        vy: wvy,
                        vz: wvz,
                        yaw: mob.yaw,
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
                } else {
                    // Exact `EntityWither.java:231-241`: when NO valid target is found, increment
                    // `wither_idle_ticks`; on Normal/Hard when `> 15`, fire a random BLUE skull!
                    let (prev_tgt, fire_blue_random) = {
                        let mob_extra = world.mob_extra.entry(mob.entity_id).or_default();
                        let prev = mob_extra.wither_side_targets[head_idx];
                        mob_extra.wither_side_targets[head_idx] = 0;
                        mob_extra.wither_side_cooldowns[head_idx] =
                            10 + world.rng.next_int(10) as u16;
                        let mut blue = false;
                        if difficulty >= 2 {
                            mob_extra.wither_idle_ticks[head_idx] =
                                mob_extra.wither_idle_ticks[head_idx].saturating_add(1);
                            if mob_extra.wither_idle_ticks[head_idx] > 15 {
                                mob_extra.wither_idle_ticks[head_idx] = 0;
                                blue = true;
                            }
                        }
                        (prev, blue)
                    };
                    if prev_tgt != 0 {
                        broadcast_dim(players, mob.dimension, &pkt_md_int(mob.entity_id, dw_idx, 0));
                    }
                    if fire_blue_random {
                        let ws_entity_id = *next_entity_id;
                        *next_entity_id += 1;
                        let head_off = if head_idx == 0 { -1.3 } else { 1.3 };
                        let rad = f64::from(mob.yaw).to_radians();
                        let sx = mob.x + rad.cos() * head_off;
                        let sy = mob.y + 2.2;
                        let sz = mob.z + rad.sin() * head_off;
                        let tx = mob.x + (world.rng.next_double() * 20.0 - 10.0);
                        let ty = mob.y + (world.rng.next_double() * 10.0 - 5.0);
                        let tz = mob.z + (world.rng.next_double() * 20.0 - 10.0);
                        let dx = tx - sx;
                        let dy = ty - sy;
                        let dz = tz - sz;
                        let d3 = (dx * dx + dy * dy + dz * dz).sqrt().max(0.1);
                        let (wvx, wvy, wvz) =
                            ((dx / d3) * 0.85, (dy / d3) * 0.85, (dz / d3) * 0.85);
                        let wpos = BlockPos::new(
                            sx.floor() as i32,
                            sy.floor() as i32,
                            sz.floor() as i32,
                        );
                        broadcast_effect_near(players, mob.dimension, 1014, wpos, 0);
                        broadcast_dim(
                            players,
                            mob.dimension,
                            &pkt_spawn_object(
                                ws_entity_id,
                                66,
                                sx,
                                sy,
                                sz,
                                0.0,
                                mob.yaw,
                                mob.entity_id,
                                wvx,
                                wvy,
                                wvz,
                            ),
                        );
                        world.blue_wither_skulls.insert(ws_entity_id);
                        broadcast_dim(
                            players,
                            mob.dimension,
                            &pkt_entity_metadata_byte(ws_entity_id, 10, 1),
                        );
                        world.projectile_shooters.insert(ws_entity_id, (mob.entity_id, mob.mob_type));
                        world.projectiles.push(ActiveProjectile {
                            entity_id: ws_entity_id,
                            kind: ProjectileKind::WitherSkull,
                            owner_conn_id: 0,
                            dimension: mob.dimension,
                            x: sx,
                            y: sy,
                            z: sz,
                            vx: wvx,
                            vy: wvy,
                            vz: wvz,
                            yaw: mob.yaw,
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
            }
        }
    }
    if w_break_ready && mob_griefing {
        let cx = mob.x.floor() as i32;
        let cy = mob.y.floor() as i32;
        let cz = mob.z.floor() as i32;
        let mut broke_any = false;
        for dx_b in -1..=1i32 {
            for dy_b in 0..=3i32 {
                for dz_b in -1..=1i32 {
                    let block_pos = BlockPos::new(cx + dx_b, cy + dy_b, cz + dz_b);
                    if !(1..256).contains(&block_pos.y) {
                        continue;
                    }
                    let block_state = world.get_block_in_dim(mob.dimension, block_pos);
                    let block_id = block_state >> 4;
                    if block_id != 0 && !matches!(block_id, 7 | 119 | 120 | 137 | 166) {
                        world.set_block_in_dim(mob.dimension, block_pos, block_states::AIR);
                        broadcast_dim(players, mob.dimension, &pkt_block_change(block_pos, block_states::AIR));
                        if world.gamerules.do_tile_drops {
                            let ctx = BlockLootContext::new(block_id, (block_state & 0x0F) as u8).with_explosion(true);
                            let drops = compute_block_drops(&ctx, &mut world.rng);
                            for d in drops.items {
                                pending_item_drops.push((
                                    mob.dimension,
                                    f64::from(block_pos.x) + 0.5,
                                    f64::from(block_pos.y) + 0.5,
                                    f64::from(block_pos.z) + 0.5,
                                    ItemStack::new(d.item_id, d.count, d.metadata),
                                ));
                            }
                        }
                        broke_any = true;
                    }
                }
            }
        }
        if broke_any {
            broadcast_effect_near(
                players,
                mob.dimension,
                1012,
                BlockPos::new(cx, cy, cz),
                0,
            );
        }
    }
    false
}
