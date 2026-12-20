use std::collections::{HashMap, HashSet};

use valkyria_core::BlockPos;
use valkyria_nbt::max_stack_size;
use valkyria_world::wave6_mechanics::{detect_tripwire_circuit, weighted_pressure_plate_power};

use crate::*;
/// Returns redstone power emitted directly by a block (`0..=15`).
pub(crate) fn block_emitted_redstone_power(state: u16) -> u8 {
    let block_id = state >> 4;
    let meta = state & 0x0F;
    match block_id {
        28 => if (meta & 8) != 0 { 15 } else { 0 },       // Active Detector Rail
        69 => if (meta & 8) != 0 { 15 } else { 0 },       // Active Lever
        70 | 72 => if (meta & 1) != 0 { 15 } else { 0 },  // Stone/Wood Pressure Plate
        77 | 143 => if (meta & 8) != 0 { 15 } else { 0 }, // Pressed Stone/Wood Button
        76 => 15,                                         // Lit Redstone Torch
        131 => if (meta & 8) != 0 { 15 } else { 0 },      // Powered Tripwire Hook
        147 | 148 => (meta & 0x0F) as u8,                 // Light/Heavy Weighted Pressure Plate
        151 | 178 => (meta & 0x0F) as u8,                 // Daylight Detector (normal/inverted)
        152 => 15,                                        // Redstone Block
        _ => 0,
    }
}

