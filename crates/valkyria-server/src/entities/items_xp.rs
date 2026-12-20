use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_inventory::recipes::item_max_durability;
use valkyria_nbt::combat_and_enchants::{
    EnchantmentId, applied_enchantment_level, unbreaking_damage_probability,
};
use valkyria_nbt::{ItemStack, max_stack_size};
use valkyria_physics::entity_physics::{
    DEFAULT_SLIPPERINESS, EntityAabb, ICE_SLIPPERINESS, ITEM_AIR_DRAG, ITEM_DESPAWN_AGE,
    ITEM_GRAVITY, ITEM_GROUND_BOUNCE, ITEM_HEIGHT, ITEM_MERGE_EXPAND_XZ,
    ITEM_PLAYER_THROW_PICKUP_DELAY, ITEM_VERTICAL_DRAG, ITEM_WIDTH, SLIME_SLIPPERINESS,
    XP_ORB_DESPAWN_AGE, XP_ORB_GRAVITY, XP_ORB_GROUND_BOUNCE, XP_ORB_MAGNET_ACCEL,
    XP_ORB_MAGNET_RANGE, XP_ORB_VERTICAL_DRAG, xp_split_values,
};

use super::projectile_impacts::is_projectile_blocking_at;
use crate::*;
// ============================================================================
// Projectile, Dropped Item, Scheduled Update & Food Tick Simulation
// ============================================================================

#[inline]
pub(crate) fn look_direction(yaw: f32, pitch: f32) -> (f64, f64, f64) {
    let yaw_rad = f64::from(yaw).to_radians();
    let pitch_rad = f64::from(pitch).to_radians();
    let dx = -yaw_rad.sin() * pitch_rad.cos();
    let dy = -pitch_rad.sin();
    let dz = yaw_rad.cos() * pitch_rad.cos();
    (dx, dy, dz)
}

