use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_nbt::combat_and_enchants::{
    EnchantmentId, applied_enchantment_level, is_boots, is_chestplate, is_helmet, is_leggings,
    unbreaking_damage_probability,
};
use valkyria_nbt::commands_and_loot::JavaRandom;
use valkyria_nbt::{ItemStack, NbtCompound, max_stack_size};

use crate::*;
/// Insert 1 item from `stack` into container at `(dim, target_pos)` entering via `insert_face`
/// (`1` = Top, `2..=5` = Sides, `0` = Bottom), supporting Double Chests (skipping blocked chests),
/// Furnace side/bottom routing, Brewing Stand side/bottom routing, vanilla single-pass `0..N` insertion,
/// and receiving-Hopper `mayTransfer()` (`<= 1`) 8-tick handoff cooldown!
pub(crate) fn try_insert_one_into_container_side_in_dim(
    dimension: i32,
    target_pos: BlockPos,
    insert_face: u8,
    item: &ItemStack,
    world: &mut ServerWorld,
) -> bool {
    let block_id = world.get_block_in_dim(dimension, target_pos) >> 4;
    if block_id == 54 || block_id == 146 {
        if is_chest_blocked_in_dim(dimension, target_pos, world) {
            return false;
        }
        let halves = container_positions_in_dim(dimension, target_pos, world);
        let max_sz = max_stack_size(item.item_id).max(1);
        // Exact vanilla single-pass `0..N` scan (`TileEntityHopper.insertStack`, `TileEntityHopper.java:401-411`)
        for &hpos in &halves {
            let inventory = world.get_or_init_tile_inventory_in_dim(dimension, hpos, 27);
            for slot in inventory.iter_mut().take(27) {
                match slot {
                    None => {
                        let mut one = item.clone();
                        one.count = 1;
                        *slot = Some(one);
                        return true;
                    }
                    Some(existing) if stacks_can_merge(existing, item) && existing.count < max_sz => {
                        existing.count += 1;
                        return true;
                    }
                    _ => {}
                }
            }
        }
        return false;
    }

    let (size, allowed_slots, slot_max_override): (usize, std::ops::Range<usize>, Option<u8>) =
        match block_id {
            61 | 62 => match insert_face {
                1 => (3, 0..1, None), // Top -> smelt input slot 0
                0 | 2..=5 => {
                    // TileEntityHopper inserts directly into the tile inventory.
                    // SlotFurnaceFuel's one-bucket limit applies only to the GUI.
                    let is_fuel = furnace_fuel_burn_time(item.item_id) > 0;
                    if !is_fuel && item.item_id != 325 {
                        return false;
                    }
                    (3, 1..2, None) // Sides & Bottom -> fuel slot 1
                }
                _ => return false,
            },
            23 | 158 => (9, 0..9, None),
            154 => (5, 0..5, None),
            117 => match insert_face {
                1 => {
                    // Vanilla `TileEntityBrewingStand.isItemValidForSlot(3, stack)`: potion ingredients only!
                    if !is_brewing_ingredient_item(item.item_id, item.damage) {
                        return false;
                    }
                    (4, 3..4, None) // Top -> ingredient slot 3
                }
                0 | 2..=5 => {
                    // Vanilla `TileEntityBrewingStand.getSlotsForFace(DOWN/SIDES)` (`TileEntityBrewingStand.java:273`)!
                    if item.item_id != 373 && item.item_id != 374 {
                        return false;
                    }
                    // Bottle slots hold at most 1 bottle so brewing never destroys stacked Glass Bottles!
                    (4, 0..3, Some(1)) // Sides & Bottom -> bottle slots 0..=2
                }
                _ => return false,
            },
            _ => return false,
        };
    let inventory = world.get_or_init_tile_inventory_in_dim(dimension, target_pos, size);
    let max_sz = slot_max_override
        .unwrap_or_else(|| max_stack_size(item.item_id).max(1))
        .min(max_stack_size(item.item_id).max(1));
    let mut inserted = false;
    let mut inserted_into_empty_furnace_input = false;
    for idx in allowed_slots {
        match &mut inventory[idx] {
            None => {
                let mut one = item.clone();
                one.count = 1;
                inventory[idx] = Some(one);
                inserted = true;
                if matches!(block_id, 61 | 62) && idx == 0 {
                    inserted_into_empty_furnace_input = true;
                }
                break;
            }
            Some(existing) if stacks_can_merge(existing, item) && existing.count < max_sz => {
                existing.count += 1;
                inserted = true;
                break;
            }
            _ => {}
        }
    }
    if inserted_into_empty_furnace_input
        && let Some(fst) = world.furnaces.get_mut(&(dimension as i8, target_pos))
    {
        // Exact vanilla `TileEntityFurnace.setInventorySlotContents(0, stack)` (`TileEntityFurnace.java:87-91`)!
        fst.cook_time = 0;
    }
    if inserted && block_id == 154 {
        // Exact vanilla `TileEntityHopper.insertStack` (`TileEntityHopper.java:414-418`):
        // if receiving hopper `mayTransfer()` (`transferCooldown <= 1`), set its cooldown to 8!
        let tkey = (dimension as i8, target_pos);
        let cur_cd = world.hopper_cooldowns.get(&tkey).copied().unwrap_or(0);
        if cur_cd <= 1 {
            world.hopper_cooldowns.insert(tkey, 8);
        }
    }
    inserted
}

/// Insert 1 item from `stack` into container at `(dim, target_pos)` (default Top face).
#[allow(dead_code)]
pub(crate) fn try_insert_one_into_container_in_dim(
    dimension: i32,
    target_pos: BlockPos,
    item: &ItemStack,
    world: &mut ServerWorld,
) -> bool {
    try_insert_one_into_container_side_in_dim(dimension, target_pos, 1, item, world)
}

/// Collect ALL extractable `(actual_container_pos, slot_idx, 1-item stack)` candidates from container at
/// `(dim, source_pos)` in vanilla `0..N` order (respecting blocked chests, Double Chests, Furnace slot 2 +
/// slot 1 empty/water bucket `325`/`326`, and Brewing Stand bottle slots `0..=2`).
pub(crate) fn collect_extractable_candidates_in_dim(
    dimension: i32,
    source_pos: BlockPos,
    world: &mut ServerWorld,
) -> Vec<(BlockPos, usize, ItemStack)> {
    let mut out = Vec::new();
    if !(0..256).contains(&source_pos.y) {
        return out;
    }
    let block_id = world.get_block_in_dim(dimension, source_pos) >> 4;
    match block_id {
        54 | 146 => {
            if is_chest_blocked_in_dim(dimension, source_pos, world) {
                return out;
            }
            let halves = container_positions_in_dim(dimension, source_pos, world);
            for hpos in halves {
                let inventory = world.get_or_init_tile_inventory_in_dim(dimension, hpos, 27);
                for (idx, slot) in inventory.iter().enumerate().take(27) {
                    if let Some(st) = slot.as_ref() {
                        let mut one = st.clone();
                        one.count = 1;
                        out.push((hpos, idx, one));
                    }
                }
            }
        }
        61 | 62 => {
            let inventory = world.get_or_init_tile_inventory_in_dim(dimension, source_pos, 3);
            if let Some(st) = inventory[2].as_ref() {
                let mut one = st.clone();
                one.count = 1;
                out.push((source_pos, 2, one));
            }
            // Vanilla `TileEntityFurnace.canExtractItem` (`TileEntityFurnace.java:346`):
            // extract BOTH Empty Bucket (`325`) AND Water Bucket (`326`, from smelting Wet Sponge) from slot 1!
            if let Some(st) = inventory[1].as_ref()
                && matches!(st.item_id, 325 | 326)
            {
                let mut one = st.clone();
                one.count = 1;
                out.push((source_pos, 1, one));
            }
        }
        23 | 158 => {
            let inventory = world.get_or_init_tile_inventory_in_dim(dimension, source_pos, 9);
            for (idx, slot) in inventory.iter().enumerate().take(9) {
                if let Some(st) = slot.as_ref() {
                    let mut one = st.clone();
                    one.count = 1;
                    out.push((source_pos, idx, one));
                }
            }
        }
        154 => {
            let inventory = world.get_or_init_tile_inventory_in_dim(dimension, source_pos, 5);
            for (idx, slot) in inventory.iter().enumerate().take(5) {
                if let Some(st) = slot.as_ref() {
                    let mut one = st.clone();
                    one.count = 1;
                    out.push((source_pos, idx, one));
                }
            }
        }
        117 => {
            let inventory = world.get_or_init_tile_inventory_in_dim(dimension, source_pos, 4);
            for (idx, slot) in inventory.iter().enumerate().take(3) {
                if let Some(st) = slot.as_ref() {
                    let mut one = st.clone();
                    one.count = 1;
                    out.push((source_pos, idx, one));
                }
            }
        }
        _ => {}
    }
    out
}

