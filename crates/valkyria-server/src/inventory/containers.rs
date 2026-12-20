use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_inventory::advanced_containers::{
    build_enchantment_list, fuel_burn_time, smelting_result,
};
use valkyria_nbt::combat_and_enchants::EnchantmentId;
use valkyria_nbt::commands_and_loot::JavaRandom;
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag, max_stack_size};
use valkyria_world::loot_tables::{LootTableKind, generate_chest_loot};

use crate::*;
// ============================================================================
// Live 20 TPS Furnace Smelting, Falling Sand/Gravel, Primed TNT, Fluids & Redstone
// ============================================================================

/// Vanilla 1.8.9 furnace smelting recipe table (`FurnaceRecipes.java`), delegated to `valkyria-inventory`.
pub(crate) fn furnace_smelt_result(item_id: i16, damage: i16) -> Option<(i16, i16)> {
    let lookup_id = if item_id == 74 { 73 } else { item_id };
    smelting_result(lookup_id, damage).map(|(out_id, out_dmg, _xp)| (out_id, out_dmg))
}

/// Vanilla 1.8.9 furnace fuel burn duration in ticks (`TileEntityFurnace.getItemBurnTime`), delegated to `valkyria-inventory`.
pub(crate) fn furnace_fuel_burn_time(item_id: i16) -> i16 {
    fuel_burn_time(item_id) as i16
}

pub(crate) fn furnace_can_smelt(inv: &[Option<ItemStack>]) -> Option<(i16, i16)> {
    let input = inv.first().and_then(|s| s.as_ref())?;
    let (out_id, out_dmg) = furnace_smelt_result(input.item_id, input.damage)?;
    match inv.get(2).and_then(|s| s.as_ref()) {
        None => Some((out_id, out_dmg)),
        Some(existing) => {
            if existing.item_id == out_id
                && existing.damage == out_dmg
                && existing.count < max_stack_size(out_id).max(1)
            {
                Some((out_id, out_dmg))
            } else {
                None
            }
        }
    }
}

pub(crate) fn tick_furnaces(world: &mut ServerWorld, players: &HashMap<u64, ConnectedPlayer>) {
    // Collect all known furnace positions (from world.furnaces + any tile_inventories on block 61/62).
    let mut positions: Vec<(i8, BlockPos)> = world.furnaces.keys().copied().collect();
    let tile_keys: Vec<(i8, BlockPos)> = world.tile_inventories.keys().copied().collect();
    for (dim, pos) in tile_keys {
        let block_id = world.get_block_in_dim(i32::from(dim), pos) >> 4;
        if (block_id == 61 || block_id == 62) && !positions.contains(&(dim, pos)) {
            positions.push((dim, pos));
        }
    }

    for (dim, pos) in positions {
        let key = (dim, pos);
        let dim_i32 = i32::from(dim);
        let cur_block = world.get_block_in_dim(dim_i32, pos);
        let current_block_id = cur_block >> 4;
        if current_block_id != 61 && current_block_id != 62 {
            world.furnaces.remove(&key);
            continue;
        }

        let prev_state = *world.furnaces.entry(key).or_default();
        let mut st = prev_state;
        if st.total_cook_time <= 0 {
            st.total_cook_time = 200;
        }
        let was_burning = st.burn_time > 0;
        let mut slots_changed = false;

        if st.burn_time > 0 {
            st.burn_time -= 1;
        }

        let inventory = world.get_or_init_tile_inventory_in_dim(i32::from(dim), pos, 3);
        let has_input = inventory[0].is_some();
        let has_fuel_slot = inventory[1].is_some();

        // Exact vanilla `TileEntityFurnace.update` (`TileEntityFurnace.java:172-200`):
        // outer branch runs when burning OR both input & fuel slots are non-empty (so non-fuel
        // like an empty Bucket in slot 1 + input in slot 0 resets `cook_time = 0` instead of decaying -2).
        if st.burn_time > 0 || (has_fuel_slot && has_input) {
            if st.burn_time == 0 && furnace_can_smelt(inventory).is_some() {
                if let Some(fuel_stack) = inventory[1].as_mut() {
                    let burn = furnace_fuel_burn_time(fuel_stack.item_id);
                    // A non-fuel item also clears the previous fuel gauge.
                    st.burn_time = burn;
                    st.burn_duration = burn;
                    if burn > 0 {
                        if fuel_stack.item_id == 327 {
                            // Lava bucket leaves an empty bucket (325) in fuel slot!
                            inventory[1] = Some(ItemStack::new(325, 1, 0));
                        } else if fuel_stack.count <= 1 {
                            inventory[1] = None;
                        } else {
                            fuel_stack.count -= 1;
                        }
                        slots_changed = true;
                    }
                }
            }

            if st.burn_time > 0
                && let Some((out_id, out_dmg)) = furnace_can_smelt(inventory)
            {
                st.cook_time += 1;
                if st.cook_time >= st.total_cook_time {
                    st.cook_time = 0;
                    // Consume 1 input item (+ Wet Sponge 19:1 fills Empty Bucket 325 -> Water Bucket 326!)
                    let was_wet_sponge = inventory[0]
                        .as_ref()
                        .is_some_and(|inp| inp.item_id == 19 && inp.damage == 1);
                    if let Some(inp) = inventory[0].as_mut() {
                        if inp.count <= 1 {
                            inventory[0] = None;
                        } else {
                            inp.count -= 1;
                        }
                    }
                    if was_wet_sponge
                        && inventory[1].as_ref().is_some_and(|f| f.item_id == 325)
                    {
                        inventory[1] = Some(ItemStack::new(326, 1, 0));
                    }
                    // Add 1 output item
                    if let Some(out) = inventory[2].as_mut() {
                        out.count = out.count.saturating_add(1);
                    } else {
                        inventory[2] = Some(ItemStack::new(out_id, 1, out_dmg));
                    }
                    slots_changed = true;
                }
            } else {
                st.cook_time = 0;
            }
        } else if st.burn_time == 0 && st.cook_time > 0 {
            st.cook_time = (st.cook_time - 2).clamp(0, st.total_cook_time);
        }

        world.furnaces.insert(key, st);

        // Toggle unlit (61) <-> lit (62) furnace block state while preserving facing metadata.
        let is_burning = st.burn_time > 0;
        if was_burning != is_burning || (is_burning && current_block_id == 61) || (!is_burning && current_block_id == 62)
        {
            let target_block_id = if is_burning { 62u16 } else { 61u16 };
            let new_state = (target_block_id << 4) | (cur_block & 0x0F);
            world.set_block_in_dim(dim_i32, pos, new_state);
            broadcast_dim(players, dim_i32, &pkt_block_change(pos, new_state));
        }

        // Push live S31 WindowProperty (0..=3) and S30 WindowItems to any player viewing this furnace!
        if slots_changed {
            update_comparators_around_in_dim(dim_i32, pos, world, players);
        }
        if st != prev_state || slots_changed {
            world.mark_chunk_dirty_at(dim, pos);
            for p in players.values() {
                if let Some(ref win) = p.open_window
                    && win.dimension == dim
                    && matches!(win.kind, OpenContainerKind::TileBlock(fpos) if fpos == pos)
                {
                    if st.burn_time != prev_state.burn_time {
                        p.send(pkt_window_property(win.window_id, 0, st.burn_time));
                    }
                    if st.burn_duration != prev_state.burn_duration {
                        p.send(pkt_window_property(win.window_id, 1, st.burn_duration));
                    }
                    if st.cook_time != prev_state.cook_time {
                        p.send(pkt_window_property(win.window_id, 2, st.cook_time));
                    }
                    if st.total_cook_time != prev_state.total_cook_time {
                        p.send(pkt_window_property(win.window_id, 3, st.total_cook_time));
                    }
                    if slots_changed {
                        let items = collect_open_window_items(p, world);
                        p.send(pkt_window_items(win.window_id, &items));
                    }
                }
            }
        }
    }
}