/// Count live entities overlapping `pos` in `dim` (players, mobs, dropped items, vehicles, XP orbs).
pub(crate) fn count_entities_at_block_in_dim(
    dimension: i32,
    pos: BlockPos,
    living_only: bool,
    world: &ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> usize {
    let min_x = f64::from(pos.x);
    let max_x = min_x + 1.0;
    let min_y = f64::from(pos.y) - 0.1;
    let max_y = f64::from(pos.y) + 1.0;
    let min_z = f64::from(pos.z);
    let max_z = min_z + 1.0;
    let overlaps = |x: f64, y: f64, z: f64| -> bool {
        x >= min_x && x <= max_x && y >= min_y && y <= max_y && z >= min_z && z <= max_z
    };

    let mut count = 0usize;
    for p in players.values() {
        if !p.is_dead && p.gamemode != 3 && p.dimension == dimension && overlaps(p.x, p.y, p.z) {
            count += 1;
        }
    }
    for m in &world.mobs {
        if m.dimension == dimension && overlaps(m.x, m.y, m.z) {
            count += 1;
        }
    }
    if !living_only {
        for d in &world.dropped_items {
            if d.dimension == dimension && overlaps(d.x, d.y, d.z) {
                count += 1;
            }
        }
        for v in &world.vehicles {
            if v.dimension == dimension && overlaps(v.x, v.y, v.z) {
                count += 1;
            }
        }
        for orb in &world.xp_orbs {
            if orb.dimension == dimension && overlaps(orb.x, orb.y, orb.z) {
                count += 1;
            }
        }
        // Vanilla `BlockBasePressurePlate` / `BlockTripWire`: arrows/projectiles trigger non-living plates & tripwire!
        for proj in &world.projectiles {
            if proj.dimension == dimension && overlaps(proj.x, proj.y, proj.z) {
                count += 1;
            }
        }
    }
    count
}

/// Evaluate tracked Pressure Plates (`70` Stone, `72` Wood, `147`/`148` Weighted) and Tripwire Hooks (`131`/`132`),
/// propagating redstone on change (K-P1-2).
pub(crate) fn tick_redstone_sensors(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    // 1. Pressure Plates (70 Stone, 72 Wood, 147 Gold, 148 Iron)
    if !world.weighted_plates.is_empty() {
        let plates: Vec<(i8, BlockPos)> = world.weighted_plates.iter().copied().collect();
        for (dim_i8, pos) in plates {
            let dimension = i32::from(dim_i8);
            let block_state = world.get_block_in_dim(dimension, pos);
            let block_id = block_state >> 4;
            if !matches!(block_id, 70 | 72 | 147 | 148) {
                world.weighted_plates.remove(&(dim_i8, pos));
                continue;
            }
            let ns = match block_id {
                70 => {
                    let count = count_entities_at_block_in_dim(dimension, pos, true, world, players);
                    (70 << 4) | u16::from(count > 0)
                }
                72 => {
                    let count = count_entities_at_block_in_dim(dimension, pos, false, world, players);
                    (72 << 4) | u16::from(count > 0)
                }
                _ => {
                    let count = count_entities_at_block_in_dim(dimension, pos, false, world, players);
                    let pwr = weighted_pressure_plate_power(block_id, count);
                    (block_id << 4) | u16::from(pwr & 0x0F)
                }
            };
            if block_state != ns {
                let was_powered = (block_state & 0x0F) > 0;
                let now_powered = (ns & 0x0F) > 0;
                world.set_block_in_dim(dimension, pos, ns);
                broadcast_dim(players, dimension, &pkt_block_change(pos, ns));
                if !was_powered && now_powered {
                    broadcast_sound_near(
                        players,
                        dimension,
                        "random.click",
                        f64::from(pos.x) + 0.5,
                        f64::from(pos.y) + 0.1,
                        f64::from(pos.z) + 0.5,
                        0.3,
                        0.6,
                    );
                } else if was_powered && !now_powered {
                    broadcast_sound_near(
                        players,
                        dimension,
                        "random.click",
                        f64::from(pos.x) + 0.5,
                        f64::from(pos.y) + 0.1,
                        f64::from(pos.z) + 0.5,
                        0.3,
                        0.5,
                    );
                }
                propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
            }
        }
    }

    // 2. Tripwire Hooks (131) & Tripwire circuits (132)
    if !world.tripwire_hooks.is_empty() {
        let hooks: Vec<(i8, BlockPos)> = world.tripwire_hooks.iter().copied().collect();
        let mut handled_hooks: HashSet<(i8, BlockPos)> = HashSet::new();
        for (dim_i8, hook_pos) in hooks {
            if !handled_hooks.insert((dim_i8, hook_pos)) {
                continue;
            }
            let dimension = i32::from(dim_i8);
            let block_state = world.get_block_in_dim(dimension, hook_pos);
            if (block_state >> 4) != 131 {
                world.tripwire_hooks.remove(&(dim_i8, hook_pos));
                continue;
            }
            let meta = (block_state & 0x0F) as u8;
            let facing = meta & 3;
            if let Some(wires) = detect_tripwire_circuit(hook_pos, meta, |p| world.get_block_in_dim(dimension, p)) {
                let (dx, dz) = horiz_offset(facing);
                let dist = (wires.len() as i32) + 1;
                let opp_pos = BlockPos::new(hook_pos.x + dx * dist, hook_pos.y, hook_pos.z + dz * dist);
                handled_hooks.insert((dim_i8, opp_pos));

                let triggered = wires
                    .iter()
                    .any(|&wp| count_entities_at_block_in_dim(dimension, wp, false, world, players) > 0);
                let hook_bits = 4u16 | if triggered { 8 } else { 0 };
                let wire_bits = 4u16 | if triggered { 1 } else { 0 };

                for &wp in &wires {
                    let wst = world.get_block_in_dim(dimension, wp);
                    let wns = (132 << 4) | wire_bits;
                    if wst != wns {
                        world.set_block_in_dim(dimension, wp, wns);
                        broadcast_dim(players, dimension, &pkt_block_change(wp, wns));
                    }
                }

                for hpos in [hook_pos, opp_pos] {
                    let hst = world.get_block_in_dim(dimension, hpos);
                    if (hst >> 4) == 131 {
                        let hns = (131 << 4) | (hst & 3) | hook_bits;
                        if hst != hns {
                            let was_attached = (hst & 4) != 0;
                            let was_powered = (hst & 8) != 0;
                            let now_attached = (hns & 4) != 0;
                            let now_powered = (hns & 8) != 0;
                            world.set_block_in_dim(dimension, hpos, hns);
                            broadcast_dim(players, dimension, &pkt_block_change(hpos, hns));
                            // Vanilla `BlockTripWireHook.java:185-193`
                            let (sx, sy, sz) = (
                                f64::from(hpos.x) + 0.5,
                                f64::from(hpos.y) + 0.1,
                                f64::from(hpos.z) + 0.5,
                            );
                            if now_powered && !was_powered {
                                broadcast_sound_near(players, dimension, "random.click", sx, sy, sz, 0.4, 0.6);
                            } else if !now_powered && was_powered {
                                broadcast_sound_near(players, dimension, "random.click", sx, sy, sz, 0.4, 0.5);
                            } else if now_attached && !was_attached {
                                broadcast_sound_near(players, dimension, "random.click", sx, sy, sz, 0.4, 0.7);
                            } else if !now_attached && was_attached {
                                let pitch = 1.2 / (world.rng.next_float() * 0.2 + 0.9);
                                broadcast_sound_near(players, dimension, "random.bowhit", sx, sy, sz, 0.4, pitch);
                            }
                            propagate_redstone_in_dim(dimension, hpos, world, players, next_entity_id);
                        }
                    }
                }
            } else {
                // Broken circuit: clear attached & powered bits.
                let hns = (131 << 4) | u16::from(facing);
                if block_state != hns {
                    let was_attached = (block_state & 4) != 0;
                    let was_powered = (block_state & 8) != 0;
                    world.set_block_in_dim(dimension, hook_pos, hns);
                    broadcast_dim(players, dimension, &pkt_block_change(hook_pos, hns));
                    let (sx, sy, sz) = (
                        f64::from(hook_pos.x) + 0.5,
                        f64::from(hook_pos.y) + 0.1,
                        f64::from(hook_pos.z) + 0.5,
                    );
                    if was_powered {
                        broadcast_sound_near(players, dimension, "random.click", sx, sy, sz, 0.4, 0.5);
                    } else if was_attached {
                        let pitch = 1.2 / (world.rng.next_float() * 0.2 + 0.9);
                        broadcast_sound_near(players, dimension, "random.bowhit", sx, sy, sz, 0.4, pitch);
                    }
                    propagate_redstone_in_dim(dimension, hook_pos, world, players, next_entity_id);
                }
            }
        }
    }
}

/// Emitted redstone power from `src_pos` directed toward `dst_pos` in `dim` (handles Comparators & directional outputs).
pub(crate) fn block_emitted_power_toward_in_dim(
    dimension: i32,
    src_pos: BlockPos,
    dst_pos: BlockPos,
    world: &mut ServerWorld,
) -> u8 {
    let block_state = world.get_block_in_dim(dimension, src_pos);
    let block_id = block_state >> 4;
    let meta = block_state & 0x0F;
    match block_id {
        149 | 150 => {
            // TileEntityComparator retains the rear signal in compare mode
            // even while a stronger side input disables the output. Legacy
            // powered comparators (150) are also active without bit 8.
            if block_id == 149 && meta & 8 == 0 {
                return 0;
            }
            let (fx, fz) = horiz_offset(((meta + 2) & 3) as u8);
            if src_pos.x + fx == dst_pos.x && src_pos.y == dst_pos.y && src_pos.z + fz == dst_pos.z {
                *world.comparator_outputs.get(&(dimension as i8, src_pos)).unwrap_or(&0)
            } else {
                0
            }
        }
        94 => {
            let (fx, fz) = horiz_offset(((meta + 2) & 3) as u8);
            if src_pos.x + fx == dst_pos.x && src_pos.y == dst_pos.y && src_pos.z + fz == dst_pos.z {
                15
            } else {
                0
            }
        }
        76 => {
            // Redstone torch does NOT power the block it is attached to!
            let attached = redstone_torch_attached_pos(src_pos, meta);
            if attached == dst_pos {
                0
            } else {
                15
            }
        }
        // Trapped Chest (146): weak redstone power equal to clamped viewer count `0..=15` on all 6 sides (`BlockChest.java:383-395`)
        146 => world
            .chest_viewers
            .get(&(dimension as i8, src_pos))
            .copied()
            .unwrap_or(0)
            .min(15),
        _ => block_emitted_redstone_power(block_state),
    }
}

/// Return the block position that a Redstone Torch (`75`/`76`) at `pos` with `meta` is attached to.
#[inline]
pub(crate) fn redstone_torch_attached_pos(pos: BlockPos, meta: u16) -> BlockPos {
    match meta & 7 {
        1 => BlockPos::new(pos.x - 1, pos.y, pos.z),
        2 => BlockPos::new(pos.x + 1, pos.y, pos.z),
        3 => BlockPos::new(pos.x, pos.y, pos.z - 1),
        4 => BlockPos::new(pos.x, pos.y, pos.z + 1),
        _ => BlockPos::new(pos.x, pos.y - 1, pos.z),
    }
}

/// Return the adjacent chest half if `pos` is part of a vanilla Double Chest (`54` or `146`).
pub(crate) fn container_positions_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
) -> Vec<BlockPos> {
    let block_id = world.get_block_in_dim(dimension, pos) >> 4;
    if block_id != 54 && block_id != 146 {
        return vec![pos];
    }
    for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
        let neighbor_pos = BlockPos::new(pos.x + dx, pos.y, pos.z + dz);
        if (world.get_block_in_dim(dimension, neighbor_pos) >> 4) == block_id {
            // Deterministic order (smaller X/Z first) matching vanilla BlockChest.getLockableContainer
            return if (neighbor_pos.x, neighbor_pos.z) < (pos.x, pos.z) {
                vec![neighbor_pos, pos]
            } else {
                vec![pos, neighbor_pos]
            };
        }
    }
    vec![pos]
}