/// Peek 1 extractable item (and its slot index) from container at `(dim, source_pos)` WITHOUT removing it.
#[allow(dead_code)]
pub(crate) fn peek_extractable_from_container_in_dim(
    dimension: i32,
    source_pos: BlockPos,
    world: &mut ServerWorld,
) -> Option<(usize, ItemStack)> {
    collect_extractable_candidates_in_dim(dimension, source_pos, world)
        .into_iter()
        .next()
        .map(|(_, idx, st)| (idx, st))
}

/// Peek 1 extractable item (its actual container BlockPos, slot index, and 1-item stack) from container at `(dim, source_pos)` WITHOUT removing it.
/// Supports Double Chests, Furnace output (`slot 2`) + empty/water buckets from fuel (`slot 1`), and Brewing Stand bottles (`0..=2`)!
#[allow(dead_code)]
pub(crate) fn peek_extractable_from_container_ex_in_dim(
    dimension: i32,
    source_pos: BlockPos,
    world: &mut ServerWorld,
) -> Option<(BlockPos, usize, ItemStack)> {
    collect_extractable_candidates_in_dim(dimension, source_pos, world)
        .into_iter()
        .next()
}

/// Remove 1 item from `slot_idx` of container at `(dim, source_pos)` AFTER confirming destination accepted it.
pub(crate) fn consume_one_from_container_slot_in_dim(
    dimension: i32,
    source_pos: BlockPos,
    slot_idx: usize,
    world: &mut ServerWorld,
) {
    if let Some(inv) = world.tile_inventories.get_mut(&(dimension as i8, source_pos))
        && let Some(slot) = inv.get_mut(slot_idx)
        && let Some(st) = slot.as_mut()
    {
        if st.count <= 1 {
            *slot = None;
        } else {
            st.count -= 1;
        }
    }
}

/// Find a Chest Minecart or Hopper Minecart overlapping block cell `cell` in `dim`
/// (`TileEntityHopper.func_145893_b` / `getInventoryAtPosition`).
fn find_inventory_minecart_at(world: &ServerWorld, dimension: i32, cell: BlockPos) -> Option<usize> {
    let min_x = f64::from(cell.x);
    let max_x = f64::from(cell.x + 1);
    let min_y = f64::from(cell.y);
    let max_y = f64::from(cell.y + 1);
    let min_z = f64::from(cell.z);
    let max_z = f64::from(cell.z + 1);
    world.vehicles.iter().position(|v| {
        v.dimension == dimension
            && matches!(v.kind, VehicleKind::ChestMinecart | VehicleKind::HopperMinecart)
            && v.x + 0.49 > min_x
            && v.x - 0.49 < max_x
            && v.y + 0.7 > min_y
            && v.y < max_y
            && v.z + 0.49 > min_z
            && v.z - 0.49 < max_z
    })
}

/// Insert 1 item into a Chest/Hopper Minecart's inventory in vanilla single-pass `0..N` order.
pub(crate) fn try_insert_one_into_minecart(vehicle: &mut ServerVehicle, item: &ItemStack) -> bool {
    let expected_slots = match vehicle.kind {
        VehicleKind::ChestMinecart => 27usize,
        VehicleKind::HopperMinecart => 5usize,
        _ => return false,
    };
    if vehicle.inventory.len() < expected_slots {
        vehicle.inventory.resize(expected_slots, None);
    }
    let max_sz = max_stack_size(item.item_id).max(1);
    for slot in vehicle.inventory.iter_mut().take(expected_slots) {
        match slot {
            None => {
                let mut one = item.clone();
                one.count = 1;
                *slot = Some(one);
                return true;
            }
            Some(existing) if stacks_can_merge(existing, item) && existing.count < max_sz => {
                existing.count += 1;
                return true;
            }
            _ => {}
        }
    }
    false
}

