use std::collections::{HashMap, HashSet};

use valkyria_core::{BlockPos, ChunkPos};
use valkyria_nbt::{ItemStack, max_stack_size};
use valkyria_physics::entity_physics::ITEM_DEFAULT_PICKUP_DELAY;
use valkyria_physics::vehicles::{
    BOAT_MAX_SPEED_MULTIPLIER, BOAT_MIN_SPEED_MULTIPLIER, BoatPhysicsState, BoatRiderInput,
    BoatWorld, MINECART_MOUNTED_Y_OFFSET, MINECART_VOID_KILL_Y, MinecartPhysicsState, VehicleAabb,
    floor_double,
};
use valkyria_world::interactions::is_normal_cube;
use valkyria_world::wave6_mechanics::is_repeater_locked;

use crate::*;
/// Vanilla 1.8.9 `BlockRailDetector.getDectectionBox` (`BlockRailDetector.java:149-152`):
/// `[x + 0.2, y, z + 0.2]` to `[x + 0.8, y + 0.8, z + 0.8]` intersected with all Minecart AABBs (`0.98 × 0.7 × 0.98`).
pub(crate) fn detector_rail_has_minecart(dimension: i32, pos: BlockPos, world: &ServerWorld) -> bool {
    let bx_min = f64::from(pos.x) + 0.2;
    let bx_max = f64::from(pos.x) + 0.8;
    let by_min = f64::from(pos.y);
    let by_max = f64::from(pos.y) + 0.8;
    let bz_min = f64::from(pos.z) + 0.2;
    let bz_max = f64::from(pos.z) + 0.8;
    world.vehicles.iter().any(|v| {
        v.kind != VehicleKind::Boat
            && v.dimension == dimension
            && (v.x + 0.49) > bx_min
            && (v.x - 0.49) < bx_max
            && (v.y + 0.7) > by_min
            && v.y < by_max
            && (v.z + 0.49) > bz_min
            && (v.z - 0.49) < bz_max
    })
}

pub(crate) fn tick_scheduled_updates(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if world.scheduled_updates.is_empty() {
        return;
    }
    let world_age = world.world_age;
    let updates = std::mem::take(&mut world.scheduled_updates);
    let mut ready = Vec::new();
    let mut remaining = Vec::with_capacity(updates.len());
    for upd in updates {
        if upd.due_tick <= world_age {
            ready.push(upd);
        } else {
            remaining.push(upd);
        }
    }
    // Exact vanilla `NextTickListEntry.compareTo`: due_tick ascending, then priority ascending (-3 < -2 < -1 < 0), FIFO tie-break!
    ready.sort_by_key(|u| (u.due_tick, u.priority));
    let mut redstone_positions = Vec::new();
    for mut upd in ready {
        let current = world.get_block_in_dim(upd.dimension, upd.pos);
        let cur_bid = current >> 4;
        if cur_bid == upd.expected_block_id
            || (matches!(upd.expected_block_id, 75 | 76) && matches!(cur_bid, 75 | 76))
            || (matches!(upd.expected_block_id, 149 | 150) && matches!(cur_bid, 149 | 150))
        {
            // Falling Blocks (12 Sand, 13 Gravel, 122 Dragon Egg, 145 Anvil): 2-tick / 5-tick delayed fall check!
            if matches!(cur_bid, 12 | 13 | 122 | 145) {
                execute_falling_block_tick_in_dim(
                    upd.dimension,
                    upd.pos,
                    world,
                    players,
                    next_entity_id,
                );
                continue;
            }
            // Redstone Torch (75/76): 2-tick scheduled update (`BlockRedstoneTorch.updateTick`).
            if matches!(cur_bid, 75 | 76) {
                if evaluate_redstone_torch_in_dim(upd.dimension, upd.pos, world, players) {
                    redstone_positions.push((upd.dimension, upd.pos));
                }
                continue;
            }
            // Comparator (149/150): 2-tick scheduled update (`BlockRedstoneComparator.updateTick`).
            if matches!(cur_bid, 149 | 150) {
                if evaluate_comparator_in_dim(upd.dimension, upd.pos, world, players) {
                    redstone_positions.push((upd.dimension, upd.pos));
                }
                continue;
            }
            // BlockRedstoneLight.updateTick rechecks power when the original
            // four-tick delay expires, including after a short second pulse.
            if cur_bid == 124 && (upd.new_state >> 4) == 123
                && block_is_powered_in_dim(upd.dimension, upd.pos, world)
            {
                continue;
            }
            // Dispenser / Dropper (23/158): 4-tick scheduled update (`BlockDispenser.updateTick`).
            if matches!(cur_bid, 23 | 158) {
                dispense_from_block(
                    upd.dimension,
                    upd.pos,
                    cur_bid,
                    current & 7,
                    world,
                    players,
                    next_entity_id,
                );
                continue;
            }
            // Repeater (93/94): `BlockRedstoneDiode.updateTick` re-evaluates lock, live input power & live delay meta!
            if matches!(cur_bid, 93 | 94) {
                let live_meta = current & 0x0F;
                if is_repeater_locked(upd.pos, live_meta as u8, |p| {
                    world.get_block_in_dim(upd.dimension, p)
                }) {
                    continue;
                }
                let (bx, bz) = horiz_offset((live_meta & 3) as u8);
                let back_pos = BlockPos::new(upd.pos.x + bx, upd.pos.y, upd.pos.z + bz);
                let should_be_powered =
                    get_redstone_power_in_dim(upd.dimension, back_pos, upd.pos, false, world) > 0;
                let is_powered = cur_bid == 94;
                if is_powered && !should_be_powered {
                    let off_st = (93u16 << 4) | live_meta;
                    world.set_block_in_dim(upd.dimension, upd.pos, off_st);
                    broadcast_dim(players, upd.dimension, &pkt_block_change(upd.pos, off_st));
                    redstone_positions.push((upd.dimension, upd.pos));
                } else if !is_powered {
                    let on_st = (94u16 << 4) | live_meta;
                    world.set_block_in_dim(upd.dimension, upd.pos, on_st);
                    broadcast_dim(players, upd.dimension, &pkt_block_change(upd.pos, on_st));
                    redstone_positions.push((upd.dimension, upd.pos));
                    if !should_be_powered {
                        let delay_ticks = i64::from(((live_meta >> 2) & 3) + 1) * 2;
                        // Exact vanilla `BlockRedstoneDiode.java:46`: turn-off update uses priority `-1`.
                        remaining.push(ScheduledBlockUpdate {
                            due_tick: world_age + delay_ticks,
                            priority: -1,
                            dimension: upd.dimension,
                            pos: upd.pos,
                            expected_block_id: 94,
                            new_state: (93u16 << 4) | live_meta,
                            click_sound: false,
                        });
                    }
                }
                continue;
            }
            // Detector Rail (28): 20-tick scheduled off-check (`BlockRailDetector.updateTick`).
            // Exact vanilla detection box `[x+0.2..x+0.8, y..y+0.8, z+0.2..z+0.8]` (`BlockRailDetector.java:149-152`)!
            if upd.expected_block_id == 28 {
                let occupied = detector_rail_has_minecart(upd.dimension, upd.pos, world);
                if occupied {
                    update_comparators_around_in_dim(upd.dimension, upd.pos, world, players);
                    upd.due_tick = world_age + 20;
                    remaining.push(upd);
                    continue;
                }
                let off_state = current & !8;
                if off_state != current {
                    world.set_block_in_dim(upd.dimension, upd.pos, off_state);
                    broadcast_dim(players, upd.dimension, &pkt_block_change(upd.pos, off_state));
                    update_comparators_around_in_dim(upd.dimension, upd.pos, world, players);
                    redstone_positions.push((upd.dimension, upd.pos));
                }
                continue;
            }
            // Exact vanilla `BlockButton.updateTick` (`BlockButton.java:185-235`):
            // Wooden Button (`143`) stays pressed & reschedules +30 ticks while any Arrow intersects it!
            if cur_bid == 143 && (current & 8) != 0 && (upd.new_state & 8) == 0 {
                let arrow_holding = world.projectiles.iter().any(|pr| {
                    pr.dimension == upd.dimension
                        && pr.kind == ProjectileKind::Arrow
                        && (pr.stuck_block == Some(upd.pos)
                            || (pr.x + 0.25 > f64::from(upd.pos.x)
                                && pr.x - 0.25 < f64::from(upd.pos.x + 1)
                                && pr.y + 0.5 > f64::from(upd.pos.y)
                                && pr.y < f64::from(upd.pos.y + 1)
                                && pr.z + 0.25 > f64::from(upd.pos.z)
                                && pr.z - 0.25 < f64::from(upd.pos.z + 1)))
                });
                if arrow_holding {
                    upd.due_tick = world_age + 30;
                    remaining.push(upd);
                    continue;
                }
            }
            world.set_block_in_dim(upd.dimension, upd.pos, upd.new_state);
            let pkt = pkt_block_change(upd.pos, upd.new_state);
            broadcast_dim(players, upd.dimension, &pkt);
            if upd.click_sound {
                broadcast_sound_near(
                    players,
                    upd.dimension,
                    "random.click",
                    f64::from(upd.pos.x) + 0.5,
                    f64::from(upd.pos.y) + 0.5,
                    f64::from(upd.pos.z) + 0.5,
                    0.3,
                    0.5,
                );
            }
            redstone_positions.push((upd.dimension, upd.pos));
        }
    }
    // Preserve any newly scheduled updates added while executing `ready` (e.g. falling column cascades).
    remaining.extend(world.scheduled_updates.drain(..));
    world.scheduled_updates = remaining;
    for (rdim, rpos) in redstone_positions {
        propagate_redstone_in_dim(rdim, rpos, world, players, next_entity_id);
    }
}