/// Strip Minecraft `§` formatting codes (and their following style character) from untrusted sign/input strings (C-P1-14).
pub(crate) fn strip_section_codes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '§' {
            let _ = chars.next();
            continue;
        }
        out.push(c);
    }
    out
}

/// Classify a generated structure chest at `(dim, pos)` by inspecting its dimension and surrounding
/// structure blocks (Bookshelves, Stone Brick, Sandstone/Terracotta, Mossy Cobblestone, Mineshaft
/// Planks/Cobwebs/Rails, Village Blacksmith Furnaces/Lava/Cobble, or Bonus Chest torches).
pub(crate) fn classify_structure_chest_loot(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
) -> LootTableKind {
    // 0. Exact procedural structure classification from `OverworldGenerator::classify_structure_chest`!
    if !world.config.superflat
        && world.map_features
        && let Some(kind) = world
            .overworld_gen()
            .classify_structure_chest(dimension as i8, pos.x, pos.y, pos.z)
    {
        return kind;
    }

    if dimension == -1 {
        return LootTableKind::NetherFortress;
    }

    // Ensure the chest's own chunk is present before scanning loaded surroundings.
    let _ = world.get_or_generate_chunk_in_dim(dimension, pos.x.div_euclid(16), pos.z.div_euclid(16));
    let cmap = dim_chunks(world, dimension);

    let mut bookshelves = 0u16;
    let mut stone_bricks = 0u16;
    let mut sandstone = 0u16;
    let mut terracotta = 0u16;
    let mut mossy_cobble = 0u16;
    let mut spawners = 0u16;
    let mut jungle_props = 0u16;
    let mut oak_planks = 0u16;
    let mut cobwebs = 0u16;
    let mut rails = 0u16;
    let mut oak_fences = 0u16;
    let mut furnaces = 0u16;
    let mut lava = 0u16;
    let mut cobblestone = 0u16;
    let mut adjacent_torches = 0u16;

    for dy in -2..=3i32 {
        let wy = pos.y + dy;
        if !(0..256).contains(&wy) {
            continue;
        }
        for dz in -3..=3i32 {
            let wz = pos.z + dz;
            let cz = wz.div_euclid(16);
            let lz = wz.rem_euclid(16) as usize;
            for dx in -3..=3i32 {
                if dx == 0 && dy == 0 && dz == 0 {
                    continue;
                }
                let wx = pos.x + dx;
                let cx = wx.div_euclid(16);
                let lx = wx.rem_euclid(16) as usize;
                let Some(chunk) = cmap.get(&(cx, cz)) else {
                    continue;
                };
                let block_id = chunk.get_block(lx, wy as usize, lz) >> 4;
                match block_id {
                    47 => bookshelves += 1,
                    98 | 109 => stone_bricks += 1,
                    24 | 128 | 179 => sandstone += 1,
                    159 | 172 => terracotta += 1,
                    48 => mossy_cobble += 1,
                    52 => spawners += 1,
                    23 | 69 | 106 | 131 => jungle_props += 1,
                    5 => oak_planks += 1,
                    30 => cobwebs += 1,
                    66 => rails += 1,
                    85 => oak_fences += 1,
                    61 | 62 => furnaces += 1,
                    10 | 11 => lava += 1,
                    4 => cobblestone += 1,
                    50 if dy == 0 && dx.abs() + dz.abs() == 1 => adjacent_torches += 1,
                    _ => {}
                }
            }
        }
    }

    if bookshelves >= 2 {
        LootTableKind::StrongholdLibrary
    } else if stone_bricks >= 3 {
        if oak_planks >= 2 || cobblestone >= 4 {
            LootTableKind::StrongholdCrossing
        } else {
            LootTableKind::StrongholdCorridor
        }
    } else if sandstone >= 3 || terracotta >= 2 {
        LootTableKind::DesertTemple
    } else if mossy_cobble >= 2 || spawners >= 1 {
        if pos.y >= 55 && jungle_props >= 1 && spawners == 0 {
            LootTableKind::JungleTemple
        } else {
            LootTableKind::Dungeon
        }
    } else if pos.y < 55
        && (cobwebs >= 1 || rails >= 1 || (oak_planks >= 2 && oak_fences >= 1) || oak_planks >= 4)
    {
        LootTableKind::Mineshaft
    } else if pos.y >= 50 && (furnaces >= 1 || lava >= 1) && cobblestone >= 2 {
        LootTableKind::VillageBlacksmith
    } else if world.bonus_chest
        && (pos.x - world.spawn_pos.x).abs() <= 24
        && (pos.z - world.spawn_pos.z).abs() <= 24
        && (adjacent_torches >= 1
            || (pos.y >= 55 && (pos.y - world.spawn_pos.y).abs() <= 8))
    {
        LootTableKind::BonusChest
    } else {
        LootTableKind::Dungeon
    }
}