/// Vanilla 1.8.9 `BlockChest.isBlocked` (`BlockChest.java:402-431`):
/// true if ANY half of the chest (single or double) has a normal solid block OR a sitting Ocelot (`98`) directly above it!
pub(crate) fn is_chest_blocked_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
) -> bool {
    let halves = container_positions_in_dim(dimension, pos, world);
    for hpos in halves {
        if hpos.y + 1 < 256 {
            let above = BlockPos::new(hpos.x, hpos.y + 1, hpos.z);
            if is_solid_support_block(world.get_block_in_dim(dimension, above)) {
                return true;
            }
            let min_x = f64::from(hpos.x);
            let max_x = min_x + 1.0;
            let min_y = f64::from(hpos.y + 1);
            let max_y = min_y + 1.0;
            let min_z = f64::from(hpos.z);
            let max_z = min_z + 1.0;
            let has_sitting_ocelot = world.mobs.iter().any(|m| {
                m.dimension == dimension
                    && m.mob_type == 98
                    && m.sitting
                    && m.hp > 0.0
                    && m.x + 0.3 > min_x
                    && m.x - 0.3 < max_x
                    && m.y + 0.7 > min_y
                    && m.y < max_y
                    && m.z + 0.3 > min_z
                    && m.z - 0.3 < max_z
            });
            if has_sitting_ocelot {
                return true;
            }
        }
    }
    false
}