/// State-aware solid check using immutable loaded chunk lookup (used by `ServerBoatWorld`).
#[inline]
fn is_solid_loaded_block(world: &ServerWorld, dimension: i32, x: i32, y: i32, z: i32) -> bool {
    let state = get_loaded_block_in_dim(world, dimension, x, y, z);
    let block_id = state >> 4;
    if !is_projectile_blocking(block_id) {
        return false;
    }
    let meta = state & 0x0F;
    match block_id {
        64 | 71 | 193..=197 => {
            let lower_meta = if (meta & 0x08) != 0 {
                get_loaded_block_in_dim(world, dimension, x, y - 1, z) & 0x0F
            } else {
                meta
            };
            (lower_meta & 0x04) == 0
        }
        96 | 107 | 167 | 183..=187 => (meta & 0x04) == 0,
        _ => true,
    }
}

struct ServerBoatWorld<'a> {
    world: &'a ServerWorld,
    dimension: i32,
}

impl BoatWorld for ServerBoatWorld<'_> {
    fn is_aabb_in_water(&self, bb: VehicleAabb) -> bool {
        let min_x = floor_double(bb.min_x);
        let max_x = floor_double(bb.max_x);
        let min_y = floor_double(bb.min_y);
        let max_y = floor_double(bb.max_y);
        let min_z = floor_double(bb.min_z);
        let max_z = floor_double(bb.max_z);
        for bx in min_x..=max_x {
            for by in min_y..=max_y {
                for bz in min_z..=max_z {
                    let block_id = get_loaded_block_in_dim(self.world, self.dimension, bx, by, bz) >> 4;
                    if (block_id == 8 || block_id == 9) && VehicleAabb::unit_block(bx, by, bz).intersects(&bb)
                    {
                        return true;
                    }
                }
            }
        }
        false
    }

    fn collect_block_aabbs(&self, query: VehicleAabb, out: &mut Vec<VehicleAabb>) {
        let min_x = floor_double(query.min_x);
        let max_x = floor_double(query.max_x);
        let min_y = floor_double(query.min_y);
        let max_y = floor_double(query.max_y);
        let min_z = floor_double(query.min_z);
        let max_z = floor_double(query.max_z);
        for bx in min_x..=max_x {
            for by in min_y..=max_y {
                for bz in min_z..=max_z {
                    if is_solid_loaded_block(self.world, self.dimension, bx, by, bz) {
                        let unit = VehicleAabb::unit_block(bx, by, bz);
                        if unit.intersects(&query) {
                            out.push(unit);
                        }
                    }
                }
            }
        }
    }

    fn is_fragile_boat_obstacle(&self, x: i32, y: i32, z: i32) -> bool {
        let block_id = get_loaded_block_in_dim(self.world, self.dimension, x, y, z) >> 4;
        valkyria_world::is_fragile_boat_obstacle_id(block_id)
    }
}

