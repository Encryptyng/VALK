use std::collections::HashMap;

use valkyria_inventory::advanced_containers::potion_ingredient_formula;
use valkyria_nbt::combat_and_enchants::{is_boots, is_chestplate, is_helmet, is_leggings};
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag, max_stack_size};

use crate::*;
// ============================================================================
// Inventory & Container Window Handlers (`C0D`, `C0E`, `C10`)
// ============================================================================

#[inline]
pub(crate) fn stacks_can_merge(a: &ItemStack, b: &ItemStack) -> bool {
    a.item_id == b.item_id && a.damage == b.damage && a.nbt == b.nbt
}

pub(crate) fn handle_creative_inventory_action(
    conn_id: u64,
    slot: i16,
    item: Option<ItemStack>,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let is_creative = players.get(&conn_id).is_some_and(|p| p.gamemode == 1);
    if !is_creative {
        return;
    }
    let mut item = item;
    // Exact vanilla `NetHandlerPlayServer.processCreativeInventoryAction` (`NetHandlerPlayServer.java:855-869`):
    // when Ctrl+PickBlock supplies `BlockEntityTag.{x,y,z}`, copy authoritative server TileEntity data
    // into `BlockEntityTag` and strip `x`/`y`/`z`!
    if let Some(ref mut st) = item
        && let Some(dim) = players.get(&conn_id).map(|p| p.dimension)
        && let Some(ref mut root) = st.nbt
        && let Some(bet) = root.get_compound("BlockEntityTag")
        && let (Some(tx), Some(ty), Some(tz)) =
            (bet.get_int("x"), bet.get_int("y"), bet.get_int("z"))
    {
        let target_pos = BlockPos::new(tx, ty, tz);
        let key = (dim as i8, target_pos);
        let mut copied = NbtCompound::new();
        let mut populated = false;
        if let Some(lines) = world.sign_lines.get(&key) {
            copied.set_string("id", "Sign");
            copied.set_string("Text1", &lines[0]);
            copied.set_string("Text2", &lines[1]);
            copied.set_string("Text3", &lines[2]);
            copied.set_string("Text4", &lines[3]);
            populated = true;
        } else if let Some((cmd, track)) = world.command_blocks.get(&key) {
            copied.set_string("id", "Control");
            copied.set_string("Command", cmd);
            copied.set_bool("TrackOutput", *track);
            populated = true;
        } else if let Some(b) = world.beacons.get(&key) {
            copied.set_string("id", "Beacon");
            copied.set_int("Levels", i32::from(b.levels));
            copied.set_int("Primary", b.primary);
            copied.set_int("Secondary", b.secondary);
            populated = true;
        } else if let Some(banner) = world.banners.get(&key) {
            copied.set_string("id", "Banner");
            copied.set_int("Base", banner.base_color);
            copied.set_list("Patterns", banner.patterns.clone());
            populated = true;
        } else if world.tile_inventories.contains_key(&key) {
            let block_id = world.get_block_in_dim(dim, target_pos) >> 4;
            let te_id = match block_id {
                54 | 146 => "Chest",
                61 | 62 => "Furnace",
                23 => "Trap",
                158 => "Dropper",
                154 => "Hopper",
                117 => "Cauldron",
                _ => "Chest",
            };
            copied.set_string("id", te_id);
            let mut items_list = Vec::new();
            if let Some(inv) = world.tile_inventories.get(&key) {
                for (si, slot_opt) in inv.iter().enumerate() {
                    if let Some(slot_st) = slot_opt {
                        let mut entry = NbtCompound::new();
                        entry.set_byte("Slot", si as i8);
                        entry.set_short("id", slot_st.item_id);
                        entry.set_byte("Count", slot_st.count as i8);
                        entry.set_short("Damage", slot_st.damage);
                        if let Some(ref tag) = slot_st.nbt {
                            entry.set_compound("tag", tag.clone());
                        }
                        items_list.push(NbtTag::Compound(entry));
                    }
                }
            }
            copied.set_list("Items", items_list);
            populated = true;
        }
        if populated {
            root.set_compound("BlockEntityTag", copied);
        }
    }
    // Exact vanilla `NetHandlerPlayServer.processCreativeInventoryAction` (`NetHandlerPlayServer.java:873`):
    // reject negative metadata or stack size outside `1..=64`.
    if let Some(ref st) = item
        && (st.damage < 0 || st.count < 1 || st.count > 64)
    {
        return;
    }
    if slot < 0 {
        // Clicking outside Creative inventory (`slot == -1`) spawns a dropped EntityItem with 4800-tick creative age
        // (`NetHandlerPlayServer.java:884-887`, `EntityItem.setAgeToCreativeDespawnTime`).
        if let Some(dropped) = item {
            let before_len = world.dropped_items.len();
            spawn_dropped_item_from_player(conn_id, dropped, world, players, next_entity_id);
            if world.dropped_items.len() > before_len
                && let Some(d) = world.dropped_items.last_mut()
            {
                d.age_ticks = 4800;
            }
        }
        return;
    }
    // Vanilla allows `1 <= slot < 45` (slot 0 is crafting output).
    if (1..PLAYER_INVENTORY_SLOTS as i16).contains(&slot)
        && let Some(p) = players.get_mut(&conn_id)
    {
        p.inventory[slot as usize] = item.clone();
        p.send(pkt_set_slot(0, slot, item.as_ref()));
        if (1..=4).contains(&slot) {
            let prev_out = p.inventory[0].clone();
            refresh_window_logic(p, world, 0);
            if p.inventory[0] != prev_out {
                let next_out = p.inventory[0].clone();
                p.send(pkt_set_slot(0, 0, next_out.as_ref()));
            }
        }
    }
}

pub(crate) fn handle_close_window(
    conn_id: u64,
    _window_id: u8,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let mut to_drop: Vec<ItemStack> = Vec::new();
    let mut closed_win: Option<OpenContainer> = None;
    if let Some(p) = players.get_mut(&conn_id) {
        p.drag_mode = None;
        p.drag_slots.clear();
        if let Some(cursor) = p.cursor.take() {
            to_drop.push(cursor);
            p.send(pkt_set_slot(-1, -1, None));
        }
        // Drop any items left in player 2x2 crafting grid (slots 1..=4).
        for idx in 1..=4 {
            if let Some(st) = p.inventory[idx].take() {
                to_drop.push(st);
            }
        }
        p.inventory[0] = None;
        let mut closed_counted = false;
        if let Some(win) = p.open_window.take() {
            closed_counted = p.counted_as_chest_viewer;
            p.counted_as_chest_viewer = false;
            match &win.kind {
                OpenContainerKind::Chest(_) | OpenContainerKind::EnderChest(_) => {
                    if closed_counted {
                        closed_win = Some(win);
                    }
                }
                _ => match win.kind {
                    OpenContainerKind::CraftingTable { slots, .. } => {
                        for (idx, item_opt) in slots.into_iter().enumerate() {
                            if idx == 0 {
                                continue;
                            }
                            if let Some(st) = item_opt {
                                to_drop.push(st);
                            }
                        }
                    }
                    OpenContainerKind::EnchantingTable { slots, .. }
                    | OpenContainerKind::Beacon { slots, .. } => {
                        for st in slots.into_iter().flatten() {
                            to_drop.push(st);
                        }
                    }
                    OpenContainerKind::Anvil { slots, .. }
                    | OpenContainerKind::Villager { slots, .. } => {
                        for (idx, item_opt) in slots.into_iter().enumerate() {
                            if idx == 2 {
                                continue;
                            }
                            if let Some(st) = item_opt {
                                to_drop.push(st);
                            }
                        }
                    }
                    _ => {}
                },
            }
        }
        let _ = closed_counted;
        p.send(pkt_window_items(0, &p.inventory));
    }
    if let Some(ref cwin) = closed_win {
        notify_chest_window_closed(cwin, world, players);
    }
    for stack in to_drop {
        spawn_dropped_item_from_player(conn_id, stack, world, players, next_entity_id);
    }
}