/// World-generation chests and minecarts prepare an enchanted-book entry
/// once, then copy that NBT to all slots receiving it.
pub(crate) fn structure_book_tag(
    rng: &mut valkyria_inventory::advanced_containers::JavaRandom,
    level: i32,
) -> NbtCompound {
    let enchs = build_enchantment_list(rng, 340, level);
    let mut stored_list = Vec::with_capacity(enchs.len().max(1));
    for (eid, lvl) in enchs {
        let mut ec = NbtCompound::new();
        ec.set_short("id", eid as i16);
        ec.set_short("lvl", lvl);
        stored_list.push(NbtTag::Compound(ec));
    }
    if stored_list.is_empty() {
        // Defensive fallback (impossible at level 30 with book enchantability 1)
        let mut ec = NbtCompound::new();
        ec.set_short("id", EnchantmentId::Protection.id());
        ec.set_short("lvl", 1);
        stored_list.push(NbtTag::Compound(ec));
    }
    let mut tag = NbtCompound::new();
    tag.set_list("StoredEnchantments", stored_list);
    tag
}

/// Deterministically populate a newly-opened generated structure Chest (`54`) using the exact
/// vanilla 1.8.9 `WeightedRandomChestContent` tables in `valkyria_world::loot_tables::generate_chest_loot`.
/// Uses `world.populated_structure_containers` (NOT `world.dirty_chunks`) so mining into a Dungeon
/// or disarming a Desert Temple TNT trap NEVER wipes unlooted structure chest loot!
pub(crate) fn populate_structure_chest_loot(dimension: i32, pos: BlockPos, world: &mut ServerWorld) {
    let dim_i8 = dimension as i8;
    let key = (dim_i8, pos);
    if world.tile_inventories.contains_key(&key)
        || world.populated_structure_containers.contains(&key)
    {
        return;
    }
    let kind = classify_structure_chest_loot(dimension, pos, world);

    // Reconstruct rolls from the generator's population stream. The
    // coordinate-based fallback covers imported and custom structures.
    let mut book_seed = None;
    let generated = if dimension == 0 && !world.config.superflat {
        match kind {
            LootTableKind::VillageBlacksmith if world.map_features => {
                world.overworld_gen().village_blacksmith_loot(pos.x, pos.y, pos.z)
            }
            LootTableKind::DesertTemple
            | LootTableKind::JungleTemple
            | LootTableKind::StrongholdCorridor
            | LootTableKind::StrongholdCrossing
            | LootTableKind::StrongholdLibrary if world.map_features => world.overworld_gen()
                .structure_container_loot(pos.x, pos.y, pos.z)
                .map(|(items, seed)| {
                    book_seed = Some(seed);
                    items
                }),
            LootTableKind::Dungeon => world.overworld_gen()
                .dungeon_chest_loot(pos.x, pos.y, pos.z)
                .map(|(items, seed)| {
                    book_seed = Some(seed);
                    items
                }),
            _ => None,
        }
    } else if dimension == -1 && world.map_features {
        world.nether_gen.nether_fortress_chest_loot(pos.x, pos.y, pos.z)
    } else {
        None
    };
    let loot = generated.unwrap_or_else(|| generate_chest_loot(kind, world.config.seed, pos.x, pos.y, pos.z));
    let mut inv = vec![None; 27];
    let ench_seed = (world.config.seed as u64)
        ^ (pos.x as u64).wrapping_mul(341_873_128_712)
        ^ (pos.y as u64).wrapping_mul(132_897_987_541)
        ^ (pos.z as u64).wrapping_mul(42_317_861);
    let mut ench_rng = valkyria_inventory::advanced_containers::JavaRandom::new(ench_seed as i64);

    for entry in loot {
        let slot = usize::from(entry.slot);
        if slot >= 27 {
            continue;
        }
        let mut stack = ItemStack::new(entry.item_id, entry.count, entry.damage);
        if entry.enchant_level.is_some() || entry.item_id == 403 {
            // Exact vanilla 1.8.9 `ItemEnchantedBook.getRandom` ->
            // `EnchantmentHelper.addRandomEnchantment(rand, new ItemStack(Items.book), 30)`
            // (`ItemEnchantedBook.java:96-100`, `EnchantmentHelper.java:246-318`):
            // weighted enchantment probabilities, level-30 book enchantability math,
            // and multi-enchantment continuation with compatibility filtering.
            let ench_lvl = i32::from(entry.enchant_level.unwrap_or(30));
            // Each structure prepares one book entry before rolling slots.
            if let Some(seed) = book_seed {
                ench_rng = valkyria_inventory::advanced_containers::JavaRandom::new(seed);
            }
            stack.nbt = Some(structure_book_tag(&mut ench_rng, ench_lvl));
        }
        inv[slot] = Some(stack);
    }
    world.populated_structure_containers.insert(key);
    world.tile_inventories.insert(key, inv);
}