/// Spawn a Boat (`S0E type=1`) or Minecart (`S0E type=10`, data `0`=Rideable, `1`=Chest, `2`=Furnace, `3`=TNT, `5`=Hopper).
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_server_vehicle(
    kind: VehicleKind,
    dimension: i32,
    x: f64,
    y: f64,
    z: f64,
    yaw: f32,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> i32 {
    let entity_id = *next_entity_id;
    *next_entity_id += 1;
    let (obj_type, obj_data, inv_len) = match kind {
        VehicleKind::Boat => (1u8, 0i32, 0usize),
        VehicleKind::Minecart => (10u8, 0i32, 0usize),
        VehicleKind::ChestMinecart => (10u8, 1i32, 27usize),
        VehicleKind::FurnaceMinecart => (10u8, 2i32, 0usize),
        VehicleKind::TntMinecart => (10u8, 3i32, 0usize),
        VehicleKind::HopperMinecart => (10u8, 5i32, 5usize),
        VehicleKind::CommandBlockMinecart => (10u8, 6i32, 0usize),
    };
    broadcast_dim(
        players,
        dimension,
        &pkt_spawn_object(entity_id, obj_type, x, y, z, 0.0, yaw, obj_data, 0.0, 0.0, 0.0),
    );
    world.vehicle_extra.insert(
        entity_id,
        VehicleExtraState {
            speed_multiplier: BOAT_MIN_SPEED_MULTIPLIER,
            shaking_dir: 1,
            command_block_track_output: true,
            ..Default::default()
        },
    );
    world.vehicles.push(ServerVehicle {
        entity_id: entity_id,
        kind,
        dimension: dimension,
        x,
        y,
        z,
        vx: 0.0,
        vy: 0.0,
        vz: 0.0,
        yaw,
        rider_conn_id: None,
        rider_mob_id: None,
        inventory: vec![None; inv_len],
        fuel_ticks: 0,
        tnt_fuse: -1,
        fall_distance: 0.0,
        hopper_cooldown: 0,
    });
    entity_id
}

/// Exact vanilla 1.8.9 `EntityLivingBase.dismountEntity(Entity)` (`EntityLivingBase.java:1058-1088`):
/// detaches `conn_id` from `vid` (`S1B(eid, -1)`), scans the surrounding `3x2` grid for a safe
/// unobstructed solid-top (or water fallback) exit, updates player position, and sends `S08`.
pub(crate) fn dismount_player_from_entity(
    conn_id: u64,
    vid: i32,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    dismount_player_at(conn_id, vid, world, players, None);
}

// During tick_vehicles the current cart is held outside world.vehicles.
// Its actual post-movement position still provides the fallback exit.
fn dismount_player_at(
    conn_id: u64,
    vid: i32,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    mut mount_pos: Option<(f64, f64, f64, f64)>,
) {
    let Some((peid, pdim, px, py, pz, pyaw, ppitch)) = players
        .get(&conn_id)
        .map(|p| (p.entity_id, p.dimension, p.x, p.y, p.z, p.yaw, p.pitch))
    else {
        return;
    };
    if let Some(v) = world.vehicles.iter_mut().find(|v| v.entity_id == vid) {
        v.rider_conn_id = None;
        let h = match v.kind {
            VehicleKind::Boat => 0.6,
            _ => 0.7,
        };
        mount_pos = Some((v.x, v.y, v.z, h));
    }
    if let Some(ex) = world.vehicle_extra.get_mut(&vid) {
        ex.steer_forward = 0.0;
        ex.steer_strafe = 0.0;
    }
    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == vid) {
        m.rider_conn_id = None;
        let h = if m.mob_type == 100 { 1.6 } else { 0.9 };
        mount_pos = Some((m.x, m.y, m.z, h));
    }
    let (mut dest_x, mut dest_y, mut dest_z) = mount_pos
        .map(|(mx, my, mz, mh)| (mx, my + mh, mz))
        .unwrap_or((px, py + 0.7, pz));
    let mut found_immediate = false;
    'outer: for dx in -1..=1i32 {
        for dz in -1..1i32 {
            if dx == 0 && dz == 0 {
                continue;
            }
            let cx = (px + f64::from(dx)) as i32;
            let cy = py as i32;
            let cz = (pz + f64::from(dz)) as i32;
            let cand_feet = BlockPos::new(cx, cy + 1, cz);
            let cand_head = BlockPos::new(cx, cy + 2, cz);
            if !(0..255).contains(&cand_feet.y) {
                continue;
            }
            let room_clear = !valkyria_world::interactions::is_material_solid(
                world.get_block_in_dim(pdim, cand_feet),
            ) && !valkyria_world::interactions::is_material_solid(
                world.get_block_in_dim(pdim, cand_head),
            );
            if !room_clear {
                continue;
            }
            let at_y = world.get_block_in_dim(pdim, BlockPos::new(cx, cy, cz));
            if is_solid_top_surface(at_y) {
                dest_x = px + f64::from(dx);
                dest_y = py + 1.0;
                dest_z = pz + f64::from(dz);
                found_immediate = true;
                break 'outer;
            }
            if cy > 0 {
                let below_y = world.get_block_in_dim(pdim, BlockPos::new(cx, cy - 1, cz));
                let below_id = below_y >> 4;
                if is_solid_top_surface(below_y) || below_id == 8 || below_id == 9 {
                    dest_x = px + f64::from(dx);
                    dest_y = py + 1.0;
                    dest_z = pz + f64::from(dz);
                }
            }
        }
    }
    let _ = found_immediate;
    if let Some(p) = players.get_mut(&conn_id) {
        p.riding_entity_id = None;
        p.x = dest_x;
        p.y = dest_y;
        p.z = dest_z;
        p.send(pkt_player_pos_look(dest_x, dest_y, dest_z, pyaw, ppitch, 0));
    }
    broadcast_dim(players, pdim, &pkt_entity_attach(peid, -1, false));
}

/// Handle `C0CPacketInput` (`0x0C SteerVehicle`): unmount (`flags & 2`), record Boat/Minecart steering
/// input in `world.vehicle_extra` (NO off-rail Minecart-as-a-car!), or steer a saddled Horse.
pub(crate) fn handle_steer_vehicle(
    conn_id: u64,
    sideways: f32,
    forward: f32,
    flags: u8,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    let Some((_peid, _pdim, riding_opt, pyaw)) = players
        .get(&conn_id)
        .map(|p| (p.entity_id, p.dimension, p.riding_entity_id, p.yaw))
    else {
        return;
    };
    let Some(vid) = riding_opt else {
        return;
    };
    let unmount = (flags & 0x02) != 0;
    if unmount {
        dismount_player_from_entity(conn_id, vid, world, players);
        return;
    }

    // For Boat / Minecart: record rider steering input cleanly in `world.vehicle_extra` so
    // `tick_vehicles` drives BoatPhysicsState / MinecartPhysicsState with exact 1.8.9 physics!
    if world.vehicles.iter().any(|v| v.entity_id == vid) {
        let extra = world.vehicle_extra.entry(vid).or_default();
        extra.steer_forward = forward.clamp(-1.0, 1.0);
        extra.steer_strafe = sideways.clamp(-1.0, 1.0);
        return;
    }

    // For ridden saddled Horse (mob_type == 100): steer along rider yaw/forward/strafe (`EntityHorse.moveEntityWithHeading`).
    if let Some(m) = world
        .mobs
        .iter_mut()
        .find(|m| m.entity_id == vid && m.mob_type == 100)
    {
        let has_saddle = m.saddled
            || world
                .horse_inventories
                .get(&vid)
                .and_then(|inv| inv.first())
                .and_then(|s| s.as_ref())
                .is_some_and(|s| s.item_id == 329);
        if has_saddle {
            let old_yaw = m.yaw;
            let strafe = f64::from(sideways.clamp(-1.0, 1.0)) * 0.5;
            let mut fwd = f64::from(forward.clamp(-1.0, 1.0));
            if fwd <= 0.0 {
                fwd *= 0.25;
            }
            m.yaw = pyaw;
            m.head_yaw = pyaw;
            let rad = f64::from(pyaw).to_radians();
            let sin_y = rad.sin();
            let cos_y = rad.cos();
            let horse_speed = world.mob_extra.get(&vid)
                .and_then(|ex| ex.horse_attributes.as_deref())
                .map_or(f64::from(0.225f32), |stats| stats.movement_speed);
            let dir_x = strafe * cos_y - fwd * sin_y;
            let dir_z = fwd * cos_y + strafe * sin_y;
            let mag = (dir_x * dir_x + dir_z * dir_z).sqrt();
            if mag > 1.0e-4 {
                let scale = horse_speed / mag.max(1.0);
                m.vx = dir_x * scale;
                m.vz = dir_z * scale;
            }
            if (m.yaw - old_yaw).abs() > 0.5 {
                let (heid, hx, hy, hz, hyaw, hpitch, hhead, hog, hdim) = (
                    m.entity_id,
                    m.x,
                    m.y,
                    m.z,
                    m.yaw,
                    m.pitch,
                    m.head_yaw,
                    m.on_ground,
                    m.dimension,
                );
                broadcast_dim(
                    players,
                    hdim,
                    &pkt_entity_teleport(heid, hx, hy, hz, hyaw, hpitch, hog),
                );
                broadcast_dim(players, hdim, &pkt_entity_head_look(heid, hhead));
            }
        }
    }
}