pub(crate) fn get_window_slot(
    player: &ConnectedPlayer,
    world: &ServerWorld,
    window_id: u8,
    slot: usize,
) -> Option<ItemStack> {
    if window_id == 0 {
        return player.inventory.get(slot).cloned().flatten();
    }
    let win = player.open_window.as_ref()?;
    if win.window_id != window_id {
        return None;
    }
    if slot < win.upper_len {
        let wdim = win.dimension;
        match &win.kind {
            OpenContainerKind::Chest(positions) => {
                let half = slot / 27;
                let idx = slot % 27;
                let pos = positions.get(half)?;
                world.tile_inventories.get(&(wdim, *pos))?.get(idx).cloned().flatten()
            }
            OpenContainerKind::EnderChest(_) => player.ender_chest.get(slot).cloned().flatten(),
            OpenContainerKind::TileBlock(pos) => {
                world.tile_inventories.get(&(wdim, *pos))?.get(slot).cloned().flatten()
            }
            OpenContainerKind::CraftingTable { slots, .. }
            | OpenContainerKind::EnchantingTable { slots, .. }
            | OpenContainerKind::Anvil { slots, .. }
            | OpenContainerKind::Beacon { slots, .. }
            | OpenContainerKind::Villager { slots, .. } => slots.get(slot).cloned().flatten(),
            OpenContainerKind::Vehicle(veid) => world
                .vehicles
                .iter()
                .find(|v| v.entity_id == *veid)
                .and_then(|v| v.inventory.get(slot))
                .cloned()
                .flatten(),
            OpenContainerKind::Horse { entity_id } => world
                .horse_inventories
                .get(entity_id)
                .and_then(|inv| inv.get(slot))
                .cloned()
                .flatten(),
        }
    } else {
        let player_rel = slot - win.upper_len;
        if player_rel < 36 {
            player.inventory.get(9 + player_rel).cloned().flatten()
        } else {
            None
        }
    }
}

pub(crate) fn set_window_slot(
    player: &mut ConnectedPlayer,
    world: &mut ServerWorld,
    window_id: u8,
    slot: usize,
    value: Option<ItemStack>,
) {
    if window_id == 0 {
        if slot < player.inventory.len() {
            player.inventory[slot] = value;
        }
        return;
    }
    let Some(win) = player.open_window.as_mut() else {
        return;
    };
    if win.window_id != window_id {
        return;
    }
    if slot < win.upper_len {
        let wdim = i32::from(win.dimension);
        match &mut win.kind {
            OpenContainerKind::Chest(positions) => {
                let half = slot / 27;
                let idx = slot % 27;
                if let Some(&pos) = positions.get(half) {
                    let inv = world.get_or_init_tile_inventory_in_dim(wdim, pos, 27);
                    inv[idx] = value;
                    world.mark_chunk_dirty_at(win.dimension, pos);
                }
            }
            OpenContainerKind::EnderChest(_) => {
                if slot < player.ender_chest.len() {
                    player.ender_chest[slot] = value;
                }
            }
            OpenContainerKind::TileBlock(pos) => {
                let pos_copy = *pos;
                let upper_len = win.upper_len;
                let inv = world.get_or_init_tile_inventory_in_dim(wdim, pos_copy, upper_len);
                inv[slot] = value;
                world.mark_chunk_dirty_at(win.dimension, pos_copy);
            }
            OpenContainerKind::CraftingTable { slots, .. }
            | OpenContainerKind::EnchantingTable { slots, .. }
            | OpenContainerKind::Anvil { slots, .. }
            | OpenContainerKind::Beacon { slots, .. }
            | OpenContainerKind::Villager { slots, .. } => {
                if slot < slots.len() {
                    slots[slot] = value;
                }
            }
            OpenContainerKind::Vehicle(veid) => {
                if let Some(v) = world.vehicles.iter_mut().find(|v| v.entity_id == *veid)
                    && slot < v.inventory.len()
                {
                    v.inventory[slot] = value;
                }
            }
            OpenContainerKind::Horse { entity_id } => {
                let inv = world
                    .horse_inventories
                    .entry(*entity_id)
                    .or_insert_with(|| vec![None; 2]);
                if slot < inv.len() {
                    inv[slot] = value;
                }
            }
        }
    } else {
        let player_rel = slot - win.upper_len;
        if player_rel < 36 {
            player.inventory[9 + player_rel] = value;
        }
    }
}

pub(crate) fn total_window_slots(player: &ConnectedPlayer, window_id: u8) -> Option<usize> {
    if window_id == 0 {
        if player.open_window.is_none() {
            Some(PLAYER_INVENTORY_SLOTS)
        } else {
            None
        }
    } else {
        player.open_window
            .as_ref()
            .filter(|w| w.window_id == window_id)
            .map(|w| w.upper_len + 36)
    }
}

/// Vanilla 1.8.9 player armor slot index (`5` = helmet, `6` = chestplate, `7` = leggings, `8` = boots)
/// for manual placement (`ContainerPlayer.java:37-45`: includes Pumpkins `86` and Skulls `397` in slot `5`).
pub(crate) fn armor_slot_for_item(item_id: i16) -> Option<usize> {
    if is_helmet(item_id) || matches!(item_id, 86 | 397) {
        Some(5)
    } else if is_chestplate(item_id) {
        Some(6)
    } else if is_leggings(item_id) {
        Some(7)
    } else if is_boots(item_id) {
        Some(8)
    } else {
        None
    }
}

/// Vanilla 1.8.9 `ContainerPlayer.transferStackInSlot` (`ContainerPlayer.java:107-111`):
/// shift-click auto-equip ONLY applies to `ItemArmor` (NEVER Pumpkins `86` or Skulls `397`!).
pub(crate) fn shift_click_armor_slot_for_item(item_id: i16) -> Option<usize> {
    if is_helmet(item_id) {
        Some(5)
    } else if is_chestplate(item_id) {
        Some(6)
    } else if is_leggings(item_id) {
        Some(7)
    } else if is_boots(item_id) {
        Some(8)
    } else {
        None
    }
}

/// Vanilla 1.8.9 `Item.isPotionIngredient` check for Brewing Stand top ingredient slot (`3`).
pub(crate) fn is_brewing_ingredient_item(item_id: i16, damage: i16) -> bool {
    potion_ingredient_formula(item_id, damage).is_some()
}

/// Enforce vanilla slot acceptance & max-stack limits for player armor, output slots, and special containers
/// (Crafting Table, Furnace, Enchanting Table, Brewing Stand, Beacon, Anvil, Villager, Horse).
pub(crate) fn window_slot_limit(
    player: &ConnectedPlayer,
    world: &mut ServerWorld,
    window_id: u8,
    slot: usize,
    item: &ItemStack,
) -> (bool, u8) {
    let default_max = max_stack_size(item.item_id).max(1);
    if window_id == 0 {
        return match slot {
            0 => (false, 0), // 2x2 craft output is take-only
            5..=8 => (armor_slot_for_item(item.item_id) == Some(slot), 1),
            _ => (true, default_max),
        };
    }
    let Some(win) = player.open_window.as_ref() else {
        return (true, default_max);
    };
    if win.window_id != window_id || slot >= win.upper_len {
        return (true, default_max);
    }
    match &win.kind {
        OpenContainerKind::CraftingTable { .. } => {
            if slot == 0 {
                (false, 0)
            } else {
                (true, default_max)
            }
        }
        OpenContainerKind::Anvil { .. } | OpenContainerKind::Villager { .. } => {
            if slot == 2 {
                (false, 0)
            } else {
                (true, default_max)
            }
        }
        OpenContainerKind::EnchantingTable { .. } => match slot {
            0 => (true, 1),
            1 => (item.item_id == 351 && item.damage == 4, default_max),
            _ => (false, 0),
        },
        OpenContainerKind::Beacon { .. } => {
            (matches!(item.item_id, 264 | 265 | 266 | 388), 1)
        }
        OpenContainerKind::Horse { entity_id } => match slot {
            0 => (item.item_id == 329, 1),
            1 => {
                // Vanilla `EntityHorse.canWearArmor()` (`EntityHorse.java:729-731`): only Type 0 (regular Horse) wears armor!
                let can_wear_armor = world
                    .mobs
                    .iter()
                    .find(|m| m.entity_id == *entity_id && m.mob_type == 100)
                    .is_some_and(|m| m.cat_type == 0);
                (can_wear_armor && matches!(item.item_id, 417..=419), 1)
            }
            _ => (true, default_max),
        },
        OpenContainerKind::TileBlock(block_pos) => {
            let block_id = world.get_block_in_dim(i32::from(win.dimension), *block_pos) >> 4;
            match block_id {
                61 | 62 => match slot {
                    2 => (false, 0), // Furnace output is take-only
                    1 => {
                        if item.item_id == 325 {
                            (true, 1) // Vanilla `SlotFurnaceFuel.getItemStackLimit`: empty bucket limit = 1!
                        } else {
                            (furnace_fuel_burn_time(item.item_id) > 0, default_max)
                        }
                    }
                    _ => (true, default_max),
                },
                117 => match slot {
                    0..=2 => (matches!(item.item_id, 373 | 374), 1),
                    3 => (is_brewing_ingredient_item(item.item_id, item.damage), default_max),
                    _ => (false, 0),
                },
                _ => (true, default_max),
            }
        }
        _ => (true, default_max),
    }
}