/// Tick all Hoppers (`154`) in deterministic sorted coordinate order: every 8 ticks pushes 1 item BEFORE pulling
/// (`TileEntityHopper.java:179-185`), supports Furnace/Brewing side routing, Double Chests, blocked chests,
/// Chest/Hopper Minecarts (`func_145893_b`), multi-item world suction, `meta & 8` lock bit, and comparator updates!
pub(crate) fn tick_hoppers(world: &mut ServerWorld, players: &HashMap<u64, ConnectedPlayer>) {
    if world.hopper_positions.is_empty() {
        return;
    }
    let mut positions: Vec<(i8, BlockPos)> = world.hopper_positions.iter().copied().collect();
    positions.sort_unstable_by_key(|&(d, p)| (d, p.x, p.y, p.z));
    for (dim_i8, pos) in positions {
        let dimension = i32::from(dim_i8);
        let key = (dim_i8, pos);
        let st = world.get_block_in_dim(dimension, pos);
        if (st >> 4) != 154 {
            world.hopper_positions.remove(&key);
            world.hopper_cooldowns.remove(&key);
            continue;
        }
        // Sync redstone lock bit (`meta & 8`: 1 = locked, 0 = enabled)
        let powered = block_is_powered_in_dim(dimension, pos, world);
        let expected_meta = if powered { (st & 7) | 8 } else { st & 7 };
        let expected_st = (154 << 4) | expected_meta;
        if st != expected_st {
            world.set_block_in_dim(dimension, pos, expected_st);
            broadcast_dim(players, dimension, &pkt_block_change(pos, expected_st));
        }

        // Exact vanilla `TileEntityHopper.update`: decrement cooldown BEFORE checking `<= 0` for exact 8-tick period!
        let cd = world.hopper_cooldowns.entry(key).or_insert(0);
        if *cd > 0 {
            *cd -= 1;
        }
        if *cd > 0 {
            continue;
        }
        // Locked by redstone power (vanilla hopper lock)
        if powered {
            continue;
        }

        let mut transferred = false;
        let mut dirty_containers: Vec<BlockPos> = Vec::new();
        let mut dirty_vehicles: Vec<i32> = Vec::new();

        // 1. Push BEFORE pull (`TileEntityHopper.java:179-181`): push 1 item into facing target container (`meta & 7`),
        //    or into a Chest/Hopper Minecart occupying the facing target cell (`TileEntityHopper.func_145893_b`).
        let facing = (st & 7) as u8;
        let (dx, dy, dz, target_insert_face) = match facing {
            0 => (0, -1, 0, 1u8),  // Hopper faces DOWN -> enters target's TOP face (1)
            2 => (0, 0, -1, 3u8),  // Hopper faces NORTH -> enters target's SOUTH face (3)
            3 => (0, 0, 1, 2u8),   // Hopper faces SOUTH -> enters target's NORTH face (2)
            4 => (-1, 0, 0, 5u8),  // Hopper faces WEST -> enters target's EAST face (5)
            5 => (1, 0, 0, 4u8),   // Hopper faces EAST -> enters target's WEST face (4)
            _ => (0, -1, 0, 1u8),
        };
        let target = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        if (0..256).contains(&target.y) {
            let target_block_id = world.get_block_in_dim(dimension, target) >> 4;
            let target_is_block_container =
                matches!(target_block_id, 23 | 54 | 61 | 62 | 117 | 146 | 154 | 158)
                    && (!matches!(target_block_id, 54 | 146)
                        || !is_chest_blocked_in_dim(dimension, target, world));
            let hopper_inv = world.get_or_init_tile_inventory_in_dim(dimension, pos, 5).clone();
            if target_is_block_container {
                for (slot_i, slot_opt) in hopper_inv.iter().enumerate() {
                    if let Some(item) = slot_opt
                        && try_insert_one_into_container_side_in_dim(
                            dimension,
                            target,
                            target_insert_face,
                            item,
                            world,
                        )
                    {
                        let hinv = world.get_or_init_tile_inventory_in_dim(dimension, pos, 5);
                        if let Some(hs) = hinv[slot_i].as_mut() {
                            if hs.count <= 1 {
                                hinv[slot_i] = None;
                            } else {
                                hs.count -= 1;
                            }
                        }
                        transferred = true;
                        dirty_containers.push(pos);
                        dirty_containers.push(target);
                        break;
                    }
                }
            } else if let Some(vidx) = find_inventory_minecart_at(world, dimension, target) {
                for (slot_i, slot_opt) in hopper_inv.iter().enumerate() {
                    if let Some(item) = slot_opt
                        && try_insert_one_into_minecart(&mut world.vehicles[vidx], item)
                    {
                        let veid = world.vehicles[vidx].entity_id;
                        let hinv = world.get_or_init_tile_inventory_in_dim(dimension, pos, 5);
                        if let Some(hs) = hinv[slot_i].as_mut() {
                            if hs.count <= 1 {
                                hinv[slot_i] = None;
                            } else {
                                hs.count -= 1;
                            }
                        }
                        transferred = true;
                        dirty_containers.push(pos);
                        dirty_vehicles.push(veid);
                        break;
                    }
                }
            }
        }

        // 2. Pull from container above (scanning ALL extractable slots, not just slot 0!),
        //    OR pull from a Chest/Hopper Minecart sitting at `(x, y + 1, z)`,
        //    OR suck dropped `EntityItem` stack when NO inventory is above (`y+0.5..<y+2.0`)!
        let above = BlockPos::new(pos.x, pos.y + 1, pos.z);
        if (0..256).contains(&above.y) {
            let above_block_id = world.get_block_in_dim(dimension, above) >> 4;
            let above_is_container = matches!(above_block_id, 23 | 54 | 61 | 62 | 117 | 146 | 154 | 158)
                && (!matches!(above_block_id, 54 | 146)
                    || !is_chest_blocked_in_dim(dimension, above, world));
            if above_is_container {
                let candidates = collect_extractable_candidates_in_dim(dimension, above, world);
                for (src_pos, src_slot, pulled) in candidates {
                    if try_insert_one_into_container_side_in_dim(dimension, pos, 1, &pulled, world) {
                        consume_one_from_container_slot_in_dim(dimension, src_pos, src_slot, world);
                        transferred = true;
                        dirty_containers.push(src_pos);
                        dirty_containers.push(pos);
                        break;
                    }
                }
            } else if let Some(vidx) = find_inventory_minecart_at(world, dimension, above) {
                let veid = world.vehicles[vidx].entity_id;
                let candidates: Vec<(usize, ItemStack)> = world.vehicles[vidx]
                    .inventory
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, slot)| {
                        slot.as_ref().map(|st| {
                            let mut one = st.clone();
                            one.count = 1;
                            (idx, one)
                        })
                    })
                    .collect();
                for (src_slot, pulled) in candidates {
                    if try_insert_one_into_container_side_in_dim(dimension, pos, 1, &pulled, world) {
                        if let Some(slot) = world.vehicles[vidx].inventory.get_mut(src_slot)
                            && let Some(st) = slot.as_mut()
                        {
                            if st.count <= 1 {
                                *slot = None;
                            } else {
                                st.count -= 1;
                            }
                        }
                        transferred = true;
                        dirty_containers.push(pos);
                        dirty_vehicles.push(veid);
                        break;
                    }
                }
            } else {
                // Exact `TileEntityHopper.java:322-326, 355-362, 441-445`:
                // suction AABB is `[pos.x..pos.x+1, pos.y+1..pos.y+2, pos.z..pos.z+1]` intersecting the
                // `EntityItem` 0.25x0.25 AABB; partial-stack suction updates the item & marks dirty WITHOUT
                // breaking or setting the 8-tick transfer cooldown, continuing to scan subsequent items!
                let min_x = f64::from(pos.x);
                let max_x = min_x + 1.0;
                let min_y = f64::from(pos.y) + 1.0;
                let max_y = f64::from(pos.y) + 2.0;
                let min_z = f64::from(pos.z);
                let max_z = min_z + 1.0;
                let matching_indices: Vec<usize> = world
                    .dropped_items
                    .iter()
                    .enumerate()
                    .filter_map(|(i, d)| {
                        (d.dimension == dimension
                            && d.x + 0.125 > min_x
                            && d.x - 0.125 < max_x
                            && d.y + 0.25 > min_y
                            && d.y < max_y
                            && d.z + 0.125 > min_z
                            && d.z - 0.125 < max_z)
                            .then_some(i)
                    })
                    .collect();
                for didx in matching_indices {
                    let total_cnt = world.dropped_items[didx].stack.count;
                    let stack_template = world.dropped_items[didx].stack.clone();
                    let mut sucked = 0u8;
                    for _ in 0..total_cnt {
                        if try_insert_one_into_container_side_in_dim(
                            dimension,
                            pos,
                            1,
                            &stack_template,
                            world,
                        ) {
                            sucked += 1;
                        } else {
                            break;
                        }
                    }
                    if sucked > 0 {
                        dirty_containers.push(pos);
                        if sucked >= world.dropped_items[didx].stack.count {
                            transferred = true;
                            let removed = world.dropped_items.remove(didx);
                            broadcast_dim(players, dimension, &pkt_destroy_entities(&[removed.entity_id]));
                            break;
                        } else {
                            world.dropped_items[didx].stack.count -= sucked;
                            let entity_id = world.dropped_items[didx].entity_id;
                            let updated = world.dropped_items[didx].stack.clone();
                            broadcast_dim(players, dimension, &pkt_entity_metadata_item(entity_id, &updated));
                        }
                    }
                }
            }
        }

        if transferred {
            world.hopper_cooldowns.insert(key, 8);
        }
        if transferred || !dirty_containers.is_empty() {
            world.mark_chunk_dirty_at(dim_i8, pos);
            for &dc in &dirty_containers {
                world.mark_chunk_dirty_at(dim_i8, dc);
                update_comparators_around_in_dim(dimension, dc, world, players);
            }
            for p in players.values() {
                let needs_sync = p.open_window.as_ref().is_some_and(|w| {
                    w.dimension == dim_i8
                        && match &w.kind {
                            OpenContainerKind::TileBlock(block_pos) => dirty_containers.contains(block_pos),
                            OpenContainerKind::Chest(bps) => {
                                bps.iter().any(|block_pos| dirty_containers.contains(block_pos))
                            }
                            OpenContainerKind::Vehicle(veid) => dirty_vehicles.contains(veid),
                            _ => false,
                        }
                });
                if needs_sync && let Some(ref win) = p.open_window {
                    let items = collect_open_window_items(p, world);
                    p.send(pkt_window_items(win.window_id, &items));
                }
            }
        }
    }
}