/// Exact vanilla 1.8.9 `EntityMinecart.applyEntityCollision(EntityMinecart)` (`EntityMinecart.java:655-734`):
/// resolves minecart-to-minecart pushing, Furnace Minecart `0.95` vs `0.2` transfer, and stacked-minecart
/// booster momentum along aligned tracks (`|dot(dir, receiver_yaw_vec)| >= 0.8`).
fn apply_minecart_entity_collision(receiver: &mut ServerVehicle, collider: &mut ServerVehicle) {
    let dx = collider.x - receiver.x;
    let dz = collider.z - receiver.z;
    let mut dist_sq = dx * dx + dz * dz;
    if dist_sq < 9.999999747378752e-5 {
        return;
    }
    dist_sq = dist_sq.sqrt();
    let nx = dx / dist_sq;
    let nz = dz / dist_sq;
    let inv = (1.0 / dist_sq).min(1.0);
    let push_x = nx * inv * 0.10000000149011612 * 0.5;
    let push_z = nz * inv * 0.10000000149011612 * 0.5;

    let yaw_rad = f64::from(receiver.yaw) * std::f64::consts::PI / 180.0;
    let yaw_x = yaw_rad.cos();
    let yaw_z = yaw_rad.sin();
    let dot = (nx * yaw_x + nz * yaw_z).abs();
    if dot < 0.800000011920929 {
        return;
    }

    let sum_x = collider.vx + receiver.vx;
    let sum_z = collider.vz + receiver.vz;
    if collider.kind == VehicleKind::FurnaceMinecart && receiver.kind != VehicleKind::FurnaceMinecart
    {
        receiver.vx = receiver.vx * 0.20000000298023224 + (collider.vx - push_x);
        receiver.vz = receiver.vz * 0.20000000298023224 + (collider.vz - push_z);
        collider.vx *= 0.949999988079071;
        collider.vz *= 0.949999988079071;
    } else if collider.kind != VehicleKind::FurnaceMinecart
        && receiver.kind == VehicleKind::FurnaceMinecart
    {
        collider.vx = collider.vx * 0.20000000298023224 + (receiver.vx + push_x);
        collider.vz = collider.vz * 0.20000000298023224 + (receiver.vz + push_z);
        receiver.vx *= 0.949999988079071;
        receiver.vz *= 0.949999988079071;
    } else {
        let avg_x = sum_x * 0.5;
        let avg_z = sum_z * 0.5;
        receiver.vx = receiver.vx * 0.20000000298023224 + (avg_x - push_x);
        receiver.vz = receiver.vz * 0.20000000298023224 + (avg_z - push_z);
        collider.vx = collider.vx * 0.20000000298023224 + (avg_x + push_x);
        collider.vz = collider.vz * 0.20000000298023224 + (avg_z + push_z);
    }
}