/// Deterministically populate a generated Jungle Temple Dispenser (`23`) with arrows using
/// `LootTableKind::JungleTempleDispenser` on first open or redstone trigger.
pub(crate) fn populate_structure_dispenser_loot(dimension: i32, pos: BlockPos, world: &mut ServerWorld) {
    let dim_i8 = dimension as i8;
    let key = (dim_i8, pos);
    if dim_i8 != 0
        || world.config.superflat
        || !world.map_features
        || world.tile_inventories.contains_key(&key)
        || world.populated_structure_containers.contains(&key)
    {
        return;
    }
    if world
        .overworld_gen()
        .classify_structure_chest(0, pos.x, pos.y, pos.z)
        != Some(LootTableKind::JungleTempleDispenser)
    {
        return;
    }
    let loot = world.overworld_gen()
        .structure_container_loot(pos.x, pos.y, pos.z)
        .map(|(items, _)| items)
        .unwrap_or_else(|| generate_chest_loot(
            LootTableKind::JungleTempleDispenser, world.config.seed, pos.x, pos.y, pos.z,
        ));
    let mut inv = vec![None; 9];
    for entry in loot {
        let slot = usize::from(entry.slot);
        if slot < 9 {
            inv[slot] = Some(ItemStack::new(entry.item_id, entry.count, entry.damage));
        }
    }
    world.populated_structure_containers.insert(key);
    world.tile_inventories.insert(key, inv);
}

/// EntityPlayer.removeExperienceLevel consumes a single signed nextInt().
/// At low bookshelf power some rows can legitimately be unavailable.
pub(crate) fn allocate_enchant_xp_seed(rng: &mut JavaRandom) -> i32 {
    rng.next_i32()
}

pub(crate) fn grant_crafted_item_achievement(
    player: &mut ConnectedPlayer,
    item_id: i16,
    damage: i16,
    crafted_count: u8,
) {
    // Exact vanilla 1.8.9 `SlotCrafting.onCrafting` (`SlotCrafting.java:52-95`):
    // record `StatList.objectCraftStats[itemId]` AND grant crafting achievements.
    if crafted_count > 0 {
        *player.stats_craft_item.entry(item_id).or_insert(0) += i32::from(crafted_count);
    }
    match item_id {
        58 => grant_achievement(player, "achievement.buildWorkBench"),
        270 => grant_achievement(player, "achievement.buildPickaxe"),
        257 | 274 | 278 | 285 => {
            grant_achievement(player, "achievement.buildPickaxe");
            grant_achievement(player, "achievement.buildBetterPickaxe");
        }
        61 => grant_achievement(player, "achievement.buildFurnace"),
        290..=294 => grant_achievement(player, "achievement.buildHoe"),
        297 => grant_achievement(player, "achievement.makeBread"),
        354 => grant_achievement(player, "achievement.bakeCake"),
        267 | 268 | 272 | 276 | 283 => grant_achievement(player, "achievement.buildSword"),
        116 => grant_achievement(player, "achievement.enchantments"),
        47 => grant_achievement(player, "achievement.bookcase"),
        322 if damage == 1 => grant_achievement(player, "achievement.overpowered"),
        _ => {}
    }
}

/// Cleanly close any active container window, clear QuickCraft drag state, drop held cursor stack,
/// return temporary container items to player inventory, and spawn dropped `EntityItem`s for any overflow
/// (`Container.java:356-362`, `EntityPlayerMP.closeContainer`).
pub(crate) fn close_prev_window_for_container_switch(
    conn_id: u64,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: Option<&mut i32>,
) {
    let mut overflow_drops: Vec<ItemStack> = Vec::new();
    let mut counted_viewer = false;
    let prev_open = if let Some(p) = players.get_mut(&conn_id) {
        p.drag_mode = None;
        p.drag_slots.clear();
        if let Some(cursor) = p.cursor.take() {
            overflow_drops.push(cursor);
            p.send(pkt_set_slot(-1, -1, None));
        }
        counted_viewer = p.counted_as_chest_viewer;
        p.counted_as_chest_viewer = false;
        p.open_window.take()
    } else {
        None
    };

    if let Some(prev) = prev_open {
        // Exact vanilla `ContainerWorkbench.onContainerClosed` (`ContainerWorkbench.java:46-54`) and
        // `ContainerEnchantment`/`ContainerRepair`/`ContainerBeacon`/`ContainerMerchant.onContainerClosed`:
        // temporary container slots are dropped via `dropPlayerItemWithRandomChoice(stack, false)`.
        match &prev.kind {
            OpenContainerKind::CraftingTable { slots, .. } => {
                for st in slots.iter().skip(1).flatten() {
                    overflow_drops.push(st.clone());
                }
            }
            OpenContainerKind::EnchantingTable { slots, .. }
            | OpenContainerKind::Anvil { slots, .. }
            | OpenContainerKind::Villager { slots, .. } => {
                for st in slots.iter().take(2).flatten() {
                    overflow_drops.push(st.clone());
                }
            }
            OpenContainerKind::Beacon { slots, .. } => {
                for st in slots.iter().flatten() {
                    overflow_drops.push(st.clone());
                }
            }
            _ => {}
        }
        if counted_viewer {
            notify_chest_window_closed(&prev, world, players);
        }
    }

    if !overflow_drops.is_empty() {
        let mut fallback_entity_id = world
            .max_loaded_entity_id()
            .max(players.values().map(|p| p.entity_id).max().unwrap_or(0))
            .saturating_add(1);
        let eid_ref = next_entity_id.unwrap_or(&mut fallback_entity_id);
        for drop_stack in overflow_drops {
            spawn_dropped_item_from_player(conn_id, drop_stack, world, players, eid_ref);
        }
    }
}