pub(crate) fn quick_move_into_range_ex(
    player: &mut ConnectedPlayer,
    world: &mut ServerWorld,
    window_id: u8,
    mut stack: ItemStack,
    range: std::ops::Range<usize>,
    reverse: bool,
    respect_slot_limit: bool,
) -> Option<ItemStack> {
    let indices: Vec<usize> = if reverse {
        range.rev().collect()
    } else {
        range.collect()
    };
    let item_max = max_stack_size(stack.item_id).max(1);
    // Pass 1: merge into matching stacks
    for &idx in &indices {
        if stack.count == 0 {
            return None;
        }
        let (ok, raw_slot_max) = window_slot_limit(player, world, window_id, idx, &stack);
        let slot_max = if respect_slot_limit { raw_slot_max } else { item_max };
        if !ok || slot_max == 0 {
            continue;
        }
        if let Some(mut existing) = get_window_slot(player, world, window_id, idx)
            && stacks_can_merge(&existing, &stack)
            && existing.count < slot_max
        {
            let transfer = stack.count.min(slot_max - existing.count);
            existing.count += transfer;
            stack.count -= transfer;
            set_window_slot(player, world, window_id, idx, Some(existing));
        }
    }
    // Pass 2: fill first empty slot (`Container.java:438`: `break` immediately after placing!)
    for &idx in &indices {
        if stack.count == 0 {
            return None;
        }
        let (ok, raw_slot_max) = window_slot_limit(player, world, window_id, idx, &stack);
        let slot_max = if respect_slot_limit { raw_slot_max } else { item_max };
        if !ok || slot_max == 0 {
            continue;
        }
        if get_window_slot(player, world, window_id, idx).is_none() {
            let transfer = stack.count.min(slot_max);
            let mut placed = stack.clone();
            placed.count = transfer;
            set_window_slot(player, world, window_id, idx, Some(placed));
            stack.count -= transfer;
            break;
        }
    }
    if stack.count == 0 { None } else { Some(stack) }
}

pub(crate) fn quick_move_into_range_dir(
    player: &mut ConnectedPlayer,
    world: &mut ServerWorld,
    window_id: u8,
    stack: ItemStack,
    range: std::ops::Range<usize>,
    reverse: bool,
) -> Option<ItemStack> {
    quick_move_into_range_ex(player, world, window_id, stack, range, reverse, true)
}

pub(crate) fn quick_move_into_range(
    player: &mut ConnectedPlayer,
    world: &mut ServerWorld,
    window_id: u8,
    stack: ItemStack,
    range: std::ops::Range<usize>,
) -> Option<ItemStack> {
    quick_move_into_range_dir(player, world, window_id, stack, range, false)
}