/// Simulate all mounted & free Vehicles (`Boat` & all 5 `Minecart` variants) plus
/// Powered (`27`), Detector (`28`), and Activator (`157`) rails at 20 TPS using exact
/// `BoatPhysicsState` (`EntityBoat.java:131-363`) and `MinecartPhysicsState` (`EntityMinecart.java:244-562`).
pub(crate) fn tick_vehicles(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let mut vehicles = VecDeque::from(std::mem::take(&mut world.vehicles));
    let mut survivors = Vec::with_capacity(vehicles.len());
    let mut pending_explosions: Vec<(i32, f64, f64, f64, f32)> = Vec::new();
    let mut occupied_detector_rails: HashSet<(i8, BlockPos)> = HashSet::new();
    let mut seated_mobs: HashSet<i32> = vehicles.iter().filter_map(|v| v.rider_mob_id).collect();

    while let Some(mut v) = vehicles.pop_front() {
        let prev_x = v.x;
        let prev_y = v.y;
        let prev_z = v.z;
        let prev_yaw = v.yaw;
        let prev_vx = v.vx;
        let prev_vz = v.vz;

        // Vanilla `EntityMinecart.onUpdate` / `EntityBoat.onUpdate` (`EntityMinecart.java:178-184`, `EntityBoat.java:120-126`):
        // decay `shaking_power` (`-1/tick`) & `damage_taken` (`-1.0/tick`) and broadcast DW 17/18/19!
        let wobble_update = if let Some(ex) = world.vehicle_extra.get_mut(&v.entity_id) {
            let mut changed = false;
            if ex.shaking_power > 0 {
                ex.shaking_power -= 1;
                changed = true;
            }
            if ex.damage_taken > 0.0 {
                ex.damage_taken = (ex.damage_taken - 1.0).max(0.0);
                changed = true;
            }
            changed.then_some((ex.shaking_power, ex.shaking_dir, ex.damage_taken))
        } else {
            None
        };
        if let Some((sh_pow, sh_dir, dmg_taken)) = wobble_update {
            broadcast_dim(
                players,
                v.dimension,
                &pkt_entity_metadata_vehicle_wobble(v.entity_id, sh_pow, sh_dir, dmg_taken),
            );
        }

        // Pre-ensure 3x3 chunks around the vehicle are loaded so read-only physics queries work seamlessly.
        let vcx = floor_double(v.x).div_euclid(16);
        let vcz = floor_double(v.z).div_euclid(16);
        for dcx in -1..=1 {
            for dcz in -1..=1 {
                let _ = world.get_or_generate_chunk_in_dim(v.dimension, vcx + dcx, vcz + dcz);
            }
        }

        if v.kind == VehicleKind::Boat {
            // Void kill at y < -64.0
            if v.y < MINECART_VOID_KILL_Y {
                if let Some(rcid) = v.rider_conn_id.take()
                    && let Some(rp) = players.get_mut(&rcid)
                {
                    rp.riding_entity_id = None;
                    let reid = rp.entity_id;
                    broadcast_dim(players, v.dimension, &pkt_entity_attach(reid, -1, false));
                }
                world.vehicle_extra.remove(&v.entity_id);
                broadcast_dim(players, v.dimension, &pkt_destroy_entities(&[v.entity_id]));
                continue;
            }

            // Break lily pads (111) and snow layers (78) on boat contact (`EntityBoat.java:286-302`).
            for corner in 0..4 {
                let bx = floor_double(v.x + ((corner % 2) as f64 - 0.5) * 0.8);
                let bz = floor_double(v.z + ((corner / 2) as f64 - 0.5) * 0.8);
                for dy_off in 0..2 {
                    let by = floor_double(v.y) + dy_off;
                    let block_pos = BlockPos::new(bx, by, bz);
                    let block_id = world.get_block_in_dim(v.dimension, block_pos) >> 4;
                    if block_id == 78 {
                        world.set_block_in_dim(v.dimension, block_pos, block_states::AIR);
                        broadcast_dim(players, v.dimension, &pkt_block_change(block_pos, block_states::AIR));
                    } else if block_id == 111 {
                        world.set_block_in_dim(v.dimension, block_pos, block_states::AIR);
                        broadcast_dim(players, v.dimension, &pkt_block_change(block_pos, block_states::AIR));
                        broadcast_effect_near(players, v.dimension, 2001, block_pos, 111);
                        if world.gamerules.do_tile_drops {
                            spawn_dropped_item_at_in_dim(
                                v.dimension,
                                f64::from(bx) + 0.5,
                                f64::from(by) + 0.5,
                                f64::from(bz) + 0.5,
                                ItemStack::new(111, 1, 0),
                                ITEM_DEFAULT_PICKUP_DELAY as u16,
                                world,
                                players,
                                next_entity_id,
                            );
                        }
                    }
                }
            }

            let (steer_fwd, steer_strafe, saved_mult, grounded) = {
                let ex = world.vehicle_extra.entry(v.entity_id).or_default();
                let sm = if ex.speed_multiplier < BOAT_MIN_SPEED_MULTIPLIER {
                    BOAT_MIN_SPEED_MULTIPLIER
                } else {
                    ex.speed_multiplier.min(BOAT_MAX_SPEED_MULTIPLIER)
                };
                (ex.steer_forward, ex.steer_strafe, sm, ex.on_ground)
            };

            let rider_input = v.rider_conn_id.and_then(|rcid| {
                players.get(&rcid).map(|rp| BoatRiderInput {
                    yaw: rp.yaw,
                    move_strafing: steer_strafe,
                    move_forward: steer_fwd,
                })
            });

            let mut boat = BoatPhysicsState::new(v.x, v.y, v.z);
            // Server always runs full EntityBoat physics (never client empty-interpolation).
            boat.set_is_boat_empty(false);
            boat.motion_x = v.vx;
            boat.motion_y = v.vy;
            boat.motion_z = v.vz;
            boat.yaw = v.yaw;
            boat.prev_yaw = v.yaw;
            boat.speed_multiplier = saved_mult;
            // Ground contact is the previous tick's vertical collision, not
            // any block touched by a horizontal edge beside the shore.
            boat.on_ground = grounded;

            {
                let boat_world = ServerBoatWorld {
                    world: &*world,
                    dimension: v.dimension,
                };
                boat.tick(rider_input, &boat_world);
            }

            let mut boat_broken = boat.would_crash_on_impact;
            if boat.last_submersion > 0.0 {
                v.fall_distance = 0.0;
            } else if boat.on_ground {
                if v.fall_distance > 3.0 {
                    boat_broken = true;
                }
                v.fall_distance = 0.0;
            } else if boat.pos_y < prev_y {
                v.fall_distance += prev_y - boat.pos_y;
            }

            if boat_broken {
                if let Some(rcid) = v.rider_conn_id.take()
                    && let Some(rp) = players.get_mut(&rcid)
                {
                    rp.riding_entity_id = None;
                    let reid = rp.entity_id;
                    broadcast_dim(players, v.dimension, &pkt_entity_attach(reid, -1, false));
                }
                world.vehicle_extra.remove(&v.entity_id);
                broadcast_dim(players, v.dimension, &pkt_destroy_entities(&[v.entity_id]));
                // Vanilla `EntityBoat` crash drops (`EntityBoat.java:317, 403`): 3 Oak Planks + 2 Sticks if `doEntityDrops`!
                if world.gamerules.do_entity_drops {
                    for _ in 0..3 {
                        spawn_dropped_item_at_in_dim(
                            v.dimension,
                            boat.pos_x,
                            boat.pos_y,
                            boat.pos_z,
                            ItemStack::new(5, 1, 0),
                            ITEM_DEFAULT_PICKUP_DELAY as u16,
                            world,
                            players,
                            next_entity_id,
                        );
                    }
                    for _ in 0..2 {
                        spawn_dropped_item_at_in_dim(
                            v.dimension,
                            boat.pos_x,
                            boat.pos_y,
                            boat.pos_z,
                            ItemStack::new(280, 1, 0),
                            ITEM_DEFAULT_PICKUP_DELAY as u16,
                            world,
                            players,
                            next_entity_id,
                        );
                    }
                }
                continue;
            }

            v.x = boat.pos_x;
            v.y = boat.pos_y;
            v.z = boat.pos_z;
            v.vx = boat.motion_x;
            v.vy = boat.motion_y;
            v.vz = boat.motion_z;
            v.yaw = boat.yaw;
            if let Some(ex) = world.vehicle_extra.get_mut(&v.entity_id) {
                ex.speed_multiplier = boat.speed_multiplier;
                ex.on_ground = boat.on_ground;
            }

            if let Some(rcid) = v.rider_conn_id
                && let Some(p) = players.get_mut(&rcid)
            {
                let (rx, ry, rz) = boat.rider_position(0.0);
                p.x = rx;
                p.y = ry;
                p.z = rz;
                p.fall_distance = 0.0;
                let new_chunk = ChunkPos::new((rx.floor() as i32) >> 4, (rz.floor() as i32) >> 4);
                if new_chunk != p.last_chunk {
                    p.last_chunk = new_chunk;
                    let unloads = p.enqueue_chunks_around(new_chunk);
                    for (cx, cz) in unloads {
                        p.send(pkt_chunk_unload(cx, cz));
                    }
                    let pdim = p.dimension;
                    send_pending_chunk_batch(p, world, pdim, 8, false, false);
                }
            }

            if (v.x - prev_x).abs() > 1.0e-4
                || (v.y - prev_y).abs() > 1.0e-4
                || (v.z - prev_z).abs() > 1.0e-4
                || (v.yaw - prev_yaw).abs() > 0.5
            {
                broadcast_dim(
                    players,
                    v.dimension,
                    &pkt_entity_teleport(
                        v.entity_id,
                        v.x,
                        v.y,
                        v.z,
                        v.yaw,
                        boat.pitch,
                        boat.on_ground,
                    ),
                );
            }
            survivors.push(v);
            continue;
        }

        // ====================================================================
        // Minecart Variants (`EntityMinecart.java:244-562`) via MinecartPhysicsState
        // ====================================================================
        let is_furnace = v.kind == VehicleKind::FurnaceMinecart;

        let (push_x, push_z, steer_forward, grounded) = {
            let ex = world.vehicle_extra.entry(v.entity_id).or_default();
            (ex.push_x, ex.push_z, ex.steer_forward, ex.on_ground)
        };

        // Validate seated mob rider is still alive in this dimension.
        if let Some(meid) = v.rider_mob_id {
            let still_alive = world.mobs.iter().any(|m| {
                m.entity_id == meid
                    && m.dimension == v.dimension
                    && m.hp > 0.0
                    && !world
                        .mob_extra
                        .get(&meid)
                        .is_some_and(|e| e.death_ticks > 0)
            });
            if !still_alive {
                v.rider_mob_id = None;
                seated_mobs.remove(&meid);
            }
        }

        let (has_rider, rider_yaw) = match v.rider_conn_id.and_then(|cid| players.get(&cid)) {
            Some(rp) => (true, rp.yaw),
            None => (v.rider_mob_id.is_some(), 0.0_f32),
        };

        let mut cart = MinecartPhysicsState::new(v.x, v.y, v.z);
        cart.motion_x = v.vx;
        cart.motion_y = v.vy;
        cart.motion_z = v.vz;
        cart.yaw = v.yaw;
        cart.prev_yaw = v.yaw;
        cart.fall_distance = v.fall_distance as f32;
        cart.on_ground = grounded;

        // Exact vanilla `EntityMinecartContainer.applyDrag()` (`EntityMinecartContainer.java:167-173`):
        // Chest (`27` slots) & Hopper (`5` slots) minecarts use cargo-weighted drag `0.98F + (15 - redstone) * 0.001F`.
        let container_redstone_level = match v.kind {
            VehicleKind::ChestMinecart | VehicleKind::HopperMinecart => {
                let expected_slots = if v.kind == VehicleKind::ChestMinecart { 27usize } else { 5usize };
                let total_slots = v.inventory.len().max(expected_slots);
                let mut filled = 0usize;
                let mut sum = 0.0_f32;
                for item in v.inventory.iter().flatten() {
                    if item.count > 0 {
                        filled += 1;
                        let max_sz = f32::from(max_stack_size(item.item_id).max(1));
                        sum += f32::from(item.count) / max_sz;
                    }
                }
                let level = if filled == 0 || total_slots == 0 {
                    0u8
                } else {
                    let avg = sum / (total_slots as f32);
                    ((avg * 14.0).floor() as u8 + 1).min(15)
                };
                Some(level)
            }
            _ => None,
        };

        let tick_res = {
            let dimension = v.dimension;
            let world_ref: &ServerWorld = &*world;
            cart.tick_on_world_ex(
                |bx, by, bz| {
                    let st = get_loaded_block_in_dim(world_ref, dimension, bx, by, bz);
                    (st >> 4, (st & 0x0F) as u8)
                },
                |bx, by, bz| is_normal_cube(get_loaded_block_in_dim(world_ref, dimension, bx, by, bz)),
                steer_forward,
                rider_yaw,
                has_rider,
                is_furnace,
                push_x,
                push_z,
                container_redstone_level,
            )
        };

        if tick_res.killed_in_void {
            if let Some(rcid) = v.rider_conn_id.take()
                && let Some(rp) = players.get_mut(&rcid)
            {
                rp.riding_entity_id = None;
                let reid = rp.entity_id;
                broadcast_dim(players, v.dimension, &pkt_entity_attach(reid, -1, false));
            }
            if let Some(meid) = v.rider_mob_id.take() {
                seated_mobs.remove(&meid);
                broadcast_dim(players, v.dimension, &pkt_entity_attach(meid, -1, false));
            }
            world.vehicle_extra.remove(&v.entity_id);
            broadcast_dim(players, v.dimension, &pkt_destroy_entities(&[v.entity_id]));
            continue;
        }

        v.x = cart.pos_x;
        v.y = cart.pos_y;
        v.z = cart.pos_z;
        v.vx = cart.motion_x;
        v.vy = cart.motion_y;
        v.vz = cart.motion_z;
        v.yaw = cart.yaw;

        let ex = world.vehicle_extra.entry(v.entity_id).or_default();
        ex.on_ground = cart.on_ground;

        // EntityMinecartFurnace.onUpdate calls the base movement before
        // consuming fuel, so the very last tick still contributes thrust.
        if is_furnace {
            v.fuel_ticks = v.fuel_ticks.saturating_sub(1);
            let powered = v.fuel_ticks > 0;
            let push_squared = push_x * push_x + push_z * push_z;
            let speed_squared = v.vx * v.vx + v.vz * v.vz;
            if !powered {
                ex.push_x = 0.0;
                ex.push_z = 0.0;
            } else if tick_res.on_rail && push_squared > 1.0e-4 {
                // A furnace pushes in its configured direction. A change of
                // track can stop the push, but cannot steer it around a corner.
                let length = f64::from(push_squared.sqrt() as f32);
                let mut scale = 1.0 / length;
                if speed_squared > 0.001 {
                    scale *= if push_x * v.vx + push_z * v.vz < 0.0 { 0.0 } else { 5.0 };
                }
                ex.push_x = push_x * scale;
                ex.push_z = push_z * scale;
            }
            if ex.furnace_powered != powered {
                ex.furnace_powered = powered;
                broadcast_dim(players, v.dimension, &pkt_entity_metadata_byte(v.entity_id, 16, powered as u8));
            }
            if powered && v.fuel_ticks.is_multiple_of(8) {
                broadcast_dim(
                    players,
                    v.dimension,
                    &pkt_particles(
                        12, false, v.x as f32, (v.y + 0.8) as f32, v.z as f32,
                        0.05, 0.05, 0.05, 0.02, 1, &[],
                    ),
                );
            }
        }

        // Detector Rail (28): mark occupied for 20-tick scheduled off-check!
        if let Some((dx, dy, dz)) = tick_res.detector_rail_pos {
            occupied_detector_rails.insert((v.dimension as i8, BlockPos::new(dx, dy, dz)));
        }

        // Activator Rail (157): ignite TNT Minecart (`S19 status=10`), eject rider, or persistently toggle Hopper Minecart!
        if let Some(powered) = tick_res.activator_rail_powered {
            match v.kind {
                VehicleKind::HopperMinecart => {
                    world.vehicle_extra.entry(v.entity_id).or_default().hopper_blocked = powered;
                }
                VehicleKind::TntMinecart if powered => {
                    if v.tnt_fuse < 0 {
                        v.tnt_fuse = 80;
                        broadcast_dim(players, v.dimension, &pkt_entity_status(v.entity_id, 10));
                        broadcast_sound_near(
                            players,
                            v.dimension,
                            "game.tnt.primed",
                            v.x,
                            v.y + 0.5,
                            v.z,
                            1.0,
                            1.0,
                        );
                    }
                }
                VehicleKind::Minecart if powered => {
                    if let Some(rcid) = v.rider_conn_id.take() {
                        dismount_player_at(rcid, v.entity_id, world, players, Some((v.x, v.y, v.z, 0.7)));
                    }
                    if let Some(meid) = v.rider_mob_id.take() {
                        seated_mobs.remove(&meid);
                        if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == meid) {
                            m.y += 0.5;
                        }
                        broadcast_dim(players, v.dimension, &pkt_entity_attach(meid, -1, false));
                    }
                }
                VehicleKind::CommandBlockMinecart if powered => {
                    // Exact vanilla `EntityMinecartCommandBlock.onActivatorRailPass` (`EntityMinecartCommandBlock.java:99-104`):
                    // 4-tick cooldown (`ticksExisted - activatorRailCooldown >= 4`), executes command at minecart block pos!
                    let world_age = world.world_age;
                    let can_trigger = {
                        let ex = world.vehicle_extra.entry(v.entity_id).or_default();
                        let ready = ex
                            .activator_rail_last_tick
                            .is_none_or(|last| world_age - last >= 4);
                        if ready {
                            ex.activator_rail_last_tick = Some(world_age);
                        }
                        ready
                    };
                    if can_trigger {
                        let cmd = world
                            .vehicle_extra
                            .get(&v.entity_id)
                            .map(|ex| ex.command_block_command.clone())
                            .unwrap_or_default();
                        let pos = BlockPos::new(
                            floor_double(v.x),
                            floor_double(v.y + 0.5),
                            floor_double(v.z),
                        );
                        world.pending_minecart_commands.push_back((
                            v.entity_id,
                            v.dimension as i8,
                            pos,
                            cmd,
                        ));
                    }
                }
                _ => {}
            }
        }

        // Hopper Minecart: persistent `hopper_blocked`, block-change transferTicker reset (`EntityMinecartHopper.java:108-111`),
        // same-dimension filter, ±0.75 XZ pickup box (`EntityMinecartHopper.java:122`).
        let hopper_blocked = world
            .vehicle_extra
            .get(&v.entity_id)
            .map(|e| e.hopper_blocked)
            .unwrap_or(false);
        if v.kind == VehicleKind::HopperMinecart {
            let cur_block = BlockPos::new(floor_double(v.x), floor_double(v.y), floor_double(v.z));
            let ex = world.vehicle_extra.entry(v.entity_id).or_default();
            if ex.last_hopper_block != Some(cur_block) {
                ex.last_hopper_block = Some(cur_block);
                v.hopper_cooldown = 0;
            }
        }
        if v.kind == VehicleKind::HopperMinecart && !hopper_blocked {
            let mut collected_eids: Vec<i32> = Vec::new();
            let mut updated_meta: Vec<(i32, ItemStack)> = Vec::new();
            let mut remaining_items = Vec::with_capacity(world.dropped_items.len());
            for mut item in world.dropped_items.drain(..) {
                let dx = item.x - v.x;
                let dy = item.y - v.y;
                let dz = item.z - v.z;
                if item.dimension == v.dimension
                    && dx.abs() <= 0.75
                    && dz.abs() <= 0.75
                    && (-0.5..=1.5).contains(&dy)
                {
                    let orig_count = item.stack.count;
                    let mut left = item.stack.clone();
                    for slot in &mut v.inventory {
                        if left.count == 0 {
                            break;
                        }
                        if let Some(existing) = slot.as_mut()
                            && stacks_can_merge(existing, &left)
                        {
                            let max_sz = max_stack_size(existing.item_id).max(1);
                            let space = max_sz.saturating_sub(existing.count);
                            let take = space.min(left.count);
                            existing.count += take;
                            left.count -= take;
                        }
                    }
                    for slot in &mut v.inventory {
                        if left.count == 0 {
                            break;
                        }
                        if slot.is_none() {
                            *slot = Some(left.clone());
                            left.count = 0;
                        }
                    }
                    if left.count == 0 {
                        world.no_despawn_items.remove(&item.entity_id);
                        world.dropped_item_throwers.remove(&item.entity_id);
                        collected_eids.push(item.entity_id);
                        continue;
                    }
                    if left.count != orig_count {
                        updated_meta.push((item.entity_id, left.clone()));
                    }
                    item.stack = left;
                }
                remaining_items.push(item);
            }
            world.dropped_items = remaining_items;
            if !collected_eids.is_empty() {
                broadcast_dim(players, v.dimension, &pkt_destroy_entities(&collected_eids));
            }
            for (ieid, st) in updated_meta {
                broadcast_dim(players, v.dimension, &pkt_entity_metadata_item(ieid, &st));
            }
            if v.hopper_cooldown == 0 {
                let above_pos = BlockPos::new(
                    floor_double(v.x),
                    floor_double(v.y) + 1,
                    floor_double(v.z),
                );
                let candidates = collect_extractable_candidates_in_dim(v.dimension, above_pos, world);
                for (src_pos, src_slot, extracted) in candidates {
                    if try_insert_one_into_minecart(&mut v, &extracted) {
                        consume_one_from_container_slot_in_dim(v.dimension, src_pos, src_slot, world);
                        v.hopper_cooldown = 4;
                        world.mark_chunk_dirty_at(v.dimension as i8, src_pos);
                        update_comparators_around_in_dim(v.dimension, src_pos, world, players);
                        break;
                    }
                }
            } else {
                v.hopper_cooldown -= 1;
            }
        }

        // Fall distance & TNT Minecart speed-scaled explosions (`EntityMinecartTNT.java:78-115`):
        let mut tnt_explode_speed_sq: Option<f64> = None;
        if tick_res.on_rail {
            v.fall_distance = 0.0;
        } else if cart.on_ground {
            if v.kind == VehicleKind::TntMinecart && v.fall_distance >= 3.0 {
                let f = v.fall_distance / 10.0;
                tnt_explode_speed_sq = Some(f * f);
            }
            v.fall_distance = 0.0;
        } else if v.y < prev_y {
            v.fall_distance += prev_y - v.y;
        }

        // TNT Minecart horizontal collision explosion (`speedSq >= 0.01`)
        if v.kind == VehicleKind::TntMinecart && tnt_explode_speed_sq.is_none() && cart.is_collided_horizontally {
            let speed_sq = (prev_vx * prev_vx + prev_vz * prev_vz).max(v.vx * v.vx + v.vz * v.vz);
            if speed_sq >= 0.01 {
                tnt_explode_speed_sq = Some(speed_sq);
            }
        }

        // Exact vanilla `EntityMinecartTNT.onUpdate` (`EntityMinecartTNT.java:40-50`):
        // emit SMOKE_NORMAL (`11`) each tick while fuse > 0 and detonate when fuse reaches 0!
        if v.kind == VehicleKind::TntMinecart && v.tnt_fuse >= 0 && tnt_explode_speed_sq.is_none() {
            if v.tnt_fuse > 0 {
                v.tnt_fuse -= 1;
                broadcast_dim(
                    players,
                    v.dimension,
                    &pkt_particles(
                        11, // SMOKE_NORMAL
                        false,
                        v.x as f32,
                        (v.y + 0.5) as f32,
                        v.z as f32,
                        0.0,
                        0.0,
                        0.0,
                        0.0,
                        1,
                        &[],
                    ),
                );
            }
            if v.tnt_fuse <= 0 {
                tnt_explode_speed_sq = Some(v.vx * v.vx + v.vz * v.vz);
            }
        }

        if let Some(speed_sq) = tnt_explode_speed_sq {
            let speed = speed_sq.sqrt().min(5.0);
            let radius = (4.0 + world.rng.next_double() * 1.5 * speed) as f32;
            world.vehicle_extra.remove(&v.entity_id);
            broadcast_dim(players, v.dimension, &pkt_destroy_entities(&[v.entity_id]));
            pending_explosions.push((v.dimension, v.x, v.y, v.z, radius));
            continue;
        }

        // Vanilla `EntityMinecart.applyEntityCollision` (`EntityMinecart.java:613-621`):
        // auto-seat colliding alive non-player, non-IronGolem (`!= 99`) mob into empty moving Rideable Minecart!
        // Skip auto-seating while passing over a powered Activator Rail so ejected mobs aren't re-seated immediately.
        if v.kind == VehicleKind::Minecart
            && v.rider_conn_id.is_none()
            && v.rider_mob_id.is_none()
            && tick_res.activator_rail_powered != Some(true)
            && (v.vx * v.vx + v.vz * v.vz > 0.01)
        {
            let cart_min_x = v.x - 0.69;
            let cart_max_x = v.x + 0.69;
            let cart_min_y = v.y;
            let cart_max_y = v.y + 0.7;
            let cart_min_z = v.z - 0.69;
            let cart_max_z = v.z + 0.69;
            let found_mob = world.mobs.iter().find_map(|m| {
                if m.dimension != v.dimension
                    || m.hp <= 0.0
                    || matches!(m.mob_type, 63 | 64 | 99)
                    || m.rider_conn_id.is_some()
                    || seated_mobs.contains(&m.entity_id)
                    || world
                        .mob_extra
                        .get(&m.entity_id)
                        .is_some_and(|e| e.death_ticks > 0)
                {
                    return None;
                }
                let slime_sz = world
                    .mob_extra
                    .get(&m.entity_id)
                    .map(|e| e.slime_size.max(1))
                    .unwrap_or(1);
                let (mw, mh) = mob_hitbox_size(m.mob_type, m.is_baby, slime_sz);
                let hw = mw * 0.5;
                let overlaps = (m.x + hw) > cart_min_x
                    && (m.x - hw) < cart_max_x
                    && (m.y + mh) > cart_min_y
                    && m.y < cart_max_y
                    && (m.z + hw) > cart_min_z
                    && (m.z - hw) < cart_max_z;
                overlaps.then_some(m.entity_id)
            });
            if let Some(meid) = found_mob {
                v.rider_mob_id = Some(meid);
                seated_mobs.insert(meid);
                broadcast_dim(players, v.dimension, &pkt_entity_attach(meid, v.entity_id, false));
            }
        }

        // Exact vanilla `EntityMinecart.onUpdate` (`EntityMinecart.java:295-300`) & `applyEntityCollision` (`655-734`):
        // 1. Minecart-vs-Minecart collision & stacked-minecart booster physics (sequential order, matching `loadedEntityList`)
        for other in survivors.iter_mut().chain(vehicles.iter_mut()) {
            if other.kind == VehicleKind::Boat || other.dimension != v.dimension {
                continue;
            }
            let overlaps = (other.x + 0.49) > (v.x - 0.69)
                && (other.x - 0.49) < (v.x + 0.69)
                && (other.y + 0.7) > v.y
                && other.y < (v.y + 0.7)
                && (other.z + 0.49) > (v.z - 0.69)
                && (other.z - 0.49) < (v.z + 0.69);
            if overlaps {
                apply_minecart_entity_collision(other, &mut v);
            }
        }
        // 2. Colliding Players & Mobs push non-mounted Minecarts (`EntityLivingBase.collideWithNearbyEntities` -> `v.applyEntityCollision`)
        for p in players.values() {
            if p.dimension != v.dimension
                || p.is_dead
                || p.gamemode == 3
                || v.rider_conn_id == Some(p.conn_id)
                || p.riding_entity_id == Some(v.entity_id)
            {
                continue;
            }
            let overlaps = (p.x + 0.5) > (v.x - 0.49)
                && (p.x - 0.5) < (v.x + 0.49)
                && (p.y + 1.8) > v.y
                && p.y < (v.y + 0.7)
                && (p.z + 0.5) > (v.z - 0.49)
                && (p.z - 0.5) < (v.z + 0.49);
            if overlaps {
                let dx = p.x - v.x;
                let dz = p.z - v.z;
                let dist_sq = dx * dx + dz * dz;
                if dist_sq >= 9.999999747378752e-5 {
                    let dist = dist_sq.sqrt();
                    let inv = (1.0 / dist).min(1.0);
                    let push_x = (dx / dist) * inv * 0.10000000149011612 * 0.5;
                    let push_z = (dz / dist) * inv * 0.10000000149011612 * 0.5;
                    v.vx -= push_x;
                    v.vz -= push_z;
                }
            }
        }
        for m in &mut world.mobs {
            if m.dimension != v.dimension
                || m.hp <= 0.0
                || v.rider_mob_id == Some(m.entity_id)
                || seated_mobs.contains(&m.entity_id)
                || world
                    .mob_extra
                    .get(&m.entity_id)
                    .is_some_and(|e| e.death_ticks > 0)
            {
                continue;
            }
            let slime_sz = world
                .mob_extra
                .get(&m.entity_id)
                .map(|e| e.slime_size.max(1))
                .unwrap_or(1);
            let (mw, mh) = mob_hitbox_size(m.mob_type, m.is_baby, slime_sz);
            let hw = mw * 0.5 + 0.2;
            let overlaps = (m.x + hw) > (v.x - 0.49)
                && (m.x - hw) < (v.x + 0.49)
                && (m.y + mh) > v.y
                && m.y < (v.y + 0.7)
                && (m.z + hw) > (v.z - 0.49)
                && (m.z - hw) < (v.z + 0.49);
            if overlaps {
                let dx = m.x - v.x;
                let dz = m.z - v.z;
                let dist_sq = dx * dx + dz * dz;
                if dist_sq >= 9.999999747378752e-5 {
                    let dist = dist_sq.sqrt();
                    let inv = (1.0 / dist).min(1.0);
                    let push_x = (dx / dist) * inv * 0.10000000149011612 * 0.5;
                    let push_z = (dz / dist) * inv * 0.10000000149011612 * 0.5;
                    v.vx -= push_x;
                    v.vz -= push_z;
                    m.vx += push_x * 0.25;
                    m.vz += push_z * 0.25;
                }
            }
        }

        let moved = (v.x - prev_x).abs() > 1.0e-4
            || (v.y - prev_y).abs() > 1.0e-4
            || (v.z - prev_z).abs() > 1.0e-4
            || (v.yaw - prev_yaw).abs() > 0.5;

        if let Some(meid) = v.rider_mob_id
            && let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == meid)
        {
            m.x = v.x;
            m.y = v.y;
            m.z = v.z;
            m.vx = 0.0;
            m.vy = 0.0;
            m.vz = 0.0;
            m.on_ground = true;
            if moved {
                let (myaw, mpitch) = (m.yaw, m.pitch);
                broadcast_dim(
                    players,
                    v.dimension,
                    &pkt_entity_teleport(meid, v.x, v.y, v.z, myaw, mpitch, true),
                );
            }
        }

        if let Some(rcid) = v.rider_conn_id
            && let Some(p) = players.get_mut(&rcid)
        {
            p.x = v.x;
            p.y = v.y + MINECART_MOUNTED_Y_OFFSET;
            p.z = v.z;
            p.fall_distance = 0.0;
            let new_chunk = ChunkPos::new((v.x.floor() as i32) >> 4, (v.z.floor() as i32) >> 4);
            if new_chunk != p.last_chunk {
                p.last_chunk = new_chunk;
                let unloads = p.enqueue_chunks_around(new_chunk);
                for (cx, cz) in unloads {
                    p.send(pkt_chunk_unload(cx, cz));
                }
                let pdim = p.dimension;
                send_pending_chunk_batch(p, world, pdim, 8, false, false);
            }
        }

        if moved {
            broadcast_dim(
                players,
                v.dimension,
                &pkt_entity_teleport(
                    v.entity_id,
                    v.x,
                    v.y,
                    v.z,
                    v.yaw,
                    cart.pitch,
                    cart.on_ground,
                ),
            );
        }
        survivors.push(v);
    }
    world.vehicles = survivors;

    // Detector Rails (28): power immediately when occupied and schedule a vanilla 20-tick off-check
    // in `world.scheduled_updates`, and notify adjacent comparators!
    for &(rdim_i8, rpos) in &occupied_detector_rails {
        let rdim = i32::from(rdim_i8);
        let st = world.get_block_in_dim(rdim, rpos);
        if (st >> 4) == 28 {
            if (st & 8) == 0 {
                let ns = st | 8;
                world.set_block_in_dim(rdim, rpos, ns);
                broadcast_dim(players, rdim, &pkt_block_change(rpos, ns));
                propagate_redstone_in_dim(rdim, rpos, world, players, next_entity_id);
            }
            update_comparators_around_in_dim(rdim, rpos, world, players);
            let already_scheduled = world.scheduled_updates.iter().any(|u| {
                u.dimension == rdim && u.pos == rpos && u.expected_block_id == 28
            });
            if !already_scheduled {
                world.scheduled_updates.push(ScheduledBlockUpdate {
                    due_tick: world.world_age + 20,
                    priority: 0,
                    dimension: rdim,
                    pos: rpos,
                    expected_block_id: 28,
                    new_state: st & !8,
                    click_sound: false,
                });
            }
        }
    }
    // Also notify comparators around detector rails that a minecart just departed from!
    let prev_detector_rails: Vec<(i8, BlockPos)> = world
        .active_detector_rails
        .difference(&occupied_detector_rails)
        .copied()
        .collect();
    for (rdim_i8, rpos) in prev_detector_rails {
        update_comparators_around_in_dim(i32::from(rdim_i8), rpos, world, players);
    }
    world.active_detector_rails = occupied_detector_rails;

    // Trigger any TNT Minecart explosions
    for (edim, ex, ey, ez, radius) in pending_explosions {
        trigger_explosion_in_dim(edim, ex, ey, ez, radius, true, world, players, next_entity_id);
    }
}