/// Check vanilla 1.8.9 beacon sky access (`TileEntityBeacon.java:102`: `lightOpacity < 15 || block == bedrock`).
pub(crate) fn beacon_has_sky_access(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> bool {
    for y in (pos.y + 1)..256 {
        let block_id = world.get_block_in_dim(dimension, BlockPos::new(pos.x, y, pos.z)) >> 4;
        if block_light_opacity(block_id) >= 15 && block_id != 7 {
            return false;
        }
    }
    true
}

/// Validate vanilla 1.8.9 Beacon pyramid (`1..=4` levels of Iron 42 / Gold 41 / Diamond 57 / Emerald 133).
pub(crate) fn compute_beacon_pyramid_levels(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> i16 {
    if !beacon_has_sky_access(dimension, pos, world) {
        return 0;
    }
    let mut levels = 0i16;
    for layer in 1..=4i32 {
        let y = pos.y - layer;
        if y < 0 {
            break;
        }
        let mut complete = true;
        'outer: for dx in -layer..=layer {
            for dz in -layer..=layer {
                let block_id = world.get_block_in_dim(dimension, BlockPos::new(pos.x + dx, y, pos.z + dz)) >> 4;
                if !matches!(block_id, 41 | 42 | 57 | 133) {
                    complete = false;
                    break 'outer;
                }
            }
        }
        if complete {
            levels = layer as i16;
        } else {
            break;
        }
    }
    levels
}

/// Grant `achievement.fullBeacon` to players intersecting `AABB(x, y, z, x, y - 4, z).expand(10, 5, 10)`
/// (`TileEntityBeacon.java:158-163`).
pub(crate) fn grant_full_beacon_achievement_near(
    dimension: i32,
    pos: BlockPos,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    let min_x = f64::from(pos.x) - 10.0;
    let max_x = f64::from(pos.x) + 10.0;
    let min_y = f64::from(pos.y - 4) - 5.0;
    let max_y = f64::from(pos.y) + 5.0;
    let min_z = f64::from(pos.z) - 10.0;
    let max_z = f64::from(pos.z) + 10.0;
    for p in players.values_mut() {
        if !p.is_dead
            && p.dimension == dimension
            && p.x + 0.3 > min_x
            && p.x - 0.3 < max_x
            && p.y + 1.8 > min_y
            && p.y < max_y
            && p.z + 0.3 > min_z
            && p.z - 0.3 < max_z
        {
            grant_achievement(p, "achievement.fullBeacon");
        }
    }
}

/// Immediately recompute a Beacon's (`138`) pyramid tier & sky access (`TileEntityBeacon.updateSegmentColors`,
/// `BlockBeacon.onNeighborBlockChange`, `BlockBeacon.java:75-81`), broadcasting `S35` action 3 on tier change.
/// Returns `(prev_levels, new_levels, primary, secondary)`.
pub(crate) fn update_beacon_levels_in_dim(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> (i16, i16, i32, i32) {
    let dim_i8 = dimension as i8;
    let key = (dim_i8, pos);
    if (world.get_block_in_dim(dimension, pos) >> 4) != 138 {
        world.beacons.remove(&key);
        return (0, 0, 0, 0);
    }
    let levels = compute_beacon_pyramid_levels(dimension, pos, world);
    let (prev_levels, primary, secondary) = {
        let st = world.beacons.entry(key).or_default();
        let prev = st.levels;
        st.levels = levels;
        (prev, st.primary, st.secondary)
    };
    if levels != prev_levels {
        world.mark_chunk_dirty_at(dim_i8, pos);
        let mut bnbt = valkyria_nbt::NbtCompound::new();
        bnbt.set_string("id", "Beacon");
        bnbt.set_int("x", pos.x);
        bnbt.set_int("y", pos.y);
        bnbt.set_int("z", pos.z);
        bnbt.set_int("Levels", i32::from(levels));
        bnbt.set_int("Primary", primary);
        bnbt.set_int("Secondary", secondary);
        broadcast_dim(players, dimension, &pkt_update_tile_entity(pos, 3, Some(&bnbt)));
    }
    (prev_levels, levels, primary, secondary)
}

/// Tick all Beacons (`138`) every 80 ticks: validate sky access + pyramid levels `1..=4` and apply primary/secondary `S1D`
/// with exact 180-tick ambient duration (`TileEntityBeacon.java:71`) and vanilla AABB check (`[pos.y - radius, +256)`).
pub(crate) fn tick_beacons(world: &mut ServerWorld, players: &mut HashMap<u64, ConnectedPlayer>) {
    if world.beacons.is_empty() || world.world_age % 80 != 0 {
        return;
    }
    let positions: Vec<(i8, BlockPos)> = world.beacons.keys().copied().collect();
    for (dim_i8, pos) in positions {
        let dimension = i32::from(dim_i8);
        let key = (dim_i8, pos);
        if (world.get_block_in_dim(dimension, pos) >> 4) != 138 {
            world.beacons.remove(&key);
            continue;
        }
        let (prev_levels, levels, primary, secondary) =
            update_beacon_levels_in_dim(dimension, pos, world, players);
        if levels == 4 && prev_levels < 4 {
            grant_full_beacon_achievement_near(dimension, pos, players);
        }
        if levels <= 0 || primary <= 0 {
            continue;
        }
        let radius = f64::from(10 + 10 * levels);
        let duration = 180i32; // Exact vanilla 1.8.9 `TileEntityBeacon.java:71` (9 seconds)!
        let primary_amp: u8 = if levels >= 4 && secondary == primary { 1 } else { 0 };
        let min_x = f64::from(pos.x) - radius;
        let max_x = f64::from(pos.x) + 1.0 + radius;
        let min_y = f64::from(pos.y) - radius;
        let max_y = f64::from(pos.y) + 1.0 + radius + 256.0;
        let min_z = f64::from(pos.z) - radius;
        let max_z = f64::from(pos.z) + 1.0 + radius;
        let mut to_broadcast: Vec<(i32, i8, i8, i32, bool)> = Vec::new();
        let mut speed_pkts: Vec<WirePacket> = Vec::new();
        for p in players.values_mut() {
            if p.is_dead || p.dimension != dimension {
                continue;
            }
            if p.x + 0.3 > min_x
                && p.x - 0.3 < max_x
                && p.y + 1.8 > min_y
                && p.y < max_y
                && p.z + 0.3 > min_z
                && p.z - 0.3 < max_z
            {
                let pid = primary as u8;
                // Exact vanilla `TileEntityBeacon.addEffectsToPlayers` + `PotionEffect.combine`:
                // pass `ambient = true, show_particles = true` so new beacon effects are ambient while
                // existing non-ambient potions never get overwritten back to `ambient = true`!
                let prim_res =
                    combine_potion_effect_ex(&mut p.effects, pid, primary_amp, duration, true, true);
                to_broadcast.push((
                    p.entity_id,
                    pid as i8,
                    prim_res.amplifier as i8,
                    prim_res.duration,
                    !prim_res.show_particles,
                ));
                let mut touched_speed = pid == 1 || pid == 2;
                if levels >= 4 && secondary > 0 && secondary != primary {
                    let sid = secondary as u8;
                    let sec_res =
                        combine_potion_effect_ex(&mut p.effects, sid, 0, duration, true, true);
                    to_broadcast.push((
                        p.entity_id,
                        sid as i8,
                        sec_res.amplifier as i8,
                        sec_res.duration,
                        !sec_res.show_particles,
                    ));
                    touched_speed |= sid == 1 || sid == 2;
                }
                if touched_speed {
                    speed_pkts.push(pkt_player_movement_speed(p));
                }
            }
        }
        for (eid, eff, amp, dur, hide_particles) in to_broadcast {
            broadcast_dim(
                players,
                dimension,
                &pkt_entity_effect(eid, eff, amp, dur, hide_particles),
            );
        }
        for spkt in speed_pkts {
            broadcast_dim(players, dimension, &spkt);
        }
    }
}

/// Vanilla 1.8.9 `BehaviorDefaultDispenseItem.doDispense` (`BehaviorDefaultDispenseItem.java:26-45`):
/// spawns an `EntityItem` at `BlockDispenser.getDispensePosition` with Y offset `-0.125` (vertical) / `-0.15625` (horizontal),
/// directional launch speed `rand * 0.1 + 0.2`, and Gaussian spread `0.007499999832361937 * 6`.
#[allow(clippy::too_many_arguments)]
fn dispense_item_entity_in_dim(
    dimension: i32,
    pos: BlockPos,
    dx: i32,
    dy: i32,
    dz: i32,
    stack: ItemStack,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let x = f64::from(pos.x) + 0.5 + f64::from(dx) * 0.7;
    let y_off = if dy != 0 { -0.125 } else { -0.15625 };
    let y = f64::from(pos.y) + 0.5 + f64::from(dy) * 0.7 + y_off;
    let z = f64::from(pos.z) + 0.5 + f64::from(dz) * 0.7;
    let speed = world.rng.next_double() * 0.1 + 0.2;
    let spread = 0.007499999832361937 * 6.0;
    let vx = f64::from(dx) * speed + next_gaussian(&mut world.rng) * spread;
    let vy = 0.20000000298023224 + next_gaussian(&mut world.rng) * spread;
    let vz = f64::from(dz) * speed + next_gaussian(&mut world.rng) * spread;
    spawn_dropped_item_with_velocity_in_dim(
        dimension,
        x,
        y,
        z,
        vx,
        vy,
        vz,
        stack,
        10,
        world,
        players,
        next_entity_id,
    );
}

/// Extract optional item custom display name (`tag.display.Name`) from an `ItemStack`.
fn item_custom_display_name(item: &ItemStack) -> Option<String> {
    item.nbt
        .as_ref()
        .and_then(|root| root.get_compound("display"))
        .and_then(|disp| disp.get_string("Name"))
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Compute exact vanilla `BehaviorProjectileDispense` throwable heading (`setThrowableHeading`)
/// returning `(vx, vy, vz, yaw, pitch)` with Gaussian spread `inaccuracy * 0.007499999832361937`.
fn compute_dispenser_projectile_velocity(
    dx: i32,
    dy: i32,
    dz: i32,
    speed: f64,
    inaccuracy: f64,
    rng: &mut JavaRandom,
) -> (f64, f64, f64, f32, f32) {
    let mut vx = f64::from(dx);
    let mut vy = f64::from(dy) + 0.1;
    let mut vz = f64::from(dz);
    let len = (vx * vx + vy * vy + vz * vz).sqrt().max(1.0e-6);
    vx = (vx / len + next_gaussian(rng) * 0.007499999832361937 * inaccuracy) * speed;
    vy = (vy / len + next_gaussian(rng) * 0.007499999832361937 * inaccuracy) * speed;
    vz = (vz / len + next_gaussian(rng) * 0.007499999832361937 * inaccuracy) * speed;
    let horiz = (vx * vx + vz * vz).sqrt();
    let yaw = (vx.atan2(vz).to_degrees()) as f32;
    let pitch = (vy.atan2(horiz).to_degrees()) as f32;
    (vx, vy, vz, yaw, pitch)
}

/// Trigger Dispenser (`23`) or Dropper (`158`) after vanilla 4-tick scheduled delay in `dim`.
pub(crate) fn dispense_from_block(
    dimension: i32,
    pos: BlockPos,
    block_id: u16,
    facing: u16,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    if block_id == 23 {
        populate_structure_dispenser_loot(dimension, pos, world);
    }
    let inventory = world.get_or_init_tile_inventory_in_dim(dimension, pos, 9).clone();
    let non_empty: Vec<usize> = inventory
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.as_ref().map(|_| i))
        .collect();
    if non_empty.is_empty() {
        broadcast_effect_near(players, dimension, 1001, pos, 0); // click fail
        return;
    }
    let chosen_slot = non_empty[world.rng.next_int(non_empty.len() as u32) as usize];
    let Some(item) = inventory[chosen_slot].clone() else {
        return;
    };

    let (dx, dy, dz) = match facing {
        0 => (0, -1, 0),
        1 => (0, 1, 0),
        2 => (0, 0, -1),
        3 => (0, 0, 1),
        4 => (-1, 0, 0),
        _ => (1, 0, 0),
    };
    let front = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
    let fx = f64::from(pos.x) + 0.5 + f64::from(dx) * 0.7;
    let fy = f64::from(pos.y) + 0.5 + f64::from(dy) * 0.7;
    let fz = f64::from(pos.z) + 0.5 + f64::from(dz) * 0.7;
    let smoke_dir = (dx + 1) + (dz + 1) * 3;

    let mut consume_one = true;
    let mut replace_with: Option<ItemStack> = None;
    // Vanilla `BehaviorDefaultDispenseItem.playDispenseSound`: 1000=click, 1001=fail, 1002=launch, 1009=blaze/fireball.
    let mut sound_event_id: i32 = 1000;
    let mut emit_sound = true;
    let mut emit_smoke = true;
    let mut dirty_target_block: Option<BlockPos> = None;
    let mut dirty_target_vehicle: Option<i32> = None;

    if block_id == 158 {
        // Dropper (`BlockDropper.dispense`, `BlockDropper.java:29-64`):
        // Checks container block (non-blocked chest or other container) OR Chest/Hopper Minecart (`TileEntityHopper.getInventoryAtPosition`).
        // Stays SILENT (no `1000` click, no `2000` smoke) whenever facing an inventory (whether insertion succeeds or fails)!
        let front_block_id = if (0..256).contains(&front.y) {
            world.get_block_in_dim(dimension, front) >> 4
        } else {
            0
        };
        let front_is_container = matches!(front_block_id, 23 | 54 | 61 | 62 | 117 | 146 | 154 | 158)
            && (!matches!(front_block_id, 54 | 146) || !is_chest_blocked_in_dim(dimension, front, world));
        let target_face = match facing {
            0 => 1u8,
            1 => 0u8,
            2 => 3u8,
            3 => 2u8,
            4 => 5u8,
            _ => 4u8,
        };
        if front_is_container {
            emit_sound = false;
            emit_smoke = false;
            if try_insert_one_into_container_side_in_dim(dimension, front, target_face, &item, world) {
                world.mark_chunk_dirty_at(dimension as i8, front);
                update_comparators_around_in_dim(dimension, front, world, players);
                dirty_target_block = Some(front);
            } else {
                consume_one = false;
            }
        } else if (0..256).contains(&front.y)
            && let Some(vidx) = find_inventory_minecart_at(world, dimension, front)
        {
            emit_sound = false;
            emit_smoke = false;
            if try_insert_one_into_minecart(&mut world.vehicles[vidx], &item) {
                dirty_target_vehicle = Some(world.vehicles[vidx].entity_id);
                // If minecart sits on a Detector Rail, notify comparators around it!
                update_comparators_around_in_dim(dimension, front, world, players);
            } else {
                consume_one = false;
            }
        } else {
            let mut one = item.clone();
            one.count = 1;
            dispense_item_entity_in_dim(dimension, pos, dx, dy, dz, one, world, players, next_entity_id);
        }
    } else {
        // Dispenser (23)
        match item.item_id {
            // Arrow (262), Snowball (332), Egg (344), ExpBottle (384), FireCharge (385)
            262 | 332 | 344 | 384 | 385 => {
                let (kind, obj_type, speed, inaccuracy, grav) = match item.item_id {
                    262 => (ProjectileKind::Arrow, 60u8, 1.1, 6.0, 0.05),
                    332 => (ProjectileKind::Snowball, 61u8, 1.1, 6.0, 0.03),
                    344 => (ProjectileKind::Egg, 62u8, 1.1, 6.0, 0.03),
                    384 => (ProjectileKind::ExpBottle, 75u8, 1.375, 3.0, 0.07),
                    _ => (ProjectileKind::Fireball, 64u8, 0.9, 0.0, 0.0),
                };
                let entity_id = *next_entity_id;
                *next_entity_id += 1;
                let (sx, sy, sz, vx, vy, vz, yaw, pitch) = if kind == ProjectileKind::Fireball {
                    // Vanilla `Bootstrap.java:162-170`: offset `dispensePos + facing * 0.3` (= `center + facing * 1.0`),
                    // Gaussian accel `0.05` per axis!
                    let sx = fx + f64::from(dx) * 0.3;
                    let sy = fy + f64::from(dy) * 0.3;
                    let sz = fz + f64::from(dz) * 0.3;
                    let ax = f64::from(dx) + next_gaussian(&mut world.rng) * 0.05;
                    let ay = f64::from(dy) + next_gaussian(&mut world.rng) * 0.05;
                    let az = f64::from(dz) + next_gaussian(&mut world.rng) * 0.05;
                    let len = (ax * ax + ay * ay + az * az).sqrt().max(1.0e-6);
                    let vx = (ax / len) * speed;
                    let vy = (ay / len) * speed;
                    let vz = (az / len) * speed;
                    let horiz = (vx * vx + vz * vz).sqrt();
                    let yaw = (vx.atan2(vz).to_degrees()) as f32;
                    let pitch = (vy.atan2(horiz).to_degrees()) as f32;
                    (sx, sy, sz, vx, vy, vz, yaw, pitch)
                } else {
                    let (vx, vy, vz, yaw, pitch) = compute_dispenser_projectile_velocity(
                        dx,
                        dy,
                        dz,
                        speed,
                        inaccuracy,
                        &mut world.rng,
                    );
                    (fx, fy, fz, vx, vy, vz, yaw, pitch)
                };
                broadcast_dim(
                    players,
                    dimension,
                    &pkt_spawn_object(entity_id, obj_type, sx, sy, sz, pitch, yaw, 0, vx, vy, vz),
                );
                broadcast_dim(players, dimension, &pkt_entity_velocity(entity_id, vx, vy, vz));
                sound_event_id = if kind == ProjectileKind::Fireball { 1009 } else { 1002 };
                world.projectiles.push(ActiveProjectile {
                    entity_id: entity_id,
                    dimension: dimension,
                    kind,
                    owner_conn_id: 0,
                    x: sx,
                    y: sy,
                    z: sz,
                    vx,
                    vy,
                    vz,
                    yaw,
                    pitch,
                    gravity: grav,
                    drag: if kind == ProjectileKind::Fireball { 1.0 } else { 0.99 },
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
                    can_pickup: kind == ProjectileKind::Arrow,
                    ticks_in_ground: 0,
                });
            }
            // Splash Potion (373 with bit 0x4000) — `Bootstrap.java:105-120`: speed `1.1 * 1.25 = 1.375`, inaccuracy `3.0`, sound `1002`, `S12`!
            373 if (item.damage & 0x4000) != 0 => {
                let entity_id = *next_entity_id;
                *next_entity_id += 1;
                let (vx, vy, vz, yaw, pitch) = compute_dispenser_projectile_velocity(
                    dx,
                    dy,
                    dz,
                    1.375,
                    3.0,
                    &mut world.rng,
                );
                sound_event_id = 1002;
                broadcast_dim(
                    players,
                    dimension,
                    &pkt_spawn_object(
                        entity_id,
                        73,
                        fx,
                        fy,
                        fz,
                        pitch,
                        yaw,
                        i32::from(item.damage),
                        vx,
                        vy,
                        vz,
                    ),
                );
                broadcast_dim(players, dimension, &pkt_entity_velocity(entity_id, vx, vy, vz));
                world.projectiles.push(ActiveProjectile {
                    entity_id: entity_id,
                    dimension: dimension,
                    kind: ProjectileKind::SplashPotion,
                    owner_conn_id: 0,
                    x: fx,
                    y: fy,
                    z: fz,
                    vx,
                    vy,
                    vz,
                    yaw,
                    pitch,
                    gravity: 0.05,
                    drag: 0.99,
                    age_ticks: 0,
                    potion_damage: item.damage,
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
            // Water Bucket (326) / Lava Bucket (327) — `Bootstrap.java:214-231`, `ItemBucket.java:92-121`:
            // breaks & drops non-solid blocks (torches, redstone, crops, rails, carpets, flowers, buttons),
            // calls `check_lava_mixing_in_dim` + `on_block_changed_in_dim`!
            326 | 327 => {
                if try_place_bucket_liquid_in_dim(
                    dimension,
                    front,
                    item.item_id == 326,
                    world,
                    players,
                    next_entity_id,
                ) {
                    replace_with = Some(ItemStack::new(325, 1, 0));
                } else {
                    // Vanilla `Bootstrap.java:226`: blocked bucket falls back to dropping the bucket item!
                    let mut one = item.clone();
                    one.count = 1;
                    dispense_item_entity_in_dim(
                        dimension,
                        pos,
                        dx,
                        dy,
                        dz,
                        one,
                        world,
                        players,
                        next_entity_id,
                    );
                }
            }
            // Empty Bucket (325)
            325 => {
                let fst = world.get_block_in_dim(dimension, front);
                let fbid = fst >> 4;
                let fmeta = fst & 0x0F;
                if (fbid == 8 || fbid == 9) && fmeta == 0 {
                    world.set_block_in_dim(dimension, front, block_states::AIR);
                    broadcast_dim(players, dimension, &pkt_block_change(front, block_states::AIR));
                    on_block_changed_in_dim(dimension, front, world, players, next_entity_id);
                    replace_with = Some(ItemStack::new(326, 1, 0));
                } else if (fbid == 10 || fbid == 11) && fmeta == 0 {
                    world.set_block_in_dim(dimension, front, block_states::AIR);
                    broadcast_dim(players, dimension, &pkt_block_change(front, block_states::AIR));
                    on_block_changed_in_dim(dimension, front, world, players, next_entity_id);
                    replace_with = Some(ItemStack::new(327, 1, 0));
                } else {
                    // Vanilla `Bootstrap.java:247`: non-liquid falls back to dropping the empty bucket!
                    let mut one = item.clone();
                    one.count = 1;
                    dispense_item_entity_in_dim(
                        dimension,
                        pos,
                        dx,
                        dy,
                        dz,
                        one,
                        world,
                        players,
                        next_entity_id,
                    );
                }
            }
            // Flint & Steel (259) — `Bootstrap.java:264-294`:
            // strictly requires `front == AIR` (never overwrites fluids/tallgrass), schedules fire update,
            // and respects Unbreaking enchantment on durability damage!
            259 => {
                consume_one = false;
                let fbid = if (0..256).contains(&front.y) {
                    world.get_block_in_dim(dimension, front) >> 4
                } else {
                    u16::MAX
                };
                if fbid == 46 {
                    world.set_block_in_dim(dimension, front, block_states::AIR);
                    broadcast_dim(players, dimension, &pkt_block_change(front, block_states::AIR));
                    spawn_primed_tnt_in_dim(dimension, front, 80, world, players, next_entity_id);
                    on_block_changed_in_dim(dimension, front, world, players, next_entity_id);
                } else if (0..256).contains(&front.y) && fbid == 0 {
                    world.set_block_in_dim(dimension, front, 51 << 4);
                    broadcast_dim(players, dimension, &pkt_block_change(front, 51 << 4));
                    schedule_fire_update_in_dim(dimension, front, world);
                    try_ignite_nether_portal(dimension, front, world, players);
                    on_block_changed_in_dim(dimension, front, world, players, next_entity_id);
                    let unbreaking =
                        applied_enchantment_level(&item, EnchantmentId::Unbreaking).max(0);
                    let prob = unbreaking_damage_probability(unbreaking, false);
                    if prob >= 1.0 || world.rng.next_double() < prob {
                        let max_d = max_tool_durability(259);
                        if item.damage + 1 > max_d {
                            consume_one = true;
                        } else {
                            let mut worn = item.clone();
                            worn.damage += 1;
                            replace_with = Some(worn);
                        }
                    }
                } else {
                    sound_event_id = 1001;
                }
            }
            // Boat (333) — `Bootstrap.java:180-213`:
            // requires `front` is water (`+1.0 Y`) OR (`front == AIR` AND `front.down()` is water, `+0.0 Y`), else ejects item!
            333 => {
                let fbid = if (0..256).contains(&front.y) {
                    world.get_block_in_dim(dimension, front) >> 4
                } else {
                    u16::MAX
                };
                let below_block_id = if front.y > 0 && front.y <= 256 {
                    world.get_block_in_dim(dimension, BlockPos::new(front.x, front.y - 1, front.z)) >> 4
                } else {
                    0
                };
                let bx = f64::from(pos.x) + 0.5 + f64::from(dx) * 1.125;
                let by_base = f64::from(pos.y) + 0.5 + f64::from(dy) * 1.125;
                let bz = f64::from(pos.z) + 0.5 + f64::from(dz) * 1.125;
                if fbid == 8 || fbid == 9 {
                    let _ = spawn_server_vehicle(
                        VehicleKind::Boat,
                        dimension,
                        bx,
                        by_base + 1.0,
                        bz,
                        0.0,
                        world,
                        players,
                        next_entity_id,
                    );
                } else if fbid == 0 && (below_block_id == 8 || below_block_id == 9) {
                    let _ = spawn_server_vehicle(
                        VehicleKind::Boat,
                        dimension,
                        bx,
                        by_base,
                        bz,
                        0.0,
                        world,
                        players,
                        next_entity_id,
                    );
                } else {
                    let mut one = item.clone();
                    one.count = 1;
                    dispense_item_entity_in_dim(
                        dimension,
                        pos,
                        dx,
                        dy,
                        dz,
                        one,
                        world,
                        players,
                        next_entity_id,
                    );
                }
            }
            // Minecarts (328, 342, 343, 407, 408, 422 CommandBlockMinecart) — `ItemMinecart.java:18-70`:
            // ascending-rail-aware Y offsets (`+0.6/+0.1/-0.4/-0.9`) and custom display name preservation!
            328 | 342 | 343 | 407 | 408 | 422 => {
                let fst = if (0..256).contains(&front.y) {
                    world.get_block_in_dim(dimension, front)
                } else {
                    0
                };
                let fbid = fst >> 4;
                let fmeta = fst & 0x0F;
                let bst = if front.y > 0 && front.y <= 256 {
                    world.get_block_in_dim(dimension, BlockPos::new(front.x, front.y - 1, front.z))
                } else {
                    0
                };
                let below_block_id = bst >> 4;
                let bmeta = bst & 0x0F;
                let is_rail_ascending = |rbid: u16, rmeta: u16| -> bool {
                    let shape = if rbid == 66 { rmeta & 0x0F } else { rmeta & 7 };
                    matches!(shape, 2 | 3 | 4 | 5)
                };
                let y_off_opt: Option<f64> = if matches!(fbid, 27 | 28 | 66 | 157) {
                    Some(if is_rail_ascending(fbid, fmeta) { 0.6 } else { 0.1 })
                } else if fbid == 0 && matches!(below_block_id, 27 | 28 | 66 | 157) {
                    Some(if facing != 0 && is_rail_ascending(below_block_id, bmeta) {
                        -0.4
                    } else {
                        -0.9
                    })
                } else {
                    None
                };
                if let Some(y_off) = y_off_opt {
                    let kind = match item.item_id {
                        342 => VehicleKind::ChestMinecart,
                        343 => VehicleKind::FurnaceMinecart,
                        407 => VehicleKind::TntMinecart,
                        408 => VehicleKind::HopperMinecart,
                        422 => VehicleKind::CommandBlockMinecart,
                        _ => VehicleKind::Minecart,
                    };
                    let mx = f64::from(pos.x) + 0.5 + f64::from(dx) * 1.125;
                    let my = f64::from(pos.y + dy) + y_off;
                    let mz = f64::from(pos.z) + 0.5 + f64::from(dz) * 1.125;
                    let veid = spawn_server_vehicle(
                        kind,
                        dimension,
                        mx,
                        my,
                        mz,
                        0.0,
                        world,
                        players,
                        next_entity_id,
                    );
                    if let Some(cname) = item_custom_display_name(&item) {
                        world.vehicle_extra.entry(veid).or_default().custom_name =
                            Some(cname.clone());
                        broadcast_dim(players, dimension, &pkt_entity_metadata_custom_name(veid, &cname));
                    }
                } else {
                    let mut one = item.clone();
                    one.count = 1;
                    dispense_item_entity_in_dim(
                        dimension,
                        pos,
                        dx,
                        dy,
                        dz,
                        one,
                        world,
                        players,
                        next_entity_id,
                    );
                }
            }
            // Firework Rocket (401) — `Bootstrap.java:139-156`:
            // spawns real `EntityFireworkRocket` at `(pos.x + 0.5 + dx, pos.y + 0.2, pos.z + 0.5 + dz)` with NBT/flight duration!
            401 => {
                let rx = f64::from(pos.x) + 0.5 + f64::from(dx);
                let ry = f64::from(pos.y) + 0.2;
                let rz = f64::from(pos.z) + 0.5 + f64::from(dz);
                let _ = spawn_firework_rocket_in_dim(
                    dimension,
                    rx,
                    ry,
                    rz,
                    0,
                    Some(&item),
                    world,
                    players,
                    next_entity_id,
                );
                sound_event_id = 1002;
            }
            // Pumpkin (86) — `Bootstrap.java:391-420`, `BlockPumpkin.canDispenserPlace`:
            // strictly requires `front == AIR` AND Snow/Iron Golem base pattern; else fails (`1001`) without consuming!
            86 => {
                if (0..256).contains(&front.y)
                    && (world.get_block_in_dim(dimension, front) >> 4) == 0
                    && can_dispenser_place_pumpkin_in_dim(dimension, front, world)
                {
                    let pstate = 86u16 << 4;
                    world.set_block_in_dim(dimension, front, pstate);
                    broadcast_dim(players, dimension, &pkt_block_change(front, pstate));
                    if !try_spawn_pumpkin_golem_in_dim(dimension, front, world, players, next_entity_id) {
                        on_block_changed_in_dim(dimension, front, world, players, next_entity_id);
                    }
                } else {
                    sound_event_id = 1001;
                    consume_one = false;
                }
            }
            // Mob Skull (397) — `Bootstrap.java:338-390`, `BlockSkull.canDispenserPlace`:
            // strictly requires `front == AIR`, Wither Skull `damage == 1`, `front.y >= 2`, `difficulty != 0`,
            // and Soul Sand Wither base pattern; sets skull rotation `facing.opposite().horizontal_index() * 4`!
            397 => {
                if (0..256).contains(&front.y)
                    && (world.get_block_in_dim(dimension, front) >> 4) == 0
                    && can_dispenser_place_skull_in_dim(dimension, front, item.damage, world)
                {
                    let sstate = (144u16 << 4) | 1;
                    world.set_block_in_dim(dimension, front, sstate);
                    broadcast_dim(players, dimension, &pkt_block_change(front, sstate));
                    let skull_type = (item.damage & 0xFF) as i8;
                    // Exact `Bootstrap.java:372`: `facing.getOpposite().getHorizontalIndex() * 4`
                    // (NORTH(2)->opp SOUTH horiz 0 -> 0; SOUTH(3)->opp NORTH horiz 2 -> 8;
                    //  WEST(4)->opp EAST horiz 3 -> 12; EAST(5)->opp WEST horiz 1 -> 4; UP/DOWN -> -4 wrapped to 0)
                    let skull_rot: i8 = match facing {
                        2 => 0,
                        3 => 8,
                        4 => 12,
                        5 => 4,
                        _ => 0,
                    };
                    let (owner_opt, extra_type_opt) = if let Some(ref item_nbt) = item.nbt {
                        if let Some(owner) = item_nbt.get_compound("SkullOwner") {
                            (Some(owner.clone()), None)
                        } else if let Some(name) = item_nbt.get_string("SkullOwner") {
                            (None, Some(name.to_string()))
                        } else {
                            (None, None)
                        }
                    } else {
                        (None, None)
                    };
                    world.skulls.insert(
                        (dimension as i8, front),
                        SkullState {
                            skull_type,
                            rot: skull_rot,
                            owner: owner_opt.clone(),
                            extra_type: extra_type_opt.clone(),
                        },
                    );
                    let mut nbt = NbtCompound::new();
                    nbt.set_string("id", "Skull");
                    nbt.set_int("x", front.x);
                    nbt.set_int("y", front.y);
                    nbt.set_int("z", front.z);
                    nbt.set_byte("SkullType", skull_type);
                    nbt.set_byte("Rot", skull_rot);
                    if let Some(ref owner) = owner_opt {
                        nbt.set_compound("Owner", owner.clone());
                    } else if let Some(ref name) = extra_type_opt {
                        nbt.set_string("ExtraType", name);
                    }
                    broadcast_dim(players, dimension, &pkt_update_tile_entity(front, 4, Some(&nbt)));
                    if !try_spawn_wither_in_dim(dimension, front, world, players, next_entity_id) {
                        on_block_changed_in_dim(dimension, front, world, players, next_entity_id);
                    }
                } else {
                    sound_event_id = 1001;
                    consume_one = false;
                }
            }
            // Spawn Egg (383) — `Bootstrap.java:123-138`: spawns at `(x+0.5+dx, pos.y+0.2, z+0.5+dz)` + transfers custom name!
            383 => {
                let mtype = (item.damage & 0xFF) as u8;
                let sx = f64::from(pos.x) + 0.5 + f64::from(dx);
                let sy = f64::from(pos.y) + 0.2;
                let sz = f64::from(pos.z) + 0.5 + f64::from(dz);
                if let Some(meid) =
                    spawn_server_mob_in_dim(mtype, dimension, sx, sy, sz, world, players, next_entity_id)
                    && let Some(cname) = item_custom_display_name(&item)
                {
                    if let Some(m) = world.mobs.iter_mut().find(|m| m.entity_id == meid) {
                        m.custom_name = Some(cname.clone());
                        m.persistent = true;
                    }
                    broadcast_dim(players, dimension, &pkt_entity_metadata_custom_name(meid, &cname));
                }
            }
            // TNT (46)
            46 => {
                spawn_primed_tnt_in_dim(dimension, front, 80, world, players, next_entity_id);
            }
            // Bone Meal (351:15)
            351 if item.damage == 15 => {
                if !apply_bone_meal_with_drops(dimension, front, world, players, Some(next_entity_id)) {
                    consume_one = false;
                    sound_event_id = 1001;
                }
            }
            // Armor equipping onto Player, Armor Stand, or `can_pick_up_loot` Mob (`ItemArmor.java:28-55`, `EntitySelectors.ArmoredMob`)
            id if is_helmet(id) || is_chestplate(id) || is_leggings(id) || is_boots(id) => {
                let (player_slot, mob_eq_slot) = if is_helmet(id) {
                    (5usize, 4usize)
                } else if is_chestplate(id) {
                    (6usize, 3usize)
                } else if is_leggings(id) {
                    (7usize, 2usize)
                } else {
                    (8usize, 1usize)
                };
                let (min_x, max_x) = (f64::from(front.x), f64::from(front.x) + 1.0);
                let (min_y, max_y) = (f64::from(front.y), f64::from(front.y) + 1.0);
                let (min_z, max_z) = (f64::from(front.z), f64::from(front.z) + 1.0);
                let mut equipped = false;
                let mut equip_bcast: Option<(i32, i16, ItemStack)> = None;
                // 1. Players
                for p in players.values_mut() {
                    if p.dimension == dimension
                        && !p.is_dead
                        && p.gamemode != 3
                        && p.x + 0.3 > min_x
                        && p.x - 0.3 < max_x
                        && p.y + 1.8 > min_y
                        && p.y < max_y
                        && p.z + 0.3 > min_z
                        && p.z - 0.3 < max_z
                        && p.inventory[player_slot].is_none()
                    {
                        let mut one = item.clone();
                        one.count = 1;
                        p.inventory[player_slot] = Some(one.clone());
                        p.send(pkt_set_slot(0, player_slot as i16, Some(&one)));
                        equip_bcast = Some((p.entity_id, mob_eq_slot as i16, one));
                        equipped = true;
                        break;
                    }
                }
                if let Some((peid, eslot, estack)) = equip_bcast {
                    broadcast_dim(players, dimension, &pkt_entity_equipment(peid, eslot, Some(&estack)));
                }
                // 2. Armor Stands (`EntityArmorStand` in `EntitySelectors.ArmoredMob`)
                if !equipped {
                    for stand in &mut world.armor_stands {
                        if stand.dimension != dimension || stand.marker {
                            continue;
                        }
                        let (hw, h) = if stand.small { (0.125, 0.9875) } else { (0.25, 1.975) };
                        if stand.x + hw > min_x
                            && stand.x - hw < max_x
                            && stand.y + h > min_y
                            && stand.y < max_y
                            && stand.z + hw > min_z
                            && stand.z - hw < max_z
                            && stand.equipment[mob_eq_slot].is_none()
                        {
                            let mut one = item.clone();
                            one.count = 1;
                            stand.equipment[mob_eq_slot] = Some(one.clone());
                            broadcast_dim(
                                players,
                                dimension,
                                &pkt_entity_equipment(stand.entity_id, mob_eq_slot as i16, Some(&one)),
                            );
                            world.mark_chunk_dirty_at(dimension as i8, front);
                            equipped = true;
                            break;
                        }
                    }
                }
                // 3. Mobs with `can_pick_up_loot == true` (`EntitySelectors.java:50-51`), setting `drop_chances[slot] = 2.0F` (`ItemArmor.java:46`)!
                if !equipped {
                    for m in &world.mobs {
                        if m.dimension != dimension || m.hp <= 0.0 {
                            continue;
                        }
                        let (can_loot, slime_sz) = world
                            .mob_extra
                            .get(&m.entity_id)
                            .map(|e| (e.can_pick_up_loot, e.slime_size.max(1)))
                            .unwrap_or((false, 1));
                        if !can_loot {
                            continue;
                        }
                        let (mw, mh) = mob_hitbox_size(m.mob_type, m.is_baby, slime_sz);
                        let hw = mw * 0.5;
                        if m.x + hw > min_x
                            && m.x - hw < max_x
                            && m.y + mh > min_y
                            && m.y < max_y
                            && m.z + hw > min_z
                            && m.z - hw < max_z
                        {
                            let ex = world.mob_extra.entry(m.entity_id).or_default();
                            if ex.equipment[mob_eq_slot].is_none() {
                                let mut one = item.clone();
                                one.count = 1;
                                ex.equipment[mob_eq_slot] = Some(one.clone());
                                let dc = ex.drop_chances.get_or_insert([0.085; 5]);
                                dc[mob_eq_slot] = 2.0;
                                broadcast_dim(
                                    players,
                                    dimension,
                                    &pkt_entity_equipment(m.entity_id, mob_eq_slot as i16, Some(&one)),
                                );
                                equipped = true;
                                break;
                            }
                        }
                    }
                }
                if !equipped {
                    let mut one = item.clone();
                    one.count = 1;
                    dispense_item_entity_in_dim(
                        dimension,
                        pos,
                        dx,
                        dy,
                        dz,
                        one,
                        world,
                        players,
                        next_entity_id,
                    );
                }
            }
            _ => {
                let mut one = item.clone();
                one.count = 1;
                dispense_item_entity_in_dim(
                    dimension,
                    pos,
                    dx,
                    dy,
                    dz,
                    one,
                    world,
                    players,
                    next_entity_id,
                );
            }
        }
    }
    if emit_sound {
        broadcast_effect_near(players, dimension, sound_event_id, pos, 0);
    }
    if emit_smoke {
        broadcast_effect_near(players, dimension, 2000, pos, smoke_dir);
    }

    let mut dispenser_overflow: Option<ItemStack> = None;
    let inv_mut = world.get_or_init_tile_inventory_in_dim(dimension, pos, 9);
    if let Some(rep) = replace_with {
        let cur_cnt = inv_mut[chosen_slot].as_ref().map(|s| s.count).unwrap_or(0);
        if cur_cnt > 1 {
            // Decrement stacked empty buckets by 1 and place filled bucket into another slot (or drop out front) (K-P0-13).
            if let Some(st) = inv_mut[chosen_slot].as_mut() {
                st.count -= 1;
            }
            let max_sz = max_stack_size(rep.item_id).max(1);
            let mut placed = false;
            for slot in inv_mut.iter_mut() {
                if let Some(ex) = slot.as_mut()
                    && stacks_can_merge(ex, &rep)
                    && ex.count + rep.count <= max_sz
                {
                    ex.count += rep.count;
                    placed = true;
                    break;
                }
            }
            if !placed {
                for slot in inv_mut.iter_mut() {
                    if slot.is_none() {
                        *slot = Some(rep.clone());
                        placed = true;
                        break;
                    }
                }
            }
            if !placed {
                dispenser_overflow = Some(rep);
            }
        } else {
            inv_mut[chosen_slot] = Some(rep);
        }
    } else if consume_one
        && let Some(st) = inv_mut[chosen_slot].as_mut()
    {
        if st.count <= 1 {
            inv_mut[chosen_slot] = None;
        } else {
            st.count -= 1;
        }
    }
    if let Some(overflow) = dispenser_overflow {
        dispense_item_entity_in_dim(
            dimension,
            pos,
            dx,
            dy,
            dz,
            overflow,
            world,
            players,
            next_entity_id,
        );
    }
    update_comparators_around_in_dim(dimension, pos, world, players);
    for p in players.values() {
        let needs_sync = p.open_window.as_ref().is_some_and(|w| {
            w.dimension == dimension as i8
                && match &w.kind {
                    OpenContainerKind::TileBlock(block_pos) => {
                        *block_pos == pos || dirty_target_block == Some(*block_pos)
                    }
                    OpenContainerKind::Chest(bps) => {
                        dirty_target_block.is_some_and(|tb| bps.contains(&tb))
                    }
                    OpenContainerKind::Vehicle(veid) => dirty_target_vehicle == Some(*veid),
                    _ => false,
                }
        });
        if needs_sync && let Some(ref win) = p.open_window {
            let items = collect_open_window_items(p, world);
            p.send(pkt_window_items(win.window_id, &items));
        }
    }
}