/// Vanilla 1.8.9 `FurnaceRecipes.getSmeltingExperience` XP per smelted output item.
fn furnace_output_xp(item_id: i16, damage: i16) -> f32 {
    match (item_id, damage) {
        (264 | 266 | 388, _) => 1.0, // Diamond, Gold Ingot, Emerald
        (265 | 331, _) => 0.7,       // Iron Ingot, Redstone
        (172 | 320 | 350 | 364 | 366 | 393 | 412 | 424, _) => 0.35, // Hardened Clay, Cooked foods
        (336, _) => 0.3,             // Brick
        (351, 2 | 4) | (406, _) => 0.2, // Cactus Green, Lapis, Nether Quartz
        (19, 0) | (263, 1) => 0.15,  // Dry Sponge, Charcoal
        (1 | 20 | 263 | 405, _) | (98, 2) => 0.1, // Stone, Glass, Coal, Nether Brick, Cracked Stone Bricks
        _ => 0.0,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_click_window(
    conn_id: u64,
    window_id: u8,
    slot: i16,
    button: i8,
    action_number: i16,
    mode: i8,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let mut dropped_items: Vec<ItemStack> = Vec::new();
    let mut stopped_using = false;
    let mut anvil_used: Option<(i32, BlockPos, u8)> = None;
    let mut villager_xp_spawns: Vec<(i32, f64, f64, f64, i16)> = Vec::new();
    let mut furnace_xp_spawn: Option<(i32, f64, f64, f64, i16)> = None;
    let mut shared_upper_deltas: Vec<(usize, Option<ItemStack>)> = Vec::new();

    if let Some(p) = players.get_mut(&conn_id) {
        let Some(total_slots) = total_window_slots(p, window_id) else {
            if p.gamemode != 3 {
                p.send(pkt_confirm_transaction(window_id, action_number, false));
                // Vanilla `NetHandlerPlayServer.java:823-832`: resync active container with
                // `S30 WindowItems` + `S2F(-1, -1, cursor)` on rejected/mismatched clicks.
                if let Some(ref win) = p.open_window {
                    let wid = win.window_id;
                    let items = collect_open_window_items(p, world);
                    p.send(pkt_window_items(wid, &items));
                } else {
                    p.send(pkt_window_items(0, &p.inventory));
                }
                p.send(pkt_set_slot(-1, -1, p.cursor.as_ref()));
            }
            return;
        };

        // Exact vanilla `NetHandlerPlayServer.processClickWindow` (`NetHandlerPlayServer.java:805-813`):
        // Spectator mode (`gamemode == 3`) resyncs window items (`S30`) without mutating slots.
        if p.gamemode == 3 {
            let items = if window_id == 0 {
                p.inventory.clone()
            } else {
                collect_open_window_items(p, world)
            };
            p.send(pkt_window_items(window_id, &items));
            p.send(pkt_set_slot(-1, -1, p.cursor.as_ref()));
            return;
        }

        let upper_len = if window_id == 0 {
            0
        } else {
            p.open_window.as_ref().map(|w| w.upper_len).unwrap_or(0)
        };

        // Snapshot container slots & cursor before executing click so we emit exact vanilla
        // incremental `S2F SetSlot` deltas (`Container.detectAndSendChanges`) instead of flooding `S30`.
        let using_before = p.item_use_start_tick.and_then(|_| p.held_item().cloned());
        let prev_cursor = p.cursor.clone();
        let prev_items: Vec<Option<ItemStack>> = if window_id == 0 {
            p.inventory.clone()
        } else {
            collect_open_window_items(p, world)
        };

        // Snapshot Furnace output slot (`slot == 2`) AND input slot (`slot == 0`) BEFORE any click (including Mode 6 double-click!).
        let furnace_key: Option<(i8, BlockPos)> = if window_id != 0 {
            p.open_window.as_ref().and_then(|win| {
                if let OpenContainerKind::TileBlock(block_pos) = win.kind
                    && matches!(world.get_block_in_dim(i32::from(win.dimension), block_pos) >> 4, 61 | 62)
                {
                    Some((win.dimension, block_pos))
                } else {
                    None
                }
            })
        } else {
            None
        };
        let is_brewing_stand_window = if window_id != 0 {
            p.open_window.as_ref().is_some_and(|win| {
                matches!(
                    win.kind,
                    OpenContainerKind::TileBlock(block_pos)
                        if (world.get_block_in_dim(i32::from(win.dimension), block_pos) >> 4) == 117
                )
            })
        } else {
            false
        };
        let furnace_input_before: Option<(i16, i16, Option<NbtCompound>)> = furnace_key.and_then(|_| {
            get_window_slot(p, world, window_id, 0).map(|st| (st.item_id, st.damage, st.nbt))
        });
        let furnace_before: Option<(i16, i16, u8)> = furnace_key.and_then(|_| {
            get_window_slot(p, world, window_id, 2)
                .map(|st| (st.item_id, st.damage, st.count))
        });

        let slot_can_take_stack = |player: &ConnectedPlayer, wid: u8, sidx: usize| -> bool {
            if wid != 0
                && sidx == 2
                && let Some(ref win) = player.open_window
                && let OpenContainerKind::Anvil { level_cost, .. } = win.kind
            {
                level_cost > 0
                    && (player.gamemode == 1
                        || (level_cost < 40 && player.xp_level >= i32::from(level_cost)))
            } else {
                true
            }
        };
        let maybe_grant_brewing_potion =
            |player: &mut ConnectedPlayer, sidx: usize, stack: &ItemStack| {
                if is_brewing_stand_window && sidx < 3 && stack.item_id == 373 && stack.damage > 0 {
                    grant_achievement(player, "achievement.potion");
                }
            };

        // Detect special output-slot clicks (Player 2x2 craft slot 0, CraftingTable slot 0,
        // Anvil slot 2, Villager trade slot 2).
        enum OutputKind {
            Craft2x2,
            Craft3x3,
            Anvil,
            Villager,
        }
        let output_kind: Option<OutputKind> = if window_id == 0 && slot == 0 {
            Some(OutputKind::Craft2x2)
        } else if window_id != 0 {
            match p.open_window.as_ref().map(|w| &w.kind) {
                Some(OpenContainerKind::CraftingTable { .. }) if slot == 0 => {
                    Some(OutputKind::Craft3x3)
                }
                Some(OpenContainerKind::Anvil { .. }) if slot == 2 => Some(OutputKind::Anvil),
                Some(OpenContainerKind::Villager { .. }) if slot == 2 => {
                    Some(OutputKind::Villager)
                }
                _ => None,
            }
        } else {
            None
        };

        // Exact vanilla `Container.slotClick` (`Container.java:94-345`):
        // 1. Mode 5 QuickCraft drag state machine runs first across all slots.
        // 2. Any non-Mode-5 click while dragging resets drag state and returns without executing the click.
        // 3. Mode 3 (Creative clone) & Mode 6 (PickupAll) apply cleanly to output slots as well.
        if mode == 5 {
            let prev_event: i8 = if p.drag_mode.is_some() { 1 } else { 0 };
            let event = button & 3;
            let drag_btn = (button >> 2) & 3;
            if (prev_event != 1 || event != 2) && prev_event != event {
                p.drag_mode = None;
                p.drag_slots.clear();
            } else if p.cursor.is_none() {
                p.drag_mode = None;
                p.drag_slots.clear();
            } else if event == 0 {
                // Start drag (0=LMB even split, 1=RMB 1-per-slot, 2=Creative MMB max stack)
                if drag_btn == 0 || drag_btn == 1 || (drag_btn == 2 && p.gamemode == 1) {
                    p.drag_mode = Some(drag_btn);
                    p.drag_slots.clear();
                } else {
                    p.drag_mode = None;
                    p.drag_slots.clear();
                }
            } else if event == 1 {
                // Add dragged slot (`Container.java:109-117, 473-481`):
                // allow `ex.count <= lim` (NOT `<`) and require `cur.count > drag_slots.len()` for all modes.
                if slot >= 0
                    && (slot as usize) < total_slots
                    && let Some(ref cur) = p.cursor
                {
                    let sidx = slot as usize;
                    let (allowed, lim) = window_slot_limit(p, world, window_id, sidx, cur);
                    let compatible = match get_window_slot(p, world, window_id, sidx) {
                        None => true,
                        Some(ref ex) => stacks_can_merge(ex, cur) && ex.count <= lim,
                    };
                    if allowed
                        && lim > 0
                        && compatible
                        && usize::from(cur.count) > p.drag_slots.len()
                        && !p.drag_slots.contains(&sidx)
                    {
                        p.drag_slots.push(sidx);
                    }
                }
            } else if event == 2 {
                // End drag & distribute cursor stack (`Container.java:118-153`).
                if let Some(dmode) = p.drag_mode.take() {
                    let slots_vec = std::mem::take(&mut p.drag_slots);
                    if !slots_vec.is_empty()
                        && let Some(mut cur) = p.cursor.take()
                    {
                        let n = slots_vec.len();
                        let orig_count = cur.count;
                        let max_sz = max_stack_size(cur.item_id).max(1);
                        let mut remaining = i32::from(orig_count);
                        for sidx in slots_vec {
                            let (allowed, lim) =
                                window_slot_limit(p, world, window_id, sidx, &cur);
                            if !allowed || lim == 0 || usize::from(orig_count) < n {
                                continue;
                            }
                            let existing = get_window_slot(p, world, window_id, sidx);
                            let compatible = match &existing {
                                None => true,
                                Some(ex) => stacks_can_merge(ex, &cur) && ex.count <= lim,
                            };
                            if !compatible {
                                continue;
                            }
                            let existing_cnt =
                                existing.as_ref().map(|e| i32::from(e.count)).unwrap_or(0);
                            let add = match dmode {
                                // Exact vanilla `Container.computeStackSize`:
                                0 => i32::from(orig_count) / (n as i32),
                                1 => 1,
                                2 => i32::from(max_sz),
                                _ => 0,
                            };
                            let new_cnt = (existing_cnt + add)
                                .min(i32::from(max_sz))
                                .min(i32::from(lim));
                            remaining -= new_cnt - existing_cnt;
                            if new_cnt > 0 {
                                let mut placed = cur.clone();
                                placed.count = new_cnt as u8;
                                set_window_slot(p, world, window_id, sidx, Some(placed));
                            }
                        }
                        if remaining > 0 {
                            cur.count = remaining as u8;
                            p.cursor = Some(cur);
                        } else {
                            p.cursor = None;
                        }
                    }
                }
            } else {
                p.drag_mode = None;
                p.drag_slots.clear();
            }
        } else if p.drag_mode.is_some() {
            // Exact vanilla `Container.java:157-158`: non-Mode-5 click while dragging resets drag and returns!
            p.drag_mode = None;
            p.drag_slots.clear();
        } else if mode == 3 {
            // Exact vanilla `Container.java:300-306`: Creative middle-click clone works on ALL slots
            // (including Player 2x2 slot 0, CraftingTable slot 0, Anvil slot 2, Villager slot 2)
            // without consuming inputs!
            if p.gamemode == 1
                && p.cursor.is_none()
                && slot >= 0
                && (slot as usize) < total_slots
                && let Some(mut st) = get_window_slot(p, world, window_id, slot as usize)
            {
                st.count = max_stack_size(st.item_id).max(1);
                p.cursor = Some(st);
            }
        } else if mode == 6 {
            // Exact vanilla `Container.java:314-343`: Double-click PickupAll triggers when clicking any
            // empty OR untakeable slot (including output slots!), iterates in reverse for `button != 0`,
            // and excludes ONLY `ContainerPlayer` slot 0 & `ContainerWorkbench` slot 0 (`canMergeSlot`).
            let can_trigger = slot >= 0
                && (slot as usize) < total_slots
                && (get_window_slot(p, world, window_id, slot as usize).is_none()
                    || !slot_can_take_stack(p, window_id, slot as usize));
            if can_trigger && let Some(mut cur) = p.cursor.take() {
                let max_sz = max_stack_size(cur.item_id).max(1);
                let indices: Vec<usize> = if button != 0 {
                    (0..total_slots).rev().collect()
                } else {
                    (0..total_slots).collect()
                };
                for pass in 0..2u8 {
                    for &idx in &indices {
                        if cur.count >= max_sz {
                            break;
                        }
                        let excluded_craft_result = if window_id == 0 {
                            idx == 0
                        } else {
                            matches!(
                                p.open_window.as_ref().map(|w| &w.kind),
                                Some(OpenContainerKind::CraftingTable { .. })
                            ) && idx == 0
                        };
                        if excluded_craft_result || !slot_can_take_stack(p, window_id, idx) {
                            continue;
                        }
                        if let Some(mut st) = get_window_slot(p, world, window_id, idx)
                            && stacks_can_merge(&cur, &st)
                            && st.count <= max_sz
                            && (pass == 1 || st.count != max_sz)
                        {
                            let take = st.count.min(max_sz - cur.count);
                            cur.count += take;
                            if window_id != 0
                                && idx == 2
                                && let Some((cost, apos)) = p.open_window.as_ref().and_then(|w| {
                                    if let OpenContainerKind::Anvil {
                                        level_cost, pos, ..
                                    } = w.kind
                                    {
                                        Some((level_cost, pos))
                                    } else {
                                        None
                                    }
                                })
                            {
                                if p.gamemode != 1 && cost > 0 {
                                    add_player_xp_levels(p, -i32::from(cost));
                                }
                                consume_anvil_inputs(p);
                                anvil_used = Some((p.dimension, apos, p.gamemode));
                            } else if window_id != 0
                                && idx == 2
                                && matches!(
                                    p.open_window.as_ref().map(|w| &w.kind),
                                    Some(OpenContainerKind::Villager { .. })
                                )
                            {
                                if let Some(xp_info) = consume_villager_trade_inputs(p, world) {
                                    villager_xp_spawns.push(xp_info);
                                }
                                refresh_window_logic(p, world, window_id);
                                if let Some(ref win) = p.open_window
                                    && let OpenContainerKind::Villager { ref offers, .. } = win.kind
                                {
                                    p.send(pkt_trade_list(i32::from(window_id), offers));
                                }
                            } else if is_brewing_stand_window && idx < 4 {
                                // `TileEntityBrewingStand.decrStackSize` clears the whole slot!
                                set_window_slot(p, world, window_id, idx, None);
                                maybe_grant_brewing_potion(p, idx, &st);
                            } else {
                                st.count -= take;
                                set_window_slot(
                                    p,
                                    world,
                                    window_id,
                                    idx,
                                    if st.count > 0 { Some(st) } else { None },
                                );
                            }
                        }
                    }
                }
                p.cursor = Some(cur);
            }
        } else if (mode == 0 || mode == 1) && (button == 0 || button == 1) && slot == -999 {
            // Exact vanilla `Container.java:159-174`: BOTH Mode 0 and Mode 1 drop cursor when `slot == -999`!
            if let Some(mut cursor) = p.cursor.take() {
                p.add_stat("stat.drop", 1);
                if button == 0 || cursor.count <= 1 {
                    dropped_items.push(cursor);
                } else {
                    cursor.count -= 1;
                    let mut one = cursor.clone();
                    one.count = 1;
                    p.cursor = Some(cursor);
                    dropped_items.push(one);
                }
            }
        } else if let Some(okind) = output_kind {
            match okind {
                OutputKind::Craft2x2 | OutputKind::Craft3x3 => {
                    let is_2x2 = matches!(okind, OutputKind::Craft2x2);
                    let ing_range = if is_2x2 { 1..5 } else { 1..10 };
                    let player_dest = if is_2x2 { 9..45 } else { upper_len..upper_len + 36 };
                    let hotbar_base = if is_2x2 { 36 } else { upper_len + 27 };
                    match mode {
                        0 if button == 0 || button == 1 => {
                            if let Some(mut out) = get_window_slot(p, world, window_id, 0) {
                                let is_scaling_map = is_map_scaling_stack(&out);
                                let can_take = match &p.cursor {
                                    None => true,
                                    Some(cur) if !is_scaling_map => {
                                        stacks_can_merge(cur, &out)
                                            && cur.count + out.count
                                                <= max_stack_size(cur.item_id).max(1)
                                    }
                                    Some(_) => false,
                                };
                                if can_take {
                                    let crafted_id = out.item_id;
                                    let crafted_dmg = out.damage;
                                    let crafted_cnt = out.count;
                                    finalize_crafted_item(&mut out, p.dimension, world);
                                    match &mut p.cursor {
                                        None => p.cursor = Some(out),
                                        Some(cur) => cur.count += out.count,
                                    }
                                    consume_crafting_ingredients(
                                        p,
                                        world,
                                        window_id,
                                        ing_range,
                                        &mut dropped_items,
                                    );
                                    grant_crafted_item_achievement(
                                        p,
                                        crafted_id,
                                        crafted_dmg,
                                        crafted_cnt,
                                    );
                                }
                            }
                        }
                        1 if button == 0 || button == 1 => {
                            let mut first_item_id: Option<i16> = None;
                            for _ in 0..64 {
                                let Some(mut out) = get_window_slot(p, world, window_id, 0) else {
                                    break;
                                };
                                if let Some(expected_id) = first_item_id {
                                    if out.item_id != expected_id {
                                        break;
                                    }
                                } else {
                                    first_item_id = Some(out.item_id);
                                }
                                let is_scaling_map = is_map_scaling_stack(&out);
                                if is_scaling_map
                                    && !player_dest
                                        .clone()
                                        .any(|i| get_window_slot(p, world, window_id, i).is_none())
                                {
                                    break;
                                }
                                let crafted_id = out.item_id;
                                let crafted_dmg = out.damage;
                                let orig_count = out.count;
                                finalize_crafted_item(&mut out, p.dimension, world);
                                // Exact vanilla `ContainerWorkbench.java:74-101` / `ContainerPlayer.java:94-134`:
                                // allow partial-fit output shift-clicks (any transferred count > 0 succeeds).
                                let leftover = quick_move_into_range_dir(
                                    p,
                                    world,
                                    window_id,
                                    out,
                                    player_dest.clone(),
                                    true,
                                );
                                let rem_count = leftover.as_ref().map(|s| s.count).unwrap_or(0);
                                if rem_count >= orig_count {
                                    break;
                                }
                                consume_crafting_ingredients(
                                    p,
                                    world,
                                    window_id,
                                    ing_range.clone(),
                                    &mut dropped_items,
                                );
                                grant_crafted_item_achievement(
                                    p,
                                    crafted_id,
                                    crafted_dmg,
                                    orig_count.saturating_sub(rem_count),
                                );
                                refresh_window_logic(p, world, window_id);
                                if rem_count > 0 {
                                    break;
                                }
                            }
                        }
                        // Mode 2: Hotbar key 1..=9 (`Container.java:269-299`: no empty-cursor check;
                        // if hotbar slot is occupied and inventory has an empty slot, merge bumped hotbar item
                        // via `addItemStackToInventory` before placing in empty slot).
                        2 if (0..=8).contains(&button) => {
                            let hb_slot = hotbar_base + button as usize;
                            if let Some(mut out) = get_window_slot(p, world, window_id, 0) {
                                let crafted_id = out.item_id;
                                let crafted_dmg = out.damage;
                                let crafted_cnt = out.count;
                                let hb_cur = get_window_slot(p, world, window_id, hb_slot);
                                if let Some(mut existing) = hb_cur {
                                    let has_empty = (36..45usize)
                                        .chain(9..36usize)
                                        .any(|i| p.inventory[i].is_none());
                                    if has_empty {
                                        finalize_crafted_item(&mut out, p.dimension, world);
                                        set_window_slot(p, world, window_id, hb_slot, Some(out));
                                        let _ = try_insert_into_player_inventory(p, &mut existing);
                                        consume_crafting_ingredients(
                                            p,
                                            world,
                                            window_id,
                                            ing_range,
                                            &mut dropped_items,
                                        );
                                        grant_crafted_item_achievement(
                                            p,
                                            crafted_id,
                                            crafted_dmg,
                                            crafted_cnt,
                                        );
                                    }
                                } else {
                                    finalize_crafted_item(&mut out, p.dimension, world);
                                    set_window_slot(p, world, window_id, hb_slot, Some(out));
                                    consume_crafting_ingredients(
                                        p,
                                        world,
                                        window_id,
                                        ing_range,
                                        &mut dropped_items,
                                    );
                                    grant_crafted_item_achievement(
                                        p,
                                        crafted_id,
                                        crafted_dmg,
                                        crafted_cnt,
                                    );
                                }
                            }
                        }
                        4 if p.cursor.is_none() => {
                            if let Some(mut out) = get_window_slot(p, world, window_id, 0) {
                                let crafted_id = out.item_id;
                                let crafted_dmg = out.damage;
                                let crafted_cnt = out.count;
                                finalize_crafted_item(&mut out, p.dimension, world);
                                dropped_items.push(out);
                                consume_crafting_ingredients(
                                    p,
                                    world,
                                    window_id,
                                    ing_range,
                                    &mut dropped_items,
                                );
                                grant_crafted_item_achievement(
                                    p,
                                    crafted_id,
                                    crafted_dmg,
                                    crafted_cnt,
                                );
                            }
                        }
                        _ => {}
                    }
                }
                OutputKind::Anvil => {
                    let (cost, apos) = match p.open_window.as_ref().map(|w| &w.kind) {
                        Some(OpenContainerKind::Anvil {
                            level_cost, pos, ..
                        }) => (*level_cost, *pos),
                        _ => (0, BlockPos::new(0, 0, 0)),
                    };
                    // Anvil Survival cost >= 40 is "Too Expensive!" (C-P1-6)
                    let affordable = slot_can_take_stack(p, window_id, 2);
                    if affordable
                        && let Some(out) = get_window_slot(p, world, window_id, 2)
                    {
                        let took = match mode {
                            0 if button == 0 || button == 1 => {
                                let can_take = match &p.cursor {
                                    None => true,
                                    Some(cur) => {
                                        stacks_can_merge(cur, &out)
                                            && cur.count + out.count
                                                <= max_stack_size(cur.item_id).max(1)
                                    }
                                };
                                if can_take {
                                    match &mut p.cursor {
                                        None => p.cursor = Some(out),
                                        Some(cur) => cur.count += out.count,
                                    }
                                    true
                                } else {
                                    false
                                }
                            }
                            1 if button == 0 || button == 1 => {
                                let orig_count = out.count;
                                let leftover = quick_move_into_range_dir(
                                    p,
                                    world,
                                    window_id,
                                    out,
                                    upper_len..upper_len + 36,
                                    true,
                                );
                                leftover.as_ref().map(|s| s.count).unwrap_or(0) < orig_count
                            }
                            2 if (0..=8).contains(&button) => {
                                let hb_slot = upper_len + 27 + button as usize;
                                if let Some(mut existing) =
                                    get_window_slot(p, world, window_id, hb_slot)
                                {
                                    let has_empty = (36..45usize)
                                        .chain(9..36usize)
                                        .any(|i| p.inventory[i].is_none());
                                    if has_empty {
                                        set_window_slot(p, world, window_id, hb_slot, Some(out));
                                        let _ = try_insert_into_player_inventory(p, &mut existing);
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    set_window_slot(p, world, window_id, hb_slot, Some(out));
                                    true
                                }
                            }
                            4 if p.cursor.is_none() => {
                                dropped_items.push(out);
                                true
                            }
                            _ => false,
                        };
                        if took {
                            if p.gamemode != 1 && cost > 0 {
                                add_player_xp_levels(p, -i32::from(cost));
                            }
                            consume_anvil_inputs(p);
                            anvil_used = Some((p.dimension, apos, p.gamemode));
                        }
                    }
                }
                OutputKind::Villager => {
                    let tries = if mode == 1 { 64 } else { 1 };
                    for _ in 0..tries {
                        let Some(out) = get_window_slot(p, world, window_id, 2) else {
                            break;
                        };
                        let mut partial_fit = false;
                        let took = match mode {
                            0 if button == 0 || button == 1 => {
                                let can_take = match &p.cursor {
                                    None => true,
                                    Some(cur) => {
                                        stacks_can_merge(cur, &out)
                                            && cur.count + out.count
                                                <= max_stack_size(cur.item_id).max(1)
                                    }
                                };
                                if can_take {
                                    match &mut p.cursor {
                                        None => p.cursor = Some(out),
                                        Some(cur) => cur.count += out.count,
                                    }
                                    true
                                } else {
                                    false
                                }
                            }
                            1 if button == 0 || button == 1 => {
                                let orig_count = out.count;
                                let leftover = quick_move_into_range_dir(
                                    p,
                                    world,
                                    window_id,
                                    out,
                                    upper_len..upper_len + 36,
                                    true,
                                );
                                let rem_count = leftover.as_ref().map(|s| s.count).unwrap_or(0);
                                partial_fit = rem_count > 0;
                                rem_count < orig_count
                            }
                            2 if (0..=8).contains(&button) => {
                                let hb_slot = upper_len + 27 + button as usize;
                                if let Some(mut existing) =
                                    get_window_slot(p, world, window_id, hb_slot)
                                {
                                    let has_empty = (36..45usize)
                                        .chain(9..36usize)
                                        .any(|i| p.inventory[i].is_none());
                                    if has_empty {
                                        set_window_slot(p, world, window_id, hb_slot, Some(out));
                                        let _ = try_insert_into_player_inventory(p, &mut existing);
                                        true
                                    } else {
                                        false
                                    }
                                } else {
                                    set_window_slot(p, world, window_id, hb_slot, Some(out));
                                    true
                                }
                            }
                            4 if p.cursor.is_none() => {
                                dropped_items.push(out);
                                true
                            }
                            _ => false,
                        };
                        if !took {
                            break;
                        }
                        if let Some(xp_info) = consume_villager_trade_inputs(p, world) {
                            villager_xp_spawns.push(xp_info);
                        }
                        refresh_window_logic(p, world, window_id);
                        // Resend S3F MC|TrList after each trade so client sees updated uses/locks (C-P2-1).
                        if let Some(ref win) = p.open_window
                            && let OpenContainerKind::Villager { ref offers, .. } = win.kind
                        {
                            p.send(pkt_trade_list(i32::from(window_id), offers));
                        }
                        if partial_fit {
                            break;
                        }
                    }
                }
            }
        } else {
            match mode {
                // Mode 0: Normal left/right click (pickup / place / split / swap)
                0 if button == 0 || button == 1 => {
                    if slot >= 0 && (slot as usize) < total_slots {
                        let sidx = slot as usize;
                        let slot_item = get_window_slot(p, world, window_id, sidx);
                        match (p.cursor.take(), slot_item) {
                            (None, Some(mut st)) => {
                                maybe_grant_brewing_potion(p, sidx, &st);
                                // Exact vanilla `TileEntityBrewingStand.decrStackSize` (`TileEntityBrewingStand.java:206-214`):
                                // Brewing Stand slots `0..4` always yield the FULL stack even on right-click (`button == 1`)!
                                if button == 1 && !(is_brewing_stand_window && sidx < 4) {
                                    let take = st.count.div_ceil(2);
                                    let remain = st.count - take;
                                    let mut picked = st.clone();
                                    picked.count = take;
                                    p.cursor = Some(picked);
                                    if remain > 0 {
                                        st.count = remain;
                                        set_window_slot(p, world, window_id, sidx, Some(st));
                                    } else {
                                        set_window_slot(p, world, window_id, sidx, None);
                                    }
                                } else {
                                    p.cursor = Some(st);
                                    set_window_slot(p, world, window_id, sidx, None);
                                }
                            }
                            (Some(mut cur), None) => {
                                let (allowed, slot_max) =
                                    window_slot_limit(p, world, window_id, sidx, &cur);
                                if !allowed || slot_max == 0 {
                                    p.cursor = Some(cur);
                                } else {
                                    let put = if button == 1 {
                                        1.min(slot_max)
                                    } else {
                                        cur.count.min(slot_max)
                                    };
                                    let mut placed = cur.clone();
                                    placed.count = put;
                                    set_window_slot(p, world, window_id, sidx, Some(placed));
                                    if cur.count > put {
                                        cur.count -= put;
                                        p.cursor = Some(cur);
                                    }
                                }
                            }
                            (Some(mut cur), Some(mut st)) => {
                                let (allowed, slot_max) =
                                    window_slot_limit(p, world, window_id, sidx, &cur);
                                if !allowed || slot_max == 0 {
                                    // Vanilla `Container.java:249-263`: clicking a take-only output slot (e.g. Furnace slot 2)
                                    // with a matching cursor picks up the slot into the cursor!
                                    let max_cur = max_stack_size(cur.item_id).max(1);
                                    if stacks_can_merge(&cur, &st)
                                        && cur.count.saturating_add(st.count) <= max_cur
                                    {
                                        cur.count += st.count;
                                        set_window_slot(p, world, window_id, sidx, None);
                                        maybe_grant_brewing_potion(p, sidx, &st);
                                    }
                                    p.cursor = Some(cur);
                                } else if stacks_can_merge(&cur, &st) {
                                    let room = slot_max.saturating_sub(st.count);
                                    let move_cnt =
                                        if button == 1 { 1.min(room) } else { cur.count.min(room) };
                                    st.count += move_cnt;
                                    cur.count -= move_cnt;
                                    set_window_slot(p, world, window_id, sidx, Some(st));
                                    if cur.count > 0 {
                                        p.cursor = Some(cur);
                                    }
                                } else if cur.count <= slot_max {
                                    // Different items: swap cursor and slot
                                    set_window_slot(p, world, window_id, sidx, Some(cur));
                                    p.cursor = Some(st);
                                } else {
                                    // Cursor stack exceeds slot max (e.g. >1 into single-item slot): keep cursor
                                    p.cursor = Some(cur);
                                }
                            }
                            (None, None) => {}
                        }
                    }
                }
                // Mode 1: Shift-click quick move (`Container.transferStackInSlot`)
                1 if button == 0 || button == 1 => {
                    if slot >= 0 && (slot as usize) < total_slots {
                        let sidx = slot as usize;
                        if let Some(mut st) = get_window_slot(p, world, window_id, sidx) {
                            let orig_snapshot = st.clone();
                            set_window_slot(p, world, window_id, sidx, None);
                            let leftover = if window_id == 0 {
                                // Vanilla `ContainerPlayer.java:107-111`: only `ItemArmor` auto-equips on shift-click
                                // (Pumpkins `86` and Skulls `397` do NOT auto-equip!).
                                if (9..45).contains(&sidx)
                                    && let Some(armor_slot) = shift_click_armor_slot_for_item(st.item_id)
                                    && get_window_slot(p, world, 0, armor_slot).is_none()
                                {
                                    let mut eq = st.clone();
                                    eq.count = 1;
                                    set_window_slot(p, world, 0, armor_slot, Some(eq));
                                    if st.count > 1 {
                                        st.count -= 1;
                                        Some(st)
                                    } else {
                                        None
                                    }
                                } else if (36..45).contains(&sidx) {
                                    quick_move_into_range(p, world, 0, st, 9..36)
                                } else if (9..36).contains(&sidx) {
                                    quick_move_into_range(p, world, 0, st, 36..45)
                                } else {
                                    quick_move_into_range(p, world, 0, st, 9..45)
                                }
                            } else if sidx < upper_len {
                                // Vanilla per-container `reverse` flag when moving from upper container -> player inv:
                                // `false` for Furnace inputs (0..2), Anvil inputs (0..2), Villager inputs (0..2),
                                // CraftingTable grid (1..10); `true` for Furnace output (2), Chests, Hoppers,
                                // Dispensers, Brewing, Enchanting, Beacon, Horse.
                                let reverse = match p.open_window.as_ref().map(|w| (w.dimension, &w.kind)) {
                                    Some((_, OpenContainerKind::CraftingTable { .. })) => sidx == 0,
                                    Some((_, OpenContainerKind::Anvil { .. }))
                                    | Some((_, OpenContainerKind::Villager { .. })) => sidx == 2,
                                    Some((wdim, OpenContainerKind::TileBlock(block_pos))) => {
                                        let block_id = world.get_block_in_dim(i32::from(wdim), *block_pos) >> 4;
                                        if block_id == 61 || block_id == 62 { sidx == 2 } else { true }
                                    }
                                    _ => true,
                                };
                                quick_move_into_range_dir(
                                    p,
                                    world,
                                    window_id,
                                    st,
                                    upper_len..upper_len + 36,
                                    reverse,
                                )
                            } else {
                                let in_main = sidx < upper_len + 27;
                                let fallback_range = if in_main {
                                    upper_len + 27..upper_len + 36
                                } else {
                                    upper_len..upper_len + 27
                                };
                                let is_enchanting = matches!(
                                    p.open_window.as_ref().map(|w| &w.kind),
                                    Some(OpenContainerKind::EnchantingTable { .. })
                                );
                                if is_enchanting && !(st.item_id == 351 && st.damage == 4) {
                                    // Exact vanilla `ContainerEnchantment.java:269-280`:
                                    // if slot 0 is occupied -> no-op; if `count == 1 && nbt.is_some()` copy with NBT;
                                    // otherwise place fresh 1-count stack WITHOUT NBT (stripping NBT on `count > 1`)!
                                    if get_window_slot(p, world, window_id, 0).is_none()
                                        && st.count >= 1
                                    {
                                        if st.nbt.is_some() && st.count == 1 {
                                            set_window_slot(p, world, window_id, 0, Some(st));
                                            None
                                        } else {
                                            set_window_slot(
                                                p,
                                                world,
                                                window_id,
                                                0,
                                                Some(ItemStack::new(st.item_id, 1, st.damage)),
                                            );
                                            st.count -= 1;
                                            if st.count > 0 { Some(st) } else { None }
                                        }
                                    } else {
                                        Some(st)
                                    }
                                } else if is_brewing_stand_window
                                    && !(is_brewing_ingredient_item(st.item_id, st.damage)
                                        && get_window_slot(p, world, window_id, 3).is_none())
                                    && matches!(st.item_id, 373 | 374)
                                {
                                    // Exact vanilla `ContainerBrewingStand.java:69-72` + `Container.mergeItemStack`:
                                    // shift-clicking stacked Glass Bottles (`374`) moves the whole stack into slot 0,
                                    // ignoring `Slot.getSlotStackLimit() == 1`!
                                    quick_move_into_range_ex(
                                        p,
                                        world,
                                        window_id,
                                        st,
                                        0..3,
                                        false,
                                        false,
                                    )
                                } else {
                                    let dest_range_opt: Option<std::ops::Range<usize>> =
                                        match p.open_window.as_ref().map(|w| (w.dimension, &w.kind)) {
                                            Some((_, OpenContainerKind::CraftingTable { .. }))
                                            | Some((_, OpenContainerKind::Villager { .. })) => {
                                                Some(fallback_range.clone())
                                            }
                                            Some((_, OpenContainerKind::Anvil { .. })) => Some(0..2),
                                            Some((_, OpenContainerKind::EnchantingTable { .. })) => {
                                                // Lapis `351:4` handled here (`ContainerEnchantment.java:264-267`)
                                                Some(1..2)
                                            }
                                            Some((_, OpenContainerKind::Beacon { .. })) => {
                                                if matches!(st.item_id, 264 | 265 | 266 | 388)
                                                    && st.count == 1
                                                    && get_window_slot(p, world, window_id, 0).is_none()
                                                {
                                                    Some(0..1)
                                                } else {
                                                    Some(fallback_range.clone())
                                                }
                                            }
                                            Some((_, OpenContainerKind::Horse { entity_id })) => {
                                                let can_wear_armor = world
                                                    .mobs
                                                    .iter()
                                                    .find(|m| m.entity_id == *entity_id && m.mob_type == 100)
                                                    .is_some_and(|m| m.cat_type == 0);
                                                if can_wear_armor
                                                    && matches!(st.item_id, 417..=419)
                                                    && get_window_slot(p, world, window_id, 1).is_none()
                                                {
                                                    Some(1..2)
                                                } else if st.item_id == 329
                                                    && get_window_slot(p, world, window_id, 0).is_none()
                                                {
                                                    Some(0..1)
                                                } else if upper_len > 2 {
                                                    Some(2..upper_len)
                                                } else {
                                                    // Exact vanilla `ContainerHorseInventory.java:73-75`:
                                                    // unchested Horse (`upper_len <= 2`) returns no-op (NO main<->hotbar fallback)!
                                                    None
                                                }
                                            }
                                            Some((wdim, OpenContainerKind::TileBlock(block_pos))) => {
                                                let block_id = world.get_block_in_dim(i32::from(wdim), *block_pos) >> 4;
                                                if block_id == 61 || block_id == 62 {
                                                    if furnace_smelt_result(st.item_id, st.damage).is_some() {
                                                        Some(0..1)
                                                    } else if furnace_fuel_burn_time(st.item_id) > 0 {
                                                        Some(1..2)
                                                    } else {
                                                        Some(fallback_range.clone())
                                                    }
                                                } else if block_id == 117 {
                                                    // Vanilla `ContainerBrewingStand.java:65`: ingredient slot 3 only when empty!
                                                    if is_brewing_ingredient_item(st.item_id, st.damage)
                                                        && get_window_slot(p, world, window_id, 3).is_none()
                                                    {
                                                        Some(3..4)
                                                    } else {
                                                        Some(fallback_range.clone())
                                                    }
                                                } else {
                                                    Some(0..upper_len)
                                                }
                                            }
                                            _ => Some(0..upper_len),
                                        };
                                    match dest_range_opt {
                                        Some(dest_range) => {
                                            quick_move_into_range(p, world, window_id, st, dest_range)
                                        }
                                        None => Some(st),
                                    }
                                }
                            };
                            let moved_any = leftover.as_ref().map(|s| s.count).unwrap_or(0)
                                < orig_snapshot.count;
                            if moved_any {
                                maybe_grant_brewing_potion(p, sidx, &orig_snapshot);
                            }
                            set_window_slot(p, world, window_id, sidx, leftover);
                        }
                    }
                }
                // Mode 2: Hotbar key swap (`Container.java:269-299`: no empty-cursor check;
                // checks `isItemValid` WITHOUT rejecting by `slot_limit`, and merges bumped hotbar
                // items via `addItemStackToInventory` before falling back to empty slot).
                2 => {
                    if slot >= 0 && (slot as usize) < total_slots && (0..=8).contains(&button) {
                        let sidx = slot as usize;
                        let hotbar_slot = if window_id == 0 {
                            36 + button as usize
                        } else {
                            upper_len + 27 + button as usize
                        };
                        if sidx != hotbar_slot {
                            let is_player_inv_slot = if window_id == 0 {
                                sidx >= 5
                            } else {
                                sidx >= upper_len
                            };
                            let a = get_window_slot(p, world, window_id, sidx);
                            let b = get_window_slot(p, world, window_id, hotbar_slot);
                            let b_valid_for_sidx = b.as_ref().is_none_or(|item| {
                                window_slot_limit(p, world, window_id, sidx, item).0
                            });
                            let can_direct =
                                b.is_none() || (is_player_inv_slot && b_valid_for_sidx);
                            if let Some(a_stack) = a {
                                if can_direct {
                                    maybe_grant_brewing_potion(p, sidx, &a_stack);
                                    set_window_slot(p, world, window_id, hotbar_slot, Some(a_stack));
                                    set_window_slot(p, world, window_id, sidx, b);
                                } else if let Some(mut b_stack) = b
                                    && (36..45usize)
                                        .chain(9..36usize)
                                        .any(|i| p.inventory[i].is_none())
                                {
                                    maybe_grant_brewing_potion(p, sidx, &a_stack);
                                    set_window_slot(p, world, window_id, hotbar_slot, Some(a_stack));
                                    let _ = try_insert_into_player_inventory(p, &mut b_stack);
                                    set_window_slot(p, world, window_id, sidx, None);
                                }
                            } else if b.is_some() && b_valid_for_sidx {
                                set_window_slot(p, world, window_id, hotbar_slot, None);
                                set_window_slot(p, world, window_id, sidx, b);
                            }
                        }
                    }
                }
                // Mode 4: Drop from slot (`Container.java:307-313`: `button == 0`: 1 item, `button != 0`: full stack;
                // `TileEntityBrewingStand.decrStackSize` always drops full stack for slots `0..4`).
                4 => {
                    if p.cursor.is_none()
                        && slot >= 0
                        && (slot as usize) < total_slots
                        && let Some(mut st) = get_window_slot(p, world, window_id, slot as usize)
                    {
                        let sidx = slot as usize;
                        maybe_grant_brewing_potion(p, sidx, &st);
                        if button != 0 || st.count <= 1 || (is_brewing_stand_window && sidx < 4) {
                            set_window_slot(p, world, window_id, sidx, None);
                            dropped_items.push(st);
                        } else {
                            st.count -= 1;
                            let mut one = st.clone();
                            one.count = 1;
                            set_window_slot(p, world, window_id, sidx, Some(st));
                            dropped_items.push(one);
                        }
                    }
                }
                _ => {}
            }
        }

        // Vanilla `TileEntityFurnace.setInventorySlotContents` (`TileEntityFurnace.java:81, 87-91`):
        // swapping Furnace input item (including NBT tag change) resets `cook_time = 0`!
        if let Some(fkey) = furnace_key {
            let input_after = get_window_slot(p, world, window_id, 0)
                .map(|st| (st.item_id, st.damage, st.nbt));
            if input_after != furnace_input_before
                && let Some(fst) = world.furnaces.get_mut(&fkey)
            {
                fst.cook_time = 0;
                p.send(pkt_window_property(window_id, 2, 0));
            }
        }

        // Compute Furnace output XP orbs if items were removed from slot 2 (`SlotFurnaceOutput.java:47-79`).
        if let Some((out_id, out_dmg, before_cnt)) = furnace_before {
            let after_cnt = get_window_slot(p, world, window_id, 2)
                .filter(|st| st.item_id == out_id && st.damage == out_dmg)
                .map(|st| st.count)
                .unwrap_or(0);
            let taken = before_cnt.saturating_sub(after_cnt);
            if taken > 0 {
                if out_id == 265 {
                    grant_achievement(p, "achievement.acquireIron");
                } else if out_id == 350 {
                    grant_achievement(p, "achievement.cookFish");
                }
                let xp_per = furnace_output_xp(out_id, out_dmg);
                if xp_per > 0.0 {
                    let total = f32::from(taken) * xp_per;
                    let mut xp_int = total.floor() as i32;
                    let frac = total - (xp_int as f32);
                    if frac > 0.0 && (world.rng.next_double() as f32) < frac {
                        xp_int += 1;
                    }
                    if xp_int > 0 {
                        furnace_xp_spawn = Some((
                            p.dimension,
                            p.x,
                            p.y + 0.5,
                            p.z + 0.5,
                            xp_int.min(i32::from(i16::MAX)) as i16,
                        ));
                    }
                }
            }
        }

        // Recompute live container outputs (crafting 2x2/3x3, enchanting costs, anvil, villager).
        refresh_window_logic(p, world, window_id);

        // Vanilla `NetHandlerPlayServer.processClickWindow` + `Container.detectAndSendChanges`:
        // Acknowledge with `S32 ConfirmTransaction(..., true)`, then emit incremental `S2F SetSlot`
        // ONLY for slots whose contents changed + `S2F SetSlot(-1, -1, cursor)` when cursor changed
        // (never flooding a full `S30 WindowItems` on successful clicks).
        p.send(pkt_confirm_transaction(window_id, action_number, true));
        let next_items: Vec<Option<ItemStack>> = if window_id == 0 {
            p.inventory.clone()
        } else {
            collect_open_window_items(p, world)
        };
        for (slot_idx, (before, after)) in prev_items.iter().zip(next_items.iter()).enumerate() {
            if before != after {
                p.send(pkt_set_slot(
                    window_id as i8,
                    slot_idx as i16,
                    after.as_ref(),
                ));
                if window_id != 0 && slot_idx < upper_len {
                    shared_upper_deltas.push((slot_idx, after.clone()));
                }
            }
        }
        if p.cursor != prev_cursor {
            p.send(pkt_set_slot(-1, -1, p.cursor.as_ref()));
        }
        // Swapping the stack in the selected slot cannot transfer a pending
        // block, meal or draw to the replacement, even without a C09 packet.
        if let Some(previous) = using_before
            && p.held_item() != Some(&previous)
        {
            p.item_use_start_tick = None;
            stopped_using = true;
        }
    }
    if stopped_using {
        sync_player_flags_now(conn_id, world, players);
    }

    // Anvil 12% block damage (`0->1->2->AIR`, `S28(1020/1021)` broadcast to dim, `ContainerRepair.java:77-88`).
    if let Some((adim, apos, gm)) = anvil_used {
        let cur_state = world.get_block_in_dim(adim, apos);
        let current_block_id = cur_state >> 4;
        if gm != 1 && current_block_id == 145 && world.rng.next_float() < 0.12_f32 {
            let facing = cur_state & 0x03;
            let dmg_stage = (cur_state >> 2) & 0x03;
            if dmg_stage + 1 > 2 {
                world.set_block_in_dim(adim, apos, block_states::AIR);
                broadcast_dim(players, adim, &pkt_block_change(apos, block_states::AIR));
                broadcast_effect_near(players, adim, 1020, apos, 0);
                tick_validate_open_windows(world, players, next_entity_id);
            } else {
                let next_state = (145 << 4) | ((dmg_stage + 1) << 2) | facing;
                world.set_block_in_dim(adim, apos, next_state);
                broadcast_dim(players, adim, &pkt_block_change(apos, next_state));
                broadcast_effect_near(players, adim, 1021, apos, 0);
            }
        } else {
            broadcast_effect_near(players, adim, 1021, apos, 0);
        }
    }

    if let Some((fdim, fx, fy, fz, xp_val)) = furnace_xp_spawn {
        // Exact vanilla `SlotFurnaceOutput.onCrafting` (`SlotFurnaceOutput.java:63-69`):
        // split furnace XP via `EntityXPOrb.getXPSplit`!
        let mut rem_xp = i32::from(xp_val);
        while rem_xp > 0 {
            let split = vanilla_xp_split(rem_xp);
            rem_xp -= split;
            spawn_xp_orb_in_dim(fdim, fx, fy, fz, split as i16, world, players, next_entity_id);
        }
    }

    for (vdim, vx, vy, vz, xp_val) in villager_xp_spawns {
        spawn_single_xp_orb_in_dim(vdim, vx, vy, vz, xp_val, world, players, next_entity_id);
        let pitch = 0.8 + world.rng.next_float() * 0.4;
        broadcast_sound_near(players, vdim, "mob.villager.yes", vx, vy, vz, 1.0, pitch);
    }

    for stack in dropped_items {
        spawn_dropped_item_from_player(conn_id, stack, world, players, next_entity_id);
    }

    // Resync S30 WindowItems to ALL other players viewing the same shared container!
    let shared_target: Option<(i8, Vec<BlockPos>, Option<i32>, Option<i32>)> = players
        .get(&conn_id)
        .and_then(|p| p.open_window.as_ref())
        .map(|win| match &win.kind {
            OpenContainerKind::Chest(bps) => (win.dimension, bps.clone(), None, None),
            OpenContainerKind::TileBlock(block_pos) => (win.dimension, vec![*block_pos], None, None),
            OpenContainerKind::Vehicle(veid) => (win.dimension, Vec::new(), Some(*veid), None),
            OpenContainerKind::Horse { entity_id } => {
                (win.dimension, Vec::new(), None, Some(*entity_id))
            }
            _ => (win.dimension, Vec::new(), None, None),
        });
    if let Some((sdim, ref sbps, sveid, sheid)) = shared_target
        && (!sbps.is_empty() || sveid.is_some() || sheid.is_some())
    {
        for (&other_id, other) in players.iter() {
            if other_id == conn_id {
                continue;
            }
            let Some(ref owin) = other.open_window else {
                continue;
            };
            if owin.dimension != sdim {
                continue;
            }
            let matches_shared = match &owin.kind {
                OpenContainerKind::Chest(obps) => obps.iter().any(|p| sbps.contains(p)),
                OpenContainerKind::TileBlock(obp) => sbps.contains(obp),
                OpenContainerKind::Vehicle(oveid) => sveid == Some(*oveid),
                OpenContainerKind::Horse { entity_id } => sheid == Some(*entity_id),
                _ => false,
            };
            if matches_shared && !shared_upper_deltas.is_empty() {
                for &(sidx, ref stack) in &shared_upper_deltas {
                    other.send(pkt_set_slot(
                        owin.window_id as i8,
                        sidx as i16,
                        stack.as_ref(),
                    ));
                }
            }
        }
    }

    // Notify adjacent Comparators & sync Brewing Stand bottle metadata when a tile container inventory changes (C-P1-11)!
    let (container_dim, container_positions): (i32, Vec<BlockPos>) = players
        .get(&conn_id)
        .and_then(|p| p.open_window.as_ref())
        .map(|win| {
            let d = i32::from(win.dimension);
            let bps = match &win.kind {
                OpenContainerKind::Chest(bps) => bps.clone(),
                OpenContainerKind::TileBlock(block_pos) => vec![*block_pos],
                _ => Vec::new(),
            };
            (d, bps)
        })
        .unwrap_or((0, Vec::new()));
    for cpos in container_positions {
        if (world.get_block_in_dim(container_dim, cpos) >> 4) == 117 {
            sync_brewing_stand_bottle_meta(container_dim, cpos, world, players);
        }
        propagate_redstone_in_dim(container_dim, cpos, world, players, next_entity_id);
    }
}