#[cfg(test)]
pub(crate) fn open_container_for_player(
    conn_id: u64,
    pos: BlockPos,
    block_id: u16,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    open_container_for_player_with_eid(conn_id, pos, block_id, world, players, None);
}

pub(crate) fn open_container_for_player_with_eid(
    conn_id: u64,
    pos: BlockPos,
    block_id: u16,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: Option<&mut i32>,
) {
    let (player_dim, ench_seed) = players
        .get_mut(&conn_id)
        .map(|p| {
            if p.enchant_xp_seed == 0 {
                p.enchant_xp_seed = allocate_enchant_xp_seed(&mut world.rng);
            }
            (p.dimension, p.enchant_xp_seed)
        })
        .unwrap_or_else(|| (0, allocate_enchant_xp_seed(&mut world.rng)));
    let dim_i8 = player_dim as i8;
    let key = (dim_i8, pos);
    let (window_type, title_json, wire_slots, upper_len, kind) = match block_id {
        58 => (
            "minecraft:crafting_table",
            r#"{"translate":"container.crafting"}"#,
            0u8,
            10usize,
            OpenContainerKind::CraftingTable {
                pos,
                slots: vec![None; 10],
            },
        ),
        54 | 146 => {
            if is_chest_blocked_in_dim(player_dim, pos, world) {
                return;
            }
            // Detect double chest (adjacent matching chest/trapped chest on horizontal axis).
            let mut partner = None;
            for (dx, dz) in [(0, -1), (0, 1), (-1, 0), (1, 0)] {
                let neighbor_pos = BlockPos::new(pos.x + dx, pos.y, pos.z + dz);
                if (world.get_block_in_dim(player_dim, neighbor_pos) >> 4) == block_id {
                    partner = Some(neighbor_pos);
                    break;
                }
            }
            if let Some(other) = partner {
                // Exact vanilla `BlockChest.getLockableContainer` (`BlockChest.java:371-376`):
                // if the partner half of a double chest is blocked (solid block or sitting cat above it),
                // the double chest cannot be opened at all!
                if is_chest_blocked_in_dim(player_dim, other, world) {
                    return;
                }
                let positions = if (pos.x, pos.z) < (other.x, other.z) {
                    vec![pos, other]
                } else {
                    vec![other, pos]
                };
                // Exact vanilla `InventoryLargeChest` constructor (`InventoryLargeChest.java:29-33`):
                // if either half has a non-empty lock code, propagate it to the unlocked partner half.
                let upper_lock = world
                    .tile_locks
                    .get(&(dim_i8, positions[0]))
                    .filter(|s| !s.is_empty())
                    .cloned();
                let lower_lock = world
                    .tile_locks
                    .get(&(dim_i8, positions[1]))
                    .filter(|s| !s.is_empty())
                    .cloned();
                if let Some(lock) = upper_lock {
                    if lower_lock.is_none() {
                        world.tile_locks.insert((dim_i8, positions[1]), lock);
                    }
                } else if let Some(lock) = lower_lock {
                    world.tile_locks.insert((dim_i8, positions[0]), lock);
                }
                for &chest_pos in &positions {
                    if block_id == 54 {
                        populate_structure_chest_loot(player_dim, chest_pos, world);
                    }
                    world.get_or_init_tile_inventory_in_dim(player_dim, chest_pos, 27);
                }
                (
                    "minecraft:chest",
                    r#"{"translate":"container.chestDouble"}"#,
                    54u8,
                    54usize,
                    OpenContainerKind::Chest(positions),
                )
            } else {
                if block_id == 54 {
                    populate_structure_chest_loot(player_dim, pos, world);
                }
                world.get_or_init_tile_inventory_in_dim(player_dim, pos, 27);
                (
                    "minecraft:chest",
                    r#"{"translate":"container.chest"}"#,
                    27u8,
                    27usize,
                    OpenContainerKind::Chest(vec![pos]),
                )
            }
        }
        130 => {
            if pos.y + 1 < 256
                && is_solid_support_block(
                    world.get_block_in_dim(player_dim, BlockPos::new(pos.x, pos.y + 1, pos.z)),
                )
            {
                return;
            }
            (
                "minecraft:chest",
                r#"{"translate":"container.enderchest"}"#,
                27u8,
                27usize,
                OpenContainerKind::EnderChest(pos),
            )
        }
        61 | 62 => {
            world.get_or_init_tile_inventory_in_dim(player_dim, pos, 3);
            world.furnaces.entry(key).or_default();
            (
                "minecraft:furnace",
                r#"{"translate":"container.furnace"}"#,
                3u8,
                3usize,
                OpenContainerKind::TileBlock(pos),
            )
        }
        116 => (
            "minecraft:enchanting_table",
            r#"{"translate":"container.enchant"}"#,
            0u8,
            2usize,
            OpenContainerKind::EnchantingTable {
                pos,
                slots: vec![None; 2],
                levels: [0, 0, 0],
                seed: ench_seed,
            },
        ),
        145 => (
            "minecraft:anvil",
            r#"{"translate":"container.repair"}"#,
            0u8,
            3usize,
            OpenContainerKind::Anvil {
                pos,
                slots: vec![None; 3],
                rename_text: String::new(),
                level_cost: 0,
            },
        ),
        117 => {
            world.get_or_init_tile_inventory_in_dim(player_dim, pos, 4);
            world.brewing_stands.entry(key).or_default();
            (
                "minecraft:brewing_stand",
                r#"{"translate":"container.brewing"}"#,
                4u8,
                4usize,
                OpenContainerKind::TileBlock(pos),
            )
        }
        23 => {
            populate_structure_dispenser_loot(player_dim, pos, world);
            world.get_or_init_tile_inventory_in_dim(player_dim, pos, 9);
            (
                "minecraft:dispenser",
                r#"{"translate":"container.dispenser"}"#,
                9u8,
                9usize,
                OpenContainerKind::TileBlock(pos),
            )
        }
        158 => {
            world.get_or_init_tile_inventory_in_dim(player_dim, pos, 9);
            (
                "minecraft:dropper",
                r#"{"translate":"container.dropper"}"#,
                9u8,
                9usize,
                OpenContainerKind::TileBlock(pos),
            )
        }
        154 => {
            world.get_or_init_tile_inventory_in_dim(player_dim, pos, 5);
            world.hopper_positions.insert(key);
            (
                "minecraft:hopper",
                r#"{"translate":"container.hopper"}"#,
                5u8,
                5usize,
                OpenContainerKind::TileBlock(pos),
            )
        }
        138 => {
            let levels = compute_beacon_pyramid_levels(player_dim, pos, world);
            let st = world.beacons.entry(key).or_default();
            st.levels = levels;
            (
                "minecraft:beacon",
                r#"{"translate":"container.beacon"}"#,
                1u8,
                1usize,
                OpenContainerKind::Beacon {
                    pos,
                    slots: vec![None; 1],
                },
            )
        }
        _ => return,
    };

    let effective_title_json = if matches!(
        block_id,
        23 | 54 | 61 | 62 | 116 | 117 | 138 | 146 | 154 | 158
    ) {
        let custom_name = match &kind {
            OpenContainerKind::Chest(positions) => positions
                .iter()
                .find_map(|&chest_pos| world.tile_custom_names.get(&(dim_i8, chest_pos)))
                .filter(|s| !s.is_empty()),
            _ => world
                .tile_custom_names
                .get(&key)
                .filter(|s| !s.is_empty()),
        };
        if let Some(cname) = custom_name {
            format!(r#"{{"text":"{}"}}"#, escape_json_str(cname))
        } else {
            title_json.to_string()
        }
    } else {
        title_json.to_string()
    };

    // Enforce vanilla 1.8.9 `TileEntityLockable` `Lock` NBT tag (non-spectators must hold an item
    // whose `display.Name` matches the lock string).
    if matches!(
        block_id,
        23 | 54 | 61 | 62 | 117 | 138 | 146 | 154 | 158
    ) {
        let lock_key = match &kind {
            OpenContainerKind::Chest(positions) => positions
                .iter()
                .find_map(|&chest_pos| world.tile_locks.get(&(dim_i8, chest_pos)))
                .filter(|s| !s.is_empty())
                .cloned(),
            _ => world
                .tile_locks
                .get(&key)
                .filter(|s| !s.is_empty())
                .cloned(),
        };
        if let Some(required_key) = lock_key
            && let Some(p) = players.get(&conn_id)
            && p.gamemode != 3
        {
            let held_name = p.held_item().and_then(|st| {
                st.nbt
                    .as_ref()
                    .and_then(|t| t.get_compound("display"))
                    .and_then(|d| d.get_string("Name"))
            });
            if held_name != Some(required_key.as_str()) {
                p.send(pkt_chat(
                    &format!(
                        r#"{{"translate":"container.isLocked","with":[{effective_title_json}]}}"#
                    ),
                    0,
                ));
                // Exact vanilla `EntityPlayerMP.displayGUIChest` (`EntityPlayerMP.java:655`):
                p.send(pkt_sound_effect("random.door_close", p.x, p.y, p.z, 1.0, 1.0));
                return;
            }
        }
    }

    close_prev_window_for_container_switch(conn_id, world, players, next_entity_id);

    let open_kind_clone = kind.clone();
    let is_chest_like = matches!(
        open_kind_clone,
        OpenContainerKind::Chest(_) | OpenContainerKind::EnderChest(_)
    );
    let Some(p) = players.get_mut(&conn_id) else {
        return;
    };
    let is_spectator = p.gamemode == 3;
    let wid = p.allocate_window_id();
    p.open_window = Some(OpenContainer {
        window_id: wid,
        dimension: dim_i8,
        kind,
        upper_len,
    });
    // Exact vanilla `TileEntityChest.openInventory` (`TileEntityChest.java:310`): Spectators NEVER count as viewers!
    p.counted_as_chest_viewer = !is_spectator && is_chest_like;
    if let Some(stat_key) = match block_id {
        58 => Some("stat.craftingTableInteraction"),
        54 => Some("stat.chestOpened"),
        146 => Some("stat.trappedChestTriggered"),
        130 => Some("stat.enderchestOpened"),
        61 | 62 => Some("stat.furnaceInteraction"),
        117 => Some("stat.brewingstandInteraction"),
        138 => Some("stat.beaconInteraction"),
        23 => Some("stat.dispenserInspected"),
        158 => Some("stat.dropperInspected"),
        154 => Some("stat.hopperInspected"),
        _ => None,
    } {
        p.add_stat(stat_key, 1);
    }
    p.send(pkt_open_window(
        wid,
        window_type,
        &effective_title_json,
        wire_slots,
    ));

    let items = collect_open_window_items(p, world);
    p.send(pkt_window_items(wid, &items));
    if (block_id == 61 || block_id == 62)
        && let Some(fst) = world.furnaces.get(&key)
    {
        p.send(pkt_window_property(wid, 0, fst.burn_time));
        p.send(pkt_window_property(wid, 1, fst.burn_duration));
        p.send(pkt_window_property(wid, 2, fst.cook_time));
        p.send(pkt_window_property(wid, 3, fst.total_cook_time));
    } else if block_id == 117
        && let Some(bst) = world.brewing_stands.get(&key)
    {
        p.send(pkt_window_property(wid, 0, bst.brew_time));
    } else if block_id == 138
        && let Some(bst) = world.beacons.get(&key)
    {
        p.send(pkt_window_property(wid, 0, bst.levels));
        p.send(pkt_window_property(wid, 1, bst.primary as i16));
        p.send(pkt_window_property(wid, 2, bst.secondary as i16));
    } else if block_id == 116 {
        p.send(pkt_window_property(wid, 0, 0));
        p.send(pkt_window_property(wid, 1, 0));
        p.send(pkt_window_property(wid, 2, 0));
        p.send(pkt_window_property(wid, 3, (ench_seed & !0x0F) as i16));
        p.send(pkt_window_property(wid, 4, -1));
        p.send(pkt_window_property(wid, 5, -1));
        p.send(pkt_window_property(wid, 6, -1));
    }
    if !is_spectator {
        notify_chest_window_opened(player_dim, &open_kind_clone, world, players);
    }
}

/// Broadcast `S24PacketBlockAction` (`action_id=1, param=viewers`) + `random.chestopen` for Chest/TrappedChest/EnderChest,
/// and propagate redstone for Trapped Chests (`146`).
pub(crate) fn notify_chest_window_opened(
    dimension: i32,
    kind: &OpenContainerKind,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let dim_i8 = dimension as i8;
    let positions: Vec<BlockPos> = match kind {
        OpenContainerKind::Chest(pos_list) => pos_list.clone(),
        OpenContainerKind::EnderChest(pos) => vec![*pos],
        _ => return,
    };
    let mut play_open = false;
    let mut trapped_positions: Vec<BlockPos> = Vec::new();
    for chest_pos in &positions {
        let block_id = world.get_block_in_dim(dimension, *chest_pos) >> 4;
        if !matches!(block_id, 54 | 130 | 146) {
            continue;
        }
        let count = world.chest_viewers.entry((dim_i8, *chest_pos)).or_insert(0);
        *count = count.saturating_add(1);
        let viewers = *count;
        if viewers == 1 {
            play_open = true;
        }
        broadcast_dim(players, dimension, &pkt_block_action(*chest_pos, 1, viewers, i32::from(block_id)));
        if block_id == 146 {
            trapped_positions.push(*chest_pos);
        }
    }
    if play_open && let Some(&chest_pos) = positions.first() {
        let pitch = 0.9 + (world.rng.next_double() as f32) * 0.1;
        broadcast_sound_near(
            players,
            dimension,
            "random.chestopen",
            f64::from(chest_pos.x) + 0.5,
            f64::from(chest_pos.y) + 0.5,
            f64::from(chest_pos.z) + 0.5,
            0.5,
            pitch,
        );
    }
    if !trapped_positions.is_empty() {
        let mut scratch_entity_id = world
            .max_loaded_entity_id()
            .max(players.values().map(|p| p.entity_id).max().unwrap_or(0))
            .saturating_add(10_000);
        for chest_pos in trapped_positions {
            propagate_redstone_in_dim(dimension, chest_pos, world, players, &mut scratch_entity_id);
        }
    }
}

/// Broadcast `S24PacketBlockAction` (`action_id=1, param=viewers`) + `random.chestclosed` when closing/disconnecting,
/// and propagate redstone for Trapped Chests (`146`).
pub(crate) fn notify_chest_window_closed(
    win: &OpenContainer,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let dimension = i32::from(win.dimension);
    let dim_i8 = win.dimension;
    let positions: Vec<BlockPos> = match &win.kind {
        OpenContainerKind::Chest(pos_list) => pos_list.clone(),
        OpenContainerKind::EnderChest(pos) => vec![*pos],
        _ => return,
    };
    let mut play_close = false;
    let mut trapped_positions: Vec<BlockPos> = Vec::new();
    for chest_pos in &positions {
        let block_id = world.get_block_in_dim(dimension, *chest_pos) >> 4;
        let viewers = if let Some(entry) = world.chest_viewers.get_mut(&(dim_i8, *chest_pos)) {
            *entry = entry.saturating_sub(1);
            let v = *entry;
            if v == 0 {
                world.chest_viewers.remove(&(dim_i8, *chest_pos));
            }
            v
        } else {
            0
        };
        if viewers == 0 {
            play_close = true;
        }
        if matches!(block_id, 54 | 130 | 146) {
            broadcast_dim(players, dimension, &pkt_block_action(*chest_pos, 1, viewers, i32::from(block_id)));
            if block_id == 146 {
                trapped_positions.push(*chest_pos);
            }
        }
    }
    if play_close && let Some(&chest_pos) = positions.first() {
        let pitch = 0.9 + (world.rng.next_double() as f32) * 0.1;
        broadcast_sound_near(
            players,
            dimension,
            "random.chestclosed",
            f64::from(chest_pos.x) + 0.5,
            f64::from(chest_pos.y) + 0.5,
            f64::from(chest_pos.z) + 0.5,
            0.5,
            pitch,
        );
    }
    if !trapped_positions.is_empty() {
        let mut scratch_entity_id = world
            .max_loaded_entity_id()
            .max(players.values().map(|p| p.entity_id).max().unwrap_or(0))
            .saturating_add(10_000);
        for chest_pos in trapped_positions {
            propagate_redstone_in_dim(dimension, chest_pos, world, players, &mut scratch_entity_id);
        }
    }
}

/// Auto-close open container windows with `S2EPacketCloseWindow` (`0x2E`) when a player walks
/// `> 8.0` blocks away (`dist_sq > 64.0`) or the container block/entity no longer exists.
pub(crate) fn tick_validate_open_windows(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    let mut to_close: Vec<(u64, u8)> = Vec::new();
    for (&conn_id, p) in players.iter() {
        let Some(ref win) = p.open_window else {
            continue;
        };
        if i32::from(win.dimension) != p.dimension {
            to_close.push((conn_id, win.window_id));
            continue;
        }
        let dimension = p.dimension;
        let within_8_of_block = |block_pos: BlockPos| -> bool {
            let dx = f64::from(block_pos.x) + 0.5 - p.x;
            let dy = f64::from(block_pos.y) + 0.5 - p.y;
            let dz = f64::from(block_pos.z) + 0.5 - p.z;
            dx * dx + dy * dy + dz * dz <= 64.0
        };
        let valid = match &win.kind {
            OpenContainerKind::Chest(positions) => positions.iter().all(|&bp| {
                let block_id = world.get_block_in_dim(dimension, bp) >> 4;
                matches!(block_id, 54 | 146) && within_8_of_block(bp)
            }),
            OpenContainerKind::EnderChest(bp) => {
                (world.get_block_in_dim(dimension, *bp) >> 4) == 130 && within_8_of_block(*bp)
            }
            OpenContainerKind::TileBlock(bp) => {
                let block_id = world.get_block_in_dim(dimension, *bp) >> 4;
                matches!(block_id, 23 | 61 | 62 | 117 | 154 | 158) && within_8_of_block(*bp)
            }
            OpenContainerKind::EnchantingTable { pos, .. } => {
                (world.get_block_in_dim(dimension, *pos) >> 4) == 116 && within_8_of_block(*pos)
            }
            OpenContainerKind::Anvil { pos, .. } => {
                (world.get_block_in_dim(dimension, *pos) >> 4) == 145 && within_8_of_block(*pos)
            }
            OpenContainerKind::Beacon { pos, .. } => {
                (world.get_block_in_dim(dimension, *pos) >> 4) == 138 && within_8_of_block(*pos)
            }
            OpenContainerKind::Villager { entity_id, .. } => world
                .mobs
                .iter()
                .find(|m| {
                    m.entity_id == *entity_id
                        && m.dimension == dimension
                        && m.hp > 0.0
                        && !world
                            .mob_extra
                            .get(&m.entity_id)
                            .is_some_and(|e| e.death_ticks > 0)
                })
                .is_some_and(|m| {
                    let dx = m.x - p.x;
                    let dy = m.y - p.y;
                    let dz = m.z - p.z;
                    dx * dx + dy * dy + dz * dz <= 64.0
                }),
            OpenContainerKind::Vehicle(veid) => world
                .vehicles
                .iter()
                .find(|v| v.entity_id == *veid && v.dimension == dimension)
                .is_some_and(|v| {
                    let dx = v.x - p.x;
                    let dy = v.y - p.y;
                    let dz = v.z - p.z;
                    dx * dx + dy * dy + dz * dz <= 64.0
                }),
            OpenContainerKind::Horse { entity_id } => world
                .mobs
                .iter()
                .find(|m| {
                    m.entity_id == *entity_id
                        && m.dimension == dimension
                        && m.hp > 0.0
                        && !world
                            .mob_extra
                            .get(&m.entity_id)
                            .is_some_and(|e| e.death_ticks > 0)
                })
                .is_some_and(|m| {
                    let dx = m.x - p.x;
                    let dy = m.y - p.y;
                    let dz = m.z - p.z;
                    dx * dx + dy * dy + dz * dz <= 64.0
                }),
            OpenContainerKind::CraftingTable { pos, .. } => {
                (world.get_block_in_dim(dimension, *pos) >> 4) == 58 && within_8_of_block(*pos)
            }
        };
        if !valid {
            to_close.push((conn_id, win.window_id));
        }
    }
    for (conn_id, wid) in to_close {
        if let Some(p) = players.get(&conn_id) {
            p.send(pkt_close_window(wid));
        }
        handle_close_window(conn_id, wid, world, players, next_entity_id);
    }
}

pub(crate) fn collect_open_window_items(player: &ConnectedPlayer, world: &ServerWorld) -> Vec<Option<ItemStack>> {
    let Some(win) = player.open_window.as_ref() else {
        return player.inventory.clone();
    };
    let mut out = Vec::with_capacity(win.upper_len + 36);
    match &win.kind {
        OpenContainerKind::Chest(positions) => {
            for &chest_pos in positions {
                if let Some(inv) = world.tile_inventories.get(&(win.dimension, chest_pos)) {
                    out.extend(inv.iter().take(27).cloned());
                    if inv.len() < 27 {
                        out.resize(out.len() + (27 - inv.len()), None);
                    }
                } else {
                    out.resize(out.len() + 27, None);
                }
            }
        }
        OpenContainerKind::EnderChest(_) => {
            out.extend(player.ender_chest.iter().take(27).cloned());
            if out.len() < 27 {
                out.resize(27, None);
            }
        }
        OpenContainerKind::TileBlock(chest_pos) => {
            if let Some(inv) = world.tile_inventories.get(&(win.dimension, *chest_pos)) {
                out.extend(inv.iter().take(win.upper_len).cloned());
            }
            if out.len() < win.upper_len {
                out.resize(win.upper_len, None);
            }
        }
        OpenContainerKind::CraftingTable { slots, .. }
        | OpenContainerKind::EnchantingTable { slots, .. }
        | OpenContainerKind::Anvil { slots, .. }
        | OpenContainerKind::Beacon { slots, .. }
        | OpenContainerKind::Villager { slots, .. } => {
            out.extend(slots.iter().take(win.upper_len).cloned());
            if out.len() < win.upper_len {
                out.resize(win.upper_len, None);
            }
        }
        OpenContainerKind::Vehicle(veid) => {
            if let Some(v) = world.vehicles.iter().find(|v| v.entity_id == *veid) {
                out.extend(v.inventory.iter().take(win.upper_len).cloned());
            }
            if out.len() < win.upper_len {
                out.resize(win.upper_len, None);
            }
        }
        OpenContainerKind::Horse { entity_id } => {
            if let Some(inv) = world.horse_inventories.get(entity_id) {
                out.extend(inv.iter().take(win.upper_len).cloned());
            }
            if out.len() < win.upper_len {
                out.resize(win.upper_len, None);
            }
        }
    }
    // Append player main inventory (9..36) + hotbar (36..45).
    out.extend(player.inventory[9..45].iter().cloned());
    out
}