/// Vanilla 1.8.9 container comparator fullness (`Container.calcRedstoneFromInventory`, `0..=15`)
/// supporting Single/Double Chest (54/146), Furnace (61/62), Hopper (154), Brewing Stand (117),
/// Dispenser/Dropper (23/158), Cauldron (118), Jukebox (84), Cake (92), End Portal Frame (120),
/// Command Block (137), and Detector Rail (28) with CommandBlock/Chest/Hopper Minecarts!
pub(crate) fn compute_container_redstone_level(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> Option<u8> {
    let block_state = world.get_block_in_dim(dimension, pos);
    let block_id = block_state >> 4;
    let meta = block_state & 0x0F;
    let key = (dimension as i8, pos);
    match block_id {
        118 => Some((meta & 3) as u8), // Cauldron: water level 0..=3
        92 => Some(((7 - (meta & 7).min(6)) * 2) as u8), // Cake: 14 full down to 2 for 1 slice
        120 => Some(if (meta & 4) != 0 { 15 } else { 0 }), // End Portal Frame: 15 if eye inserted
        137 => {
            // Command Block (`BlockCommandBlock.java:67-75`): clamped `successCount` (`0..=15`)
            let sc = world
                .command_block_meta
                .get(&key)
                .map(|(cnt, _)| (*cnt).clamp(0, 15) as u8)
                .unwrap_or(0);
            Some(sc)
        }
        28 => {
            // Detector Rail (`BlockRailDetector.java:129-148`): reads CommandBlockMinecart `successCount`
            // or Chest/Hopper Minecart inventory fullness inside `[x+0.2..x+0.8, y..y+0.8, z+0.2..z+0.8]`.
            if (meta & 8) == 0 {
                return Some(0);
            }
            let min_x = f64::from(pos.x) + 0.2;
            let max_x = f64::from(pos.x) + 0.8;
            let min_y = f64::from(pos.y);
            let max_y = f64::from(pos.y) + 0.8;
            let min_z = f64::from(pos.z) + 0.2;
            let max_z = f64::from(pos.z) + 0.8;
            for v in &world.vehicles {
                if v.dimension == dimension
                    && v.kind == VehicleKind::CommandBlockMinecart
                    && v.x + 0.49 > min_x
                    && v.x - 0.49 < max_x
                    && v.y + 0.7 > min_y
                    && v.y < max_y
                    && v.z + 0.49 > min_z
                    && v.z - 0.49 < max_z
                {
                    let sc = world
                        .vehicle_extra
                        .get(&v.entity_id)
                        .map(|ex| ex.command_block_success_count.clamp(0, 15) as u8)
                        .unwrap_or(0);
                    return Some(sc);
                }
            }
            for v in &world.vehicles {
                if v.dimension == dimension
                    && matches!(v.kind, VehicleKind::ChestMinecart | VehicleKind::HopperMinecart)
                    && v.x + 0.49 > min_x
                    && v.x - 0.49 < max_x
                    && v.y + 0.7 > min_y
                    && v.y < max_y
                    && v.z + 0.49 > min_z
                    && v.z - 0.49 < max_z
                {
                    let expected_slots = match v.kind {
                        VehicleKind::ChestMinecart => 27usize,
                        VehicleKind::HopperMinecart => 5usize,
                        _ => 0usize,
                    };
                    let total_slots = v.inventory.len().max(expected_slots);
                    let mut filled = 0usize;
                    let mut sum = 0.0f32;
                    for item in v.inventory.iter().flatten() {
                        if item.count > 0 {
                            filled += 1;
                            let max_sz = f32::from(max_stack_size(item.item_id).max(1));
                            sum += f32::from(item.count) / max_sz;
                        }
                    }
                    return if filled == 0 || total_slots == 0 {
                        Some(0)
                    } else {
                        let avg = sum / (total_slots as f32);
                        Some(((avg * 14.0).floor() as u8 + 1).min(15))
                    };
                }
            }
            Some(0)
        }
        84 => {
            // Jukebox: disc 2256..=2267 -> 1..=12, empty -> 0
            let lvl = world
                .jukeboxes
                .get(&key)
                .map(|&disc| (disc - 2255).clamp(1, 15) as u8)
                .unwrap_or(0);
            Some(lvl)
        }
        54 | 146 => {
            // Vanilla `BlockChest.getLockableContainer` returns `null` when either half is blocked!
            if is_chest_blocked_in_dim(dimension, pos, world) {
                return Some(0);
            }
            let halves = container_positions_in_dim(dimension, pos, world);
            let mut total_slots = 0usize;
            let mut filled = 0usize;
            let mut sum = 0.0f32;
            for hpos in halves {
                let hkey = (dimension as i8, hpos);
                if let Some(inv) = world.tile_inventories.get(&hkey) {
                    total_slots += inv.len().max(27);
                    for item in inv.iter().flatten() {
                        if item.count > 0 {
                            filled += 1;
                            let max_sz = f32::from(max_stack_size(item.item_id).max(1));
                            sum += f32::from(item.count) / max_sz;
                        }
                    }
                } else {
                    total_slots += 27;
                }
            }
            if filled == 0 || total_slots == 0 {
                Some(0)
            } else {
                let avg = sum / (total_slots as f32);
                Some(((avg * 14.0).floor() as u8 + 1).min(15))
            }
        }
        23 | 61 | 62 | 117 | 154 | 158 => {
            let expected_slots = match block_id {
                61 | 62 => 3usize,
                117 => 4usize,
                154 => 5usize,
                _ => 9usize, // Dispenser / Dropper
            };
            let Some(inv) = world.tile_inventories.get(&key) else {
                return Some(0);
            };
            let total_slots = inv.len().max(expected_slots);
            let mut filled = 0usize;
            let mut sum = 0.0f32;
            for item in inv.iter().flatten() {
                if item.count > 0 {
                    filled += 1;
                    let max_sz = f32::from(max_stack_size(item.item_id).max(1));
                    sum += f32::from(item.count) / max_sz;
                }
            }
            if filled == 0 {
                Some(0)
            } else {
                let avg = sum / (total_slots as f32);
                Some(((avg * 14.0).floor() as u8 + 1).min(15))
            }
        }
        _ => None,
    }
}

/// Return the updated block state and the tile's OutputSignal separately.
/// The 1.8.9 comparator writes the powered property on block 149.
pub(crate) fn comparator_state_and_signal(
    dimension: i32,
    pos: BlockPos,
    meta: u16,
    world: &mut ServerWorld,
) -> (u16, u8) {
    let facing = (meta & 3) as u8;
    let subtract = (meta & 4) != 0;
    let (bx, bz) = horiz_offset(facing);
    let back_pos = BlockPos::new(pos.x + bx, pos.y, pos.z + bz);

    // 1. Rear input (`BlockRedstoneComparator.java:163-199`):
    //    direct container overwrites `rear`; through an opaque normal cube, container overwrites `rear` ONLY when `rear < 15`.
    let back_st = world.get_block_in_dim(dimension, back_pos);
    let mut rear = get_redstone_power_in_dim(dimension, back_pos, pos, false, world);
    if let Some(container_lvl) = compute_container_redstone_level(dimension, back_pos, world) {
        rear = container_lvl;
    } else if rear < 15 && is_solid_support_block(back_st) {
        let back2 = BlockPos::new(back_pos.x + bx, back_pos.y, back_pos.z + bz);
        if let Some(container_lvl) = compute_container_redstone_level(dimension, back2, world) {
            rear = container_lvl;
        } else if (world.get_block_in_dim(dimension, back2) >> 4) == 0 {
            // Exact vanilla `BlockRedstoneComparator.findItemFrame` (`BlockRedstoneComparator.java:118-140`):
            // through a solid normal cube into an Air block, if EXACTLY 1 ItemFrame faces `facing`, read `0` or `1..=8`.
            let mut matched_lvl = None;
            let mut match_count = 0usize;
            for frame in &world.item_frames {
                if frame.dimension == dimension
                    && frame.hanging_pos == back2
                    && (frame.facing & 3) == facing
                {
                    match_count += 1;
                    matched_lvl = Some(frame.comparator_output());
                }
            }
            if match_count == 1
                && let Some(lvl) = matched_lvl
            {
                rear = lvl;
            }
        }
    }

    // 2. Side inputs (`BlockRedstoneDiode.java:131-139`, `BlockCompressedPowered.java:10-23`):
    //    only redstone wire (`55`), powered repeaters (`94`), and comparators (`149`/`150`) —
    //    Redstone Block (`152`) only emits weak power (`getStrongPower == 0`) and NEVER powers a comparator side.
    let mut side = 0u8;
    for side_h in [(facing + 1) & 3, (facing + 3) & 3] {
        let (sx, sz) = horiz_offset(side_h);
        let sp = BlockPos::new(pos.x + sx, pos.y, pos.z + sz);
        let sst = world.get_block_in_dim(dimension, sp);
        let sbid = sst >> 4;
        let pwr = if sbid == 55 {
            (sst & 0x0F) as u8
        } else if matches!(sbid, 94 | 149 | 150) {
            block_emitted_power_toward_in_dim(dimension, sp, pos, world)
        } else {
            0
        };
        side = side.max(pwr);
    }

    let stored = if subtract { rear.saturating_sub(side) } else { rear };
    let powered = stored != 0 && rear >= side;
    let state = (149 << 4) | (meta & 7) | if powered { 8 } else { 0 };
    (state, stored)
}

#[cfg(test)]
pub(crate) fn compute_comparator_output(dimension: i32, pos: BlockPos, meta: u16, world: &mut ServerWorld) -> u8 {
    let (state, stored) = comparator_state_and_signal(dimension, pos, meta, world);
    if state & 8 != 0 { stored } else { 0 }
}

/// Sample real chunk `EnumSkyBlock.SKY` nibble (`0..=15`) at `pos` in `dim` (`0` in Nether/End),
/// flushing any pending dirty light chunks first so horizontal flood-filled skylight is exact!
pub(crate) fn sky_light_at_in_dim(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> u8 {
    if dimension != 0 {
        return 0;
    }
    if pos.y < 0 {
        return 0;
    }
    if pos.y >= 256 {
        return 15;
    }
    if !world.dirty_light_chunks.is_empty() {
        world.flush_dirty_light_chunks();
    }
    let chunk_pos = pos.chunk_pos();
    let lx = pos.x.rem_euclid(16) as usize;
    let lz = pos.z.rem_euclid(16) as usize;
    world
        .get_or_generate_chunk_in_dim(dimension, chunk_pos.x, chunk_pos.z)
        .get_sky_light(lx, pos.y as usize, lz)
}

/// Exact vanilla 1.8.9 `BlockDaylightDetector.updatePower` (`BlockDaylightDetector.java:46-63`):
/// uses `world_skylight_subtracted(time_of_day, weather)` AND the `0.2F` celestial angle compression!
pub(crate) fn compute_daylight_power_with_sky(
    time_of_day: i64,
    weather: WeatherKind,
    sky_light: u8,
    inverted: bool,
) -> u8 {
    let t = (time_of_day.rem_euclid(24_000) as f64) / 24_000.0 - 0.25;
    let f = t.rem_euclid(1.0);
    let f1 = 1.0 - ((f * std::f64::consts::PI).cos() + 1.0) * 0.5;
    let mut angle = ((f + (f1 - f) / 3.0) * std::f64::consts::TAU) as f32;
    let target = if angle < std::f32::consts::PI {
        0.0f32
    } else {
        std::f32::consts::TAU
    };
    angle += (target - angle) * 0.2f32;
    let sub = world_skylight_subtracted(time_of_day, weather);
    let raw_sky = i32::from(sky_light) - i32::from(sub);
    let mut pwr = ((raw_sky as f32) * angle.cos()).round() as i32;
    pwr = pwr.clamp(0, 15);
    if inverted {
        (15 - pwr) as u8
    } else {
        pwr as u8
    }
}

/// Vanilla 1.8.9 Daylight Detector power assuming open sky (`sky_light = 15`).
#[allow(dead_code)]
pub(crate) fn compute_daylight_power(time_of_day: i64, weather: WeatherKind, inverted: bool) -> u8 {
    compute_daylight_power_with_sky(time_of_day, weather, 15, inverted)
}

/// Exact position-aware Daylight Detector power (`BlockDaylightDetector.java:46-63`), guarding `dim == 0`.
pub(crate) fn compute_daylight_power_at_in_dim(
    dimension: i32,
    pos: BlockPos,
    inverted: bool,
    world: &mut ServerWorld,
) -> u8 {
    if dimension != 0 {
        return 0;
    }
    let sky = sky_light_at_in_dim(dimension, pos, world);
    compute_daylight_power_with_sky(world.time_of_day, world.weather, sky, inverted)
}

/// Recompute redstone power for all tracked Daylight Detectors (`151`/`178`).
pub(crate) fn tick_daylight_detectors(
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if world.daylight_detectors.is_empty() {
        return;
    }
    let positions: Vec<(i8, BlockPos)> = world.daylight_detectors.iter().copied().collect();
    for (dim_i8, pos) in positions {
        let dimension = i32::from(dim_i8);
        let block_state = world.get_block_in_dim(dimension, pos);
        let block_id = block_state >> 4;
        if block_id != 151 && block_id != 178 {
            world.daylight_detectors.remove(&(dim_i8, pos));
            continue;
        }
        let pwr = compute_daylight_power_at_in_dim(dimension, pos, block_id == 178, world);
        let new_state = (block_id << 4) | u16::from(pwr & 0x0F);
        if block_state != new_state {
            world.set_block_in_dim(dimension, pos, new_state);
            broadcast_dim(players, dimension, &pkt_block_change(pos, new_state));
            propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
        }
    }
}

/// Vanilla 1.8.9 Note Block (`25`) instrument byte & sound name based on block material below
/// (`TileEntityNote.triggerNote`: `Material.rock -> 1`, `Material.sand -> 2`, `Material.glass -> 3`, `Material.wood -> 4`, else `0`).
pub(crate) fn note_block_instrument(below_bid: u16) -> (u8, &'static str) {
    match below_bid {
        // Material.wood -> note.bassattack (instrument 4, BlockNote.java:18)
        5 | 17 | 25 | 47 | 53 | 54 | 58 | 63 | 64 | 68 | 72 | 84 | 85 | 96 | 99 | 100 | 107 | 125
        | 126 | 134..=136 | 146 | 151 | 162..=164 | 176 | 177 | 178 | 183..=197 => {
            (4, "note.bassattack")
        }
        // Material.sand -> note.snare (instrument 2)
        12 | 13 | 88 => (2, "note.snare"),
        // Material.glass -> note.hat (instrument 3)
        20 | 89 | 95 | 102 | 138 | 160 | 169 => (3, "note.hat"),
        // Material.rock -> note.bd (instrument 1; excludes 97 clay & 145 anvil, includes 52/70/120/128/139/173)
        1 | 4 | 7 | 14..=16 | 21 | 23 | 24 | 43..=45 | 48 | 49 | 52 | 56 | 61 | 62 | 67 | 70 | 73
        | 74 | 87 | 98 | 108 | 109 | 112..=114 | 116 | 120 | 121 | 128 | 129 | 130 | 139 | 153
        | 155 | 156 | 158 | 159 | 168 | 172 | 173 | 179..=182 => (1, "note.bd"),
        // Other -> note.harp (instrument 0)
        _ => (0, "note.harp"),
    }
}

/// Play a Note Block (`25`): sends `S24 BlockAction` AND server `S29 SoundEffect` (`BlockNote.java:83-88`,
/// `vol = 3.0`, radius `48.0`, exact pitch `2^((note-12)/12)`).
pub(crate) fn play_note_block(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let above = BlockPos::new(pos.x, pos.y + 1, pos.z);
    if (world.get_block_in_dim(dimension, above) >> 4) != 0 {
        return;
    }
    let note = *world.note_pitches.get(&(dimension as i8, pos)).unwrap_or(&0) % 25;
    let below_block_id = world.get_block_in_dim(dimension, BlockPos::new(pos.x, pos.y - 1, pos.z)) >> 4;
    let (inst_byte, sound_name) = note_block_instrument(below_block_id);
    let pitch = 2.0_f32.powf((f32::from(note) - 12.0) / 12.0);
    broadcast_sound_near(
        players,
        dimension,
        sound_name,
        f64::from(pos.x) + 0.5,
        f64::from(pos.y) + 0.5,
        f64::from(pos.z) + 0.5,
        3.0,
        pitch,
    );
    broadcast_dim(players, dimension, &pkt_block_action(pos, inst_byte, note, 25));
}