pub(crate) fn spawn_dropped_item_from_player(
    conn_id: u64,
    stack: ItemStack,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let Some(p) = players.get(&conn_id) else {
        return;
    };
    let entity_id = *next_entity_id;
    *next_entity_id += 1;

    let (dx, dy, dz) = look_direction(p.yaw, p.pitch);
    let sx = p.x;
    let sy = p.y + p.eye_height() - 0.3;
    let sz = p.z;
    let vx = dx * 0.3;
    let vy = dy * 0.3 + 0.1;
    let vz = dz * 0.3;

    let dimension = p.dimension;
    let thrower_name = p.username.clone();
    let spawn_pkt = pkt_spawn_object(entity_id, 2, sx, sy, sz, 0.0, 0.0, 1, vx, vy, vz);
    let meta_pkt = pkt_entity_metadata_item(entity_id, &stack);
    let vel_pkt = pkt_entity_velocity(entity_id, vx, vy, vz);
    broadcast_dim(players, dimension, &spawn_pkt);
    broadcast_dim(players, dimension, &meta_pkt);
    broadcast_dim(players, dimension, &vel_pkt);

    world.dropped_item_throwers.insert(entity_id, thrower_name);
    world.dropped_items.push(DroppedItem {
        health: 5,
        entity_id: entity_id,
        dimension: dimension,
        stack,
        x: sx,
        y: sy,
        z: sz,
        vx,
        vy,
        vz,
        pickup_delay: ITEM_PLAYER_THROW_PICKUP_DELAY as u16, // Vanilla EntityPlayer.dropItem = 40 ticks (2.0s)
        age_ticks: 0,
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_dropped_item_at_in_dim(
    dimension: i32,
    x: f64,
    y: f64,
    z: f64,
    stack: ItemStack,
    pickup_delay: u16,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if stack.count == 0 || stack.item_id <= 0 {
        return;
    }
    let entity_id = *next_entity_id;
    *next_entity_id += 1;

    // Exact vanilla `EntityItem` initial scatter velocity (`EntityItem.java:34-36`): ±0.10 XZ, 0.2 Y.
    let vx = ((world.rng.next_double() * 0.20000000298023224 - 0.10000000149011612) as f32) as f64;
    let vy = 0.20000000298023224;
    let vz = ((world.rng.next_double() * 0.20000000298023224 - 0.10000000149011612) as f32) as f64;

    let spawn_pkt = pkt_spawn_object(entity_id, 2, x, y, z, 0.0, 0.0, 1, vx, vy, vz);
    let meta_pkt = pkt_entity_metadata_item(entity_id, &stack);
    let vel_pkt = pkt_entity_velocity(entity_id, vx, vy, vz);
    broadcast_dim(players, dimension, &spawn_pkt);
    broadcast_dim(players, dimension, &meta_pkt);
    broadcast_dim(players, dimension, &vel_pkt);

    world.dropped_items.push(DroppedItem {
        health: 5,
        entity_id: entity_id,
        dimension,
        stack,
        x,
        y,
        z,
        vx,
        vy,
        vz,
        pickup_delay,
        age_ticks: 0,
    });
}

/// Exact vanilla 1.8.9 `InventoryHelper.spawnItemStack` (`InventoryHelper.java:31-54`):
/// scatters a container slot's contents within `[0.1, 0.9]` of the block origin, splitting stacks
/// into random `10..=30` chunks with Gaussian scatter velocity `(g*0.05, g*0.05 + 0.2, g*0.05)`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_inventory_helper_stack_in_dim(
    dimension: i32,
    pos: BlockPos,
    mut stack: ItemStack,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if stack.count == 0 || stack.item_id <= 0 {
        return;
    }
    let dx = f64::from(world.rng.next_float() * 0.8 + 0.1);
    let dy = f64::from(world.rng.next_float() * 0.8 + 0.1);
    let dz = f64::from(world.rng.next_float() * 0.8 + 0.1);
    let sx = f64::from(pos.x) + dx;
    let sy = f64::from(pos.y) + dy;
    let sz = f64::from(pos.z) + dz;

    while stack.count > 0 {
        let chunk_count = ((world.rng.next_int(21) + 10) as u8).min(stack.count);
        stack.count = stack.count.saturating_sub(chunk_count);

        let mut chunk = stack.clone();
        chunk.count = chunk_count;

        let vx = next_gaussian(&mut world.rng) * 0.05;
        let vy = next_gaussian(&mut world.rng) * 0.05 + 0.2;
        let vz = next_gaussian(&mut world.rng) * 0.05;

        spawn_dropped_item_with_velocity_in_dim(
            dimension,
            sx,
            sy,
            sz,
            vx,
            vy,
            vz,
            chunk,
            10,
            world,
            players,
            next_entity_id,
        );
    }
}

/// Spawn a dropped `EntityItem` (`S0E type=2`) with explicit initial velocity
/// (used by `BehaviorDefaultDispenseItem.doDispense` for directional dispenser/dropper ejection).
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_dropped_item_with_velocity_in_dim(
    dimension: i32,
    x: f64,
    y: f64,
    z: f64,
    vx: f64,
    vy: f64,
    vz: f64,
    stack: ItemStack,
    pickup_delay: u16,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if stack.count == 0 || stack.item_id <= 0 {
        return;
    }
    let entity_id = *next_entity_id;
    *next_entity_id += 1;

    let spawn_pkt = pkt_spawn_object(entity_id, 2, x, y, z, 0.0, 0.0, 1, vx, vy, vz);
    let meta_pkt = pkt_entity_metadata_item(entity_id, &stack);
    let vel_pkt = pkt_entity_velocity(entity_id, vx, vy, vz);
    broadcast_dim(players, dimension, &spawn_pkt);
    broadcast_dim(players, dimension, &meta_pkt);
    broadcast_dim(players, dimension, &vel_pkt);

    world.dropped_items.push(DroppedItem {
        health: 5,
        entity_id: entity_id,
        dimension,
        stack,
        x,
        y,
        z,
        vx,
        vy,
        vz,
        pickup_delay,
        age_ticks: 0,
    });
}

#[inline]
fn block_slipperiness_for_id(block_id: u16) -> f32 {
    match block_id {
        79 | 174 => ICE_SLIPPERINESS,
        165 => SLIME_SLIPPERINESS,
        _ => DEFAULT_SLIPPERINESS,
    }
}

/// Vanilla 1.8.9 `BlockLiquid.modifyAcceleration` + `World.handleMaterialAcceleration` (`0.014` scale).
pub(crate) fn water_flow_acceleration_at(world: &mut ServerWorld, dimension: i32, pos: BlockPos) -> Option<(f64, f64)> {
    let block_state = world.get_block_in_dim(dimension, pos);
    let block_id = block_state >> 4;
    if block_id != 8 && block_id != 9 {
        return None;
    }
    let meta = (block_state & 0x0F) as i32;
    let cur_lvl = if (meta & 8) != 0 { 0 } else { meta & 7 };
    let mut fx = 0.0_f64;
    let mut fz = 0.0_f64;
    for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
        let npos = BlockPos::new(pos.x + dx, pos.y, pos.z + dz);
        let nst = world.get_block_in_dim(dimension, npos);
        let neighbor_id = nst >> 4;
        if neighbor_id == 8 || neighbor_id == 9 {
            let nmeta = (nst & 0x0F) as i32;
            let nlvl = if (nmeta & 8) != 0 { 0 } else { nmeta & 7 };
            let diff = nlvl - cur_lvl;
            fx += f64::from(dx * diff);
            fz += f64::from(dz * diff);
        } else if !is_projectile_blocking(neighbor_id) {
            let bpos = BlockPos::new(pos.x + dx, pos.y - 1, pos.z + dz);
            let bst = world.get_block_in_dim(dimension, bpos);
            let below_id = bst >> 4;
            if below_id == 8 || below_id == 9 {
                let bmeta = (bst & 0x0F) as i32;
                let blvl = if (bmeta & 8) != 0 { 0 } else { bmeta & 7 };
                let diff = (blvl + 8) - cur_lvl;
                fx += f64::from(dx * diff);
                fz += f64::from(dz * diff);
            }
        }
    }
    let len = (fx * fx + fz * fz).sqrt();
    if len > 1.0e-4 {
        Some((fx / len * 0.014, fz / len * 0.014))
    } else {
        None
    }
}

pub(crate) fn spawn_xp_orb_in_dim(
    dimension: i32,
    x: f64,
    y: f64,
    z: f64,
    value: i16,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if value <= 0 {
        return;
    }
    // Exact vanilla 1.8.9 `EntityXPOrb.getXPSplit` (`xp_split_values`).
    let splits: Vec<i32> = xp_split_values(i32::from(value));
    for split in splits {
        spawn_single_xp_orb_in_dim(dimension, x, y, z, split as i16, world, players, next_entity_id);
    }
}

/// EntityVillager.useRecipe creates one EntityXPOrb for the entire reward.
/// Other XP sources can use the split-award wrapper above.
pub(crate) fn spawn_single_xp_orb_in_dim(
    dimension: i32,
    x: f64,
    y: f64,
    z: f64,
    value: i16,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if value <= 0 {
        return;
    }
    let entity_id = *next_entity_id;
    *next_entity_id += 1;
    let vx = (((world.rng.next_double() * 0.20000000298023224 - 0.10000000149011612) as f32)
        * 2.0_f32) as f64;
    let vy = (((world.rng.next_double() * 0.2) as f32) * 2.0_f32) as f64;
    let vz = (((world.rng.next_double() * 0.20000000298023224 - 0.10000000149011612) as f32)
        * 2.0_f32) as f64;

    broadcast_dim(players, dimension, &pkt_spawn_xp_orb(entity_id, x, y, z, value));
    world.xp_orbs.push(XpOrb {
        entity_id: entity_id,
        dimension,
        x,
        y,
        z,
        vx,
        vy,
        vz,
        value,
        age_ticks: 0,
    });
}

pub(crate) fn tick_xp_orbs(world: &mut ServerWorld, players: &mut HashMap<u64, ConnectedPlayer>) {
    for extra in world.player_extra.values_mut() {
        extra.xp_cooldown = extra.xp_cooldown.saturating_sub(1);
    }
    if world.xp_orbs.is_empty() {
        return;
    }
    let mut active = std::mem::take(&mut world.xp_orbs);
    let mut survivors = Vec::with_capacity(active.len());

    let magnet_range_sq = XP_ORB_MAGNET_RANGE * XP_ORB_MAGNET_RANGE;
    for mut orb in active.drain(..) {
        orb.age_ticks += 1;
        if i32::from(orb.age_ticks) >= XP_ORB_DESPAWN_AGE || orb.y < -64.0 {
            broadcast_dim(players, orb.dimension, &pkt_destroy_entities(&[orb.entity_id]));
            continue;
        }
        // Vanilla `EntityXPOrb.attackEntityFrom`: lava (10/11) and fire (51) destroy XP orbs (lava plays fizz!).
        let orb_pos = BlockPos::new(orb.x.floor() as i32, orb.y.floor() as i32, orb.z.floor() as i32);
        let orb_block_id = world.get_block_in_dim(orb.dimension, orb_pos) >> 4;
        if matches!(orb_block_id, 10 | 11 | 51) {
            if matches!(orb_block_id, 10 | 11) {
                let pitch = 2.0 + world.rng.next_float() * 0.4;
                broadcast_sound_near(
                    players,
                    orb.dimension,
                    "random.fizz",
                    orb.x,
                    orb.y,
                    orb.z,
                    0.4,
                    pitch,
                );
            }
            broadcast_dim(players, orb.dimension, &pkt_destroy_entities(&[orb.entity_id]));
            continue;
        }

        // Pull toward nearest alive non-spectator player within XP_ORB_MAGNET_RANGE blocks in same dimension.
        let nearest = players
            .values()
            .filter(|p| p.gamemode != 3 && !p.is_dead && p.dimension == orb.dimension)
            .filter_map(|p| {
                let dx = p.x - orb.x;
                let dy = (p.y + p.eye_height()) - orb.y;
                let dz = p.z - orb.z;
                let dist_sq = dx * dx + dy * dy + dz * dz;
                if dist_sq <= magnet_range_sq {
                    let body_dy = (p.y + 0.9) - orb.y;
                    let pickup_dist_sq = dx * dx + body_dy * body_dy + dz * dz;
                    Some((dist_sq, pickup_dist_sq, p.conn_id, p.entity_id, dx, dy, dz))
                } else {
                    None
                }
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));

        if let Some((_dist_sq, pickup_dist_sq, target_conn, target_eid, dx, dy, dz)) = nearest {
            let xp_cd = world
                .player_extra
                .get(&target_conn)
                .map(|e| e.xp_cooldown)
                .unwrap_or(0);
            if pickup_dist_sq <= 2.25 && orb.age_ticks >= 2 && xp_cd == 0 {
                world.player_extra.entry(target_conn).or_default().xp_cooldown = 2;
                let pitch = 0.5_f32
                    * ((world.rng.next_float() - world.rng.next_float()) * 0.7_f32 + 1.8_f32);
                let levelup_snd = players
                    .get_mut(&target_conn)
                    .and_then(|p| add_player_xp_points(p, i32::from(orb.value)));
                if let Some((ldim, lx, ly, lz, lvol)) = levelup_snd {
                    broadcast_sound_near(players, ldim, "random.levelup", lx, ly, lz, lvol, 1.0);
                }
                broadcast_dim(
                    players,
                    orb.dimension,
                    &pkt_collect_item(orb.entity_id, target_eid),
                );
                broadcast_sound_near(
                    players,
                    orb.dimension,
                    "random.orb",
                    orb.x,
                    orb.y,
                    orb.z,
                    0.1,
                    pitch,
                );
                broadcast_dim(players, orb.dimension, &pkt_destroy_entities(&[orb.entity_id]));
                continue;
            }
            // Exact vanilla `EntityXPOrb.onUpdate` quadratic magnet pull: `(1 - d/8)^2 * 0.1` toward eye pos.
            let ndx = dx / XP_ORB_MAGNET_RANGE;
            let ndy = dy / XP_ORB_MAGNET_RANGE;
            let ndz = dz / XP_ORB_MAGNET_RANGE;
            let dist_norm = (ndx * ndx + ndy * ndy + ndz * ndz).sqrt();
            let factor = 1.0 - dist_norm;
            if factor > 0.0 && dist_norm > 0.0 {
                let pull = factor * factor;
                orb.vx += (ndx / dist_norm) * pull * XP_ORB_MAGNET_ACCEL;
                orb.vy += (ndy / dist_norm) * pull * XP_ORB_MAGNET_ACCEL;
                orb.vz += (ndz / dist_norm) * pull * XP_ORB_MAGNET_ACCEL;
            }
        }

        // Water flow push for XP orbs (`EntityXPOrb.handleWaterMovement`)
        let current_pos = BlockPos::new(orb.x.floor() as i32, orb.y.floor() as i32, orb.z.floor() as i32);
        if let Some((fx, fz)) = water_flow_acceleration_at(world, orb.dimension, current_pos) {
            orb.vx += fx;
            orb.vz += fz;
        }

        orb.vy -= XP_ORB_GRAVITY;

        // Axis-separated Y -> X -> Z movement so XP orbs slide horizontally on ground instead of freezing.
        let ny = orb.y + orb.vy;
        let below = BlockPos::new(orb.x.floor() as i32, ny.floor() as i32, orb.z.floor() as i32);
        let on_ground = if orb.vy < 0.0 && is_projectile_blocking_at(world, orb.dimension, below) {
            orb.y = f64::from(below.y + 1);
            true
        } else if orb.vy > 0.0
            && is_projectile_blocking_at(
                world,
                orb.dimension,
                BlockPos::new(orb.x.floor() as i32, (ny + 0.5).floor() as i32, orb.z.floor() as i32),
            )
        {
            orb.vy = 0.0;
            false
        } else {
            orb.y = ny;
            false
        };

        let nx = orb.x + orb.vx;
        let x_pos = BlockPos::new(nx.floor() as i32, (orb.y + 0.05).floor() as i32, orb.z.floor() as i32);
        if is_projectile_blocking_at(world, orb.dimension, x_pos) {
            orb.vx = 0.0;
        } else {
            orb.x = nx;
        }

        let nz = orb.z + orb.vz;
        let z_pos = BlockPos::new(orb.x.floor() as i32, (orb.y + 0.05).floor() as i32, nz.floor() as i32);
        if is_projectile_blocking_at(world, orb.dimension, z_pos) {
            orb.vz = 0.0;
        } else {
            orb.z = nz;
        }

        let drag = if on_ground {
            let under_block_id = world.get_block_in_dim(
                orb.dimension,
                BlockPos::new(
                    orb.x.floor() as i32,
                    (orb.y - 0.05).floor() as i32,
                    orb.z.floor() as i32,
                ),
            ) >> 4;
            f64::from(block_slipperiness_for_id(under_block_id) * ITEM_AIR_DRAG)
        } else {
            f64::from(ITEM_AIR_DRAG)
        };
        orb.vx *= drag;
        orb.vz *= drag;
        orb.vy *= XP_ORB_VERTICAL_DRAG;
        if on_ground {
            orb.vy *= XP_ORB_GROUND_BOUNCE;
            if orb.vy.abs() < 0.02 {
                orb.vy = 0.0;
            }
        }

        if orb.age_ticks <= 20 || orb.vx.abs() > 0.01 || orb.vy.abs() > 0.01 || orb.vz.abs() > 0.01
        {
            broadcast_dim(
                players,
                orb.dimension,
                &pkt_entity_teleport(orb.entity_id, orb.x, orb.y, orb.z, 0.0, 0.0, on_ground),
            );
        }
        survivors.push(orb);
    }

    world.xp_orbs = survivors;
}

/// Vanilla 1.8.9 maximum durability (`Item.getMaxDamage()`) for tools, weapons, and armor.
#[inline]
pub(crate) fn max_tool_durability(item_id: i16) -> i16 {
    item_max_durability(item_id).unwrap_or(0)
}

/// Vanilla 1.8.9 `ItemStack.isItemStackDamageable` (`ItemStack.java:160`):
/// returns `true` when `tag.Unbreakable` is non-zero (immune to all durability loss).
#[inline]
pub(crate) fn is_item_unbreakable(stack: &ItemStack) -> bool {
    stack
        .nbt
        .as_ref()
        .and_then(|n| n.get_byte("Unbreakable"))
        .unwrap_or(0)
        != 0
}

/// Damage the player's currently held tool/weapon in Survival/Adventure (`!isCreativeMode`),
/// respecting `Unbreakable: 1b` and Unbreaking enchantment.
pub(crate) fn damage_held_tool_in_survival(
    conn_id: u64,
    amount: i16,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    if amount <= 0 {
        return;
    }
    let Some(p) = players.get_mut(&conn_id) else {
        return;
    };
    if p.gamemode == 1 || p.gamemode == 3 {
        return;
    }
    let slot_idx = 36 + (p.held_slot as usize).min(8);
    let Some(stack) = p.inventory[slot_idx].as_mut() else {
        return;
    };
    let max_dur = max_tool_durability(stack.item_id);
    if max_dur <= 0 || is_item_unbreakable(stack) {
        return;
    }

    let unbreaking = applied_enchantment_level(stack, EnchantmentId::Unbreaking);
    let mut actual_damage = 0i16;
    for _ in 0..amount {
        if unbreaking <= 0
            || world.rng.next_double() < unbreaking_damage_probability(unbreaking, false)
        {
            actual_damage += 1;
        }
    }
    if actual_damage == 0 {
        return;
    }

    stack.damage = stack.damage.saturating_add(actual_damage);
    if stack.damage > max_dur {
        let broken_id = stack.item_id;
        let pdim = p.dimension;
        let (px, py, pz) = (p.x, p.y, p.z);
        p.inventory[slot_idx] = None;
        *p.stats_break_item.entry(broken_id).or_insert(0) += 1;
        p.send(pkt_set_slot(0, slot_idx as i16, None));
        let pitch = 0.8 + world.rng.next_float() * 0.4;
        broadcast_sound_near(players, pdim, "random.break", px, py, pz, 0.8, pitch);
    } else {
        let updated = stack.clone();
        p.send(pkt_set_slot(0, slot_idx as i16, Some(&updated)));
    }
}

pub(crate) fn try_insert_into_player_inventory(player: &mut ConnectedPlayer, stack: &mut ItemStack) -> Vec<usize> {
    let mut modified = Vec::new();
    let max_sz = max_stack_size(stack.item_id).max(1);

    // Pass 1: merge into existing matching stacks (hotbar 36..45, then main 9..36).
    for idx in (36..45).chain(9..36) {
        if stack.count == 0 {
            break;
        }
        if let Some(existing) = player.inventory[idx].as_mut()
            && stacks_can_merge(existing, stack)
            && existing.count < max_sz
        {
            let transfer = stack.count.min(max_sz - existing.count);
            existing.count += transfer;
            stack.count -= transfer;
            modified.push(idx);
        }
    }

    // Pass 2: fill empty slots (hotbar 36..45, then main 9..36).
    for idx in (36..45).chain(9..36) {
        if stack.count == 0 {
            break;
        }
        if player.inventory[idx].is_none() {
            let transfer = stack.count.min(max_sz);
            let mut placed = stack.clone();
            placed.count = transfer;
            player.inventory[idx] = Some(placed);
            stack.count -= transfer;
            modified.push(idx);
        }
    }

    modified
}

/// EntityPlayer.onLivingUpdate tests the item's whole box, including its
/// quarter-block height. Mounted players use the union with their mount.
pub(crate) fn player_reaches_drop(p: &ConnectedPlayer, x: f64, y: f64, z: f64, world: &ServerWorld) -> bool {
    let rider = EntityAabb::for_entity(p.x, p.y, p.z, 0.6, 1.8);
    let mount = p.riding_entity_id.and_then(|id| {
        if let Some(v) = world.vehicles.iter().find(|v| v.entity_id == id && v.dimension == p.dimension) {
            let (width, height) = if matches!(v.kind, VehicleKind::Boat) { (1.5, 0.6) } else { (0.98, 0.7) };
            return Some(EntityAabb::for_entity(v.x, v.y, v.z, width, height));
        }
        let m = world.mobs.iter().find(|m| m.entity_id == id && m.dimension == p.dimension && m.hp > 0.)?;
        let (width, height) = mob_hitbox_size_for_mob(m.mob_type, m.is_baby, world.mob_extra.get(&id));
        Some(EntityAabb::for_entity(m.x, m.y, m.z, width as f32, height as f32))
    });
    let area = match mount {
        Some(body) => rider.union(body).expand(1.0, 0.0, 1.0),
        None => rider.expand(1.0, 0.5, 1.0),
    };
    area.intersects(&EntityAabb::for_entity(x, y, z, ITEM_WIDTH, ITEM_HEIGHT))
}

impl DroppedItem {
    /// An empty former chunk also needs an MCA write after its last drop
    /// leaves, even when no player or changed block keeps the chunk dirty.
    pub(crate) fn storage_chunk(&self) -> (i8, i32, i32) {
        (self.dimension as i8, (self.x.floor() as i32) >> 4, (self.z.floor() as i32) >> 4)
    }
}

pub(crate) fn tick_dropped_items(world: &mut ServerWorld, players: &mut HashMap<u64, ConnectedPlayer>) {
    if world.dropped_items.is_empty() {
        return;
    }
    let mut active = std::mem::take(&mut world.dropped_items);
    let mut survivors = Vec::with_capacity(active.len());

    for mut item in active.drain(..) {
        let old_chunk = item.storage_chunk();
        item.age_ticks = item.age_ticks.saturating_add(1);
        // Exact vanilla `EntityItem.onUpdate` (`EntityItem.java:66`): `32767` = infinite pickup delay (never decremented).
        if item.pickup_delay > 0 && item.pickup_delay != 32767 {
            item.pickup_delay -= 1;
        }

        // Despawn after 5 minutes (ITEM_DESPAWN_AGE = 6000 ticks, skipped for `no_despawn_items` like Nether Star!)
        // or falling into void (y < -64.0).
        let is_no_despawn = world.no_despawn_items.contains(&item.entity_id);
        if (!is_no_despawn && i32::from(item.age_ticks) >= ITEM_DESPAWN_AGE) || item.y < -64.0 {
            world.dirty_chunks.insert(old_chunk);
            world.no_despawn_items.remove(&item.entity_id);
            world.dropped_item_throwers.remove(&item.entity_id);
            let destroy = pkt_destroy_entities(&[item.entity_id]);
            broadcast_dim(players, item.dimension, &destroy);
            continue;
        }

        // Fire (51), Lava (10/11), and Cactus (81) destruction for non-Nether-Star items (`EntityItem.java`).
        let current_pos = BlockPos::new(item.x.floor() as i32, item.y.floor() as i32, item.z.floor() as i32);
        let current_block_id = world.get_block_in_dim(item.dimension, current_pos) >> 4;
        let touching_cactus = current_block_id == 81
            || [(-0.15, 0.0), (0.15, 0.0), (0.0, -0.15), (0.0, 0.15)]
                .iter()
                .any(|&(ox, oz)| {
                    let cbp = BlockPos::new(
                        (item.x + ox).floor() as i32,
                        item.y.floor() as i32,
                        (item.z + oz).floor() as i32,
                    );
                    (world.get_block_in_dim(item.dimension, cbp) >> 4) == 81
                });
        // Fire (51), Lava (10/11), and Cactus (81) destroy ALL items in vanilla 1.8.9 (Nether Star is explosion-only!).
        if matches!(current_block_id, 10 | 11 | 51) || touching_cactus {
            if matches!(current_block_id, 10 | 11) {
                let fizz_pitch = 2.0 + world.rng.next_float() * 0.4;
                broadcast_sound_near(
                    players,
                    item.dimension,
                    "random.fizz",
                    item.x,
                    item.y,
                    item.z,
                    0.4,
                    fizz_pitch,
                );
            }
            world.dirty_chunks.insert(old_chunk);
            world.no_despawn_items.remove(&item.entity_id);
            world.dropped_item_throwers.remove(&item.entity_id);
            broadcast_dim(players, item.dimension, &pkt_destroy_entities(&[item.entity_id]));
            continue;
        }

        // Water flow push (`EntityItem.handleWaterMovement` / `World.handleMaterialAcceleration`).
        if let Some((fx, fz)) = water_flow_acceleration_at(world, item.dimension, current_pos) {
            item.vx += fx;
            item.vz += fz;
        }

        // Exact `EntityItem` gravity, axis-separated movement (NEVER freezing X/Z on ground!),
        // slipperiness * 0.98 ground drag, and -0.5 landing bounce.
        item.vy -= ITEM_GRAVITY;

        let ny = item.y + item.vy;
        let below = BlockPos::new(item.x.floor() as i32, ny.floor() as i32, item.z.floor() as i32);
        let on_ground = if item.vy < 0.0 && is_projectile_blocking_at(world, item.dimension, below) {
            item.y = f64::from(below.y + 1);
            true
        } else if item.vy > 0.0
            && is_projectile_blocking_at(
                world,
                item.dimension,
                BlockPos::new(
                    item.x.floor() as i32,
                    (ny + f64::from(ITEM_HEIGHT)).floor() as i32,
                    item.z.floor() as i32,
                ),
            )
        {
            item.vy = 0.0;
            false
        } else {
            item.y = ny;
            false
        };

        let nx = item.x + item.vx;
        let x_pos = BlockPos::new(nx.floor() as i32, (item.y + 0.05).floor() as i32, item.z.floor() as i32);
        if is_projectile_blocking_at(world, item.dimension, x_pos) {
            item.vx = 0.0;
        } else {
            item.x = nx;
        }

        let nz = item.z + item.vz;
        let z_pos = BlockPos::new(item.x.floor() as i32, (item.y + 0.05).floor() as i32, nz.floor() as i32);
        if is_projectile_blocking_at(world, item.dimension, z_pos) {
            item.vz = 0.0;
        } else {
            item.z = nz;
        }

        let drag = if on_ground {
            let under_block_id = world.get_block_in_dim(
                item.dimension,
                BlockPos::new(
                    item.x.floor() as i32,
                    (item.y - 0.05).floor() as i32,
                    item.z.floor() as i32,
                ),
            ) >> 4;
            f64::from(block_slipperiness_for_id(under_block_id) * ITEM_AIR_DRAG)
        } else {
            f64::from(ITEM_AIR_DRAG)
        };
        item.vx *= drag;
        item.vz *= drag;
        item.vy *= ITEM_VERTICAL_DRAG;
        if on_ground {
            item.vy *= ITEM_GROUND_BOUNCE;
            if item.vy.abs() < 0.02 {
                item.vy = 0.0;
            }
        }

        // Check player pickup once pickup_delay reaches 0 (iterate ALL nearby players so a full inventory doesn't block others!).
        let mut collected = false;
        if item.pickup_delay == 0 {
            let candidates: Vec<(u64, i32)> = players
                .values()
                .filter(|p| {
                    !p.is_dead
                        && p.health > 0.0
                        && p.gamemode != 3
                        && p.dimension == item.dimension
                        && player_reaches_drop(p, item.x, item.y, item.z, world)
                })
                .map(|p| (p.conn_id, p.entity_id))
                .collect();

            for (collector_conn_id, collector_eid) in candidates {
                let picked_item_id = item.stack.item_id;
                let mut modified_slots = Vec::new();
                let mut collector_name: Option<String> = None;
                if let Some(p) = players.get_mut(&collector_conn_id) {
                    modified_slots = try_insert_into_player_inventory(p, &mut item.stack);
                    for &slot in &modified_slots {
                        p.send(pkt_set_slot(0, slot as i16, p.inventory[slot].as_ref()));
                    }
                    if !modified_slots.is_empty() {
                        collector_name = Some(p.username.clone());
                        match picked_item_id {
                            17 | 162 => grant_achievement(p, "achievement.mineWood"),
                            265 => grant_achievement(p, "achievement.acquireIron"),
                            264 => grant_achievement(p, "achievement.diamonds"),
                            334 => grant_achievement(p, "achievement.killCow"),
                            369 => grant_achievement(p, "achievement.blazeRod"),
                            _ => {}
                        }
                    }
                }
                if !modified_slots.is_empty() {
                    // Exact vanilla `EntityItem.onCollideWithPlayer` (`EntityItem.java:267-271`):
                    // picking up a Diamond thrown by another player grants `"achievement.diamondsToYou"` to the thrower!
                    if picked_item_id == 264
                        && let Some(ref cname) = collector_name
                        && let Some(thrower_name) =
                            world.dropped_item_throwers.get(&item.entity_id).cloned()
                        && thrower_name != *cname
                        && let Some(thrower) =
                            players.values_mut().find(|pl| pl.username == thrower_name)
                    {
                        grant_achievement(thrower, "achievement.diamondsToYou");
                    }
                    let collect_pkt = pkt_collect_item(item.entity_id, collector_eid);
                    let pop_pitch = ((world.rng.next_float() - world.rng.next_float()) * 0.7_f32
                        + 1.0_f32)
                        * 2.0_f32;
                    broadcast_dim(players, item.dimension, &collect_pkt);
                    broadcast_sound_near(
                        players,
                        item.dimension,
                        "random.pop",
                        item.x,
                        item.y,
                        item.z,
                        0.2,
                        pop_pitch,
                    );

                    if item.stack.count == 0 {
                        world.dirty_chunks.insert(old_chunk);
                        world.no_despawn_items.remove(&item.entity_id);
                        world.dropped_item_throwers.remove(&item.entity_id);
                        let destroy_pkt = pkt_destroy_entities(&[item.entity_id]);
                        broadcast_dim(players, item.dimension, &destroy_pkt);
                        collected = true;
                        break;
                    } else {
                        let meta_pkt = pkt_entity_metadata_item(item.entity_id, &item.stack);
                        broadcast_dim(players, item.dimension, &meta_pkt);
                    }
                }
            }
        }

        if !collected {
            if item.age_ticks <= 20
                || item.vx.abs() > 0.01
                || item.vy.abs() > 0.01
                || item.vz.abs() > 0.01
            {
                let tp = pkt_entity_teleport(
                    item.entity_id,
                    item.x,
                    item.y,
                    item.z,
                    0.0,
                    0.0,
                    on_ground,
                );
                broadcast_dim(players, item.dimension, &tp);
            }
            if item.storage_chunk() != old_chunk {
                world.dirty_chunks.insert(old_chunk);
            }
            survivors.push(item);
        }
    }

    // Exact vanilla `EntityItem.searchForOtherItemsNearby()` + `combineItems`:
    // expand AABB by (0.5, 0.0, 0.5), refuse merge if `a + b > max_stack_size`,
    // preserve `max(pickup_delay)` and `min(age_ticks)`.
    let mut i = 0;
    while i < survivors.len() {
        let max_sz = max_stack_size(survivors[i].stack.item_id).max(1);
        if survivors[i].stack.count >= max_sz {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < survivors.len() {
            let bb_i = EntityAabb::for_entity(
                survivors[i].x,
                survivors[i].y,
                survivors[i].z,
                ITEM_WIDTH,
                ITEM_HEIGHT,
            )
            .expand(ITEM_MERGE_EXPAND_XZ, 0.0, ITEM_MERGE_EXPAND_XZ);
            let bb_j = EntityAabb::for_entity(
                survivors[j].x,
                survivors[j].y,
                survivors[j].z,
                ITEM_WIDTH,
                ITEM_HEIGHT,
            );
            let combined_count =
                u16::from(survivors[i].stack.count) + u16::from(survivors[j].stack.count);
            // Exact vanilla `EntityItem.combineItems` (`EntityItem.java:133-135`):
            // refuse merge if either stack has infinite pickup delay (`32767`) or `no_despawn` (`age == -32768`).
            let can_merge = survivors[i].dimension == survivors[j].dimension
                && survivors[i].pickup_delay != 32767
                && survivors[j].pickup_delay != 32767
                && !world.no_despawn_items.contains(&survivors[i].entity_id)
                && !world.no_despawn_items.contains(&survivors[j].entity_id)
                && survivors[i].stack.item_id == survivors[j].stack.item_id
                && survivors[i].stack.damage == survivors[j].stack.damage
                && survivors[i].stack.nbt == survivors[j].stack.nbt
                && bb_i.intersects(&bb_j)
                && combined_count <= u16::from(max_sz);
            if can_merge {
                let dimension = survivors[i].dimension;
                let merged_delay = survivors[i].pickup_delay.max(survivors[j].pickup_delay);
                let merged_age = survivors[i].age_ticks.min(survivors[j].age_ticks);
                survivors[i].stack.count = combined_count as u8;
                survivors[i].pickup_delay = merged_delay;
                survivors[i].age_ticks = merged_age;
                let meta_i = pkt_entity_metadata_item(survivors[i].entity_id, &survivors[i].stack);
                broadcast_dim(players, dimension, &meta_i);
                world.dirty_chunks.insert(survivors[j].storage_chunk());
                let dead_entity_id = survivors[j].entity_id;
                world.dropped_item_throwers.remove(&dead_entity_id);
                broadcast_dim(players, dimension, &pkt_destroy_entities(&[dead_entity_id]));
                survivors.remove(j);
                continue;
            }
            j += 1;
        }
        i += 1;
    }

    world.dropped_items = survivors;
}
