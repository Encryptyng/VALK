use std::collections::HashMap;

use valkyria_core::BlockPos;
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};

use crate::*;

pub(crate) use valkyria_nbt::snbt::parse_snbt_compound;

/// Apply parsed TileEntity NBT (`NbtCompound`) to block `bid` at `(dim, pos)` for `/blockdata` and `/setblock`.
/// Returns `true` if `bid` is a valid vanilla 1.8.9 TileEntity data holder block.
pub(super) fn apply_tile_entity_nbt(
    dimension: i32,
    pos: BlockPos,
    block_id: u16,
    tag: &NbtCompound,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) -> bool {
    let key = (dimension as i8, pos);
    let apply_items = |world: &mut ServerWorld, size: usize| {
        if let Some(items_list) = tag.get_list("Items") {
            let inv = world.get_or_init_tile_inventory_in_dim(dimension, pos, size);
            for itag in items_list {
                let NbtTag::Compound(ic) = itag else {
                    continue;
                };
                let Some(slot_idx) = nbt_get_number(ic, "Slot").map(|v| v as usize) else {
                    continue;
                };
                if slot_idx < inv.len()
                    && let Some(stack) = parse_item_stack_from_nbt(ic)
                {
                    inv[slot_idx] = Some(stack);
                }
            }
        }
    };

    let ok = match block_id {
        137 => {
            if let Some(cmd_str) = tag.get_string("Command") {
                let track = nbt_get_bool(tag, "TrackOutput").unwrap_or(true);
                world.command_blocks.insert(key, (cmd_str.to_string(), track));
            }
            if let Some(sc) = nbt_get_number(tag, "SuccessCount") {
                let entry = world
                    .command_block_meta
                    .entry(key)
                    .or_insert_with(|| (0, String::new()));
                entry.0 = sc as i32;
            }
            if let Some(lo) = tag.get_string("LastOutput") {
                let entry = world
                    .command_block_meta
                    .entry(key)
                    .or_insert_with(|| (0, String::new()));
                entry.1 = lo.to_string();
            }
            true
        }
        63 | 68 => {
            let entry = world.sign_lines.entry(key).or_insert_with(|| {
                [
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                ]
            });
            for (i, key_name) in ["Text1", "Text2", "Text3", "Text4"].iter().enumerate() {
                if let Some(t) = tag.get_string(key_name) {
                    entry[i] = t.to_string();
                }
            }
            let lines = entry.clone();
            broadcast_dim(players, dimension, &pkt_update_sign(pos, &lines));
            true
        }
        61 | 62 => {
            {
                let fst = world.furnaces.entry(key).or_default();
                if let Some(bt) = nbt_get_number(tag, "BurnTime") {
                    fst.burn_time = bt as i16;
                }
                if let Some(ct) = nbt_get_number(tag, "CookTime") {
                    fst.cook_time = ct as i16;
                }
                if let Some(ctt) = nbt_get_number(tag, "CookTimeTotal") {
                    fst.total_cook_time = (ctt as i16).max(1);
                }
            }
            apply_items(world, 3);
            true
        }
        84 => {
            if let Some(rc) = tag.get_compound("RecordItem")
                && let Some(stack) = parse_item_stack_from_nbt(rc)
            {
                world.jukeboxes.insert(key, stack.item_id);
                world.jukebox_record_items.insert(key, stack);
                propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
            } else if let Some(rec) = nbt_get_number(tag, "Record") {
                let rec_id = rec as i16;
                world.jukeboxes.insert(key, rec_id);
                world
                    .jukebox_record_items
                    .insert(key, ItemStack::new(rec_id, 1, 0));
                propagate_redstone_in_dim(dimension, pos, world, players, next_entity_id);
            }
            true
        }
        54 | 146 => {
            apply_items(world, 27);
            update_comparators_around_in_dim(dimension, pos, world, players);
            true
        }
        23 | 158 => {
            apply_items(world, 9);
            update_comparators_around_in_dim(dimension, pos, world, players);
            true
        }
        154 => {
            apply_items(world, 5);
            update_comparators_around_in_dim(dimension, pos, world, players);
            true
        }
        117 => {
            apply_items(world, 4);
            if let Some(bt) = nbt_get_number(tag, "BrewTime") {
                let ing_id = world
                    .tile_inventories
                    .get(&key)
                    .and_then(|inv| inv.get(3))
                    .and_then(|s| s.as_ref())
                    .map(|s| (s.item_id << 4) | (s.damage & 0x0F))
                    .unwrap_or(0);
                let bst = world.brewing_stands.entry(key).or_default();
                bst.brew_time = bt as i16;
                if bst.brew_time > 0 && ing_id != 0 {
                    bst.ingredient_id = ing_id;
                }
            }
            true
        }
        138 => {
            let b = world.beacons.entry(key).or_default();
            if let Some(lvl) = nbt_get_number(tag, "Levels") {
                b.levels = lvl as i16;
            }
            if let Some(p) = nbt_get_number(tag, "Primary") {
                b.primary = p as i32;
            }
            if let Some(s) = nbt_get_number(tag, "Secondary") {
                b.secondary = s as i32;
            }
            true
        }
        25 => {
            if let Some(note) = nbt_get_number(tag, "note") {
                world.note_pitches.insert(key, (note as u8) % 25);
            }
            true
        }
        // Other valid vanilla 1.8.9 TileEntity holder blocks
        52 | 116 | 119 | 130 | 140 | 144 | 149 | 150 | 151 | 176 | 177 | 178 => true,
        _ => false,
    };
    if ok {
        if matches!(
            block_id,
            23 | 54 | 61 | 62 | 116 | 117 | 137 | 138 | 146 | 154 | 158
        ) && let Some(cname) = tag.get_string("CustomName")
        {
            if cname.is_empty() {
                world.tile_custom_names.remove(&key);
            } else {
                world.tile_custom_names.insert(key, cname.to_string());
            }
        }
        if matches!(block_id, 23 | 54 | 61 | 62 | 117 | 138 | 146 | 154 | 158)
            && let Some(lock) = tag.get_string("Lock")
        {
            if lock.is_empty() {
                world.tile_locks.remove(&key);
            } else {
                world.tile_locks.insert(key, lock.to_string());
            }
        }
        world.mark_chunk_dirty_at(dimension as i8, pos);
    }
    ok
}

/// Apply parsed Entity NBT (`NbtCompound`) to a [`ServerMob`] for `/entitydata` and `/summon`.
pub(super) fn apply_mob_nbt(
    mob: &mut ServerMob,
    mut extra: Option<&mut MobExtraState>,
    tag: &NbtCompound,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let meid = mob.entity_id;
    if let Some(dragon) = mob.dragon.as_mut()
        && let Some(disabled) = nbt_get_bool(tag, "NoAI")
    {
        dragon.no_ai = disabled;
        broadcast_dim(players, mob.dimension, &pkt_entity_metadata_byte(meid, 15, u8::from(disabled)));
    }
    if let Some(hp) = nbt_get_number(tag, "HealF").or_else(|| nbt_get_number(tag, "Health")) {
        mob.hp = (hp as f32).max(1.0);
        broadcast_dim(players, mob.dimension, &pkt_entity_metadata_health(meid, mob.hp));
    }
    if let Some(age) = nbt_get_number(tag, "Age") {
        let age_i = age as i32;
        if age_i < 0 {
            mob.growth_ticks = age_i;
            mob.is_baby = true;
            mob.breed_cooldown = 0;
        } else {
            mob.growth_ticks = 0;
            mob.is_baby = false;
            mob.breed_cooldown = age_i.min(i32::from(u16::MAX)) as u16;
        }
        let age_byte = if mob.is_baby {
            if mob.mob_type == 54 || mob.mob_type == 57 {
                1
            } else {
                -1
            }
        } else {
            0
        };
        broadcast_dim(players, mob.dimension, &pkt_entity_metadata_age(meid, age_byte));
    } else if let Some(is_baby) = nbt_get_bool(tag, "IsBaby") {
        mob.is_baby = is_baby;
        mob.growth_ticks = if is_baby { -24_000 } else { 0 };
        let age_byte = if is_baby {
            if mob.mob_type == 54 || mob.mob_type == 57 {
                1
            } else {
                -1
            }
        } else {
            0
        };
        broadcast_dim(players, mob.dimension, &pkt_entity_metadata_age(meid, age_byte));
    }
    if let Some(in_love) = nbt_get_number(tag, "InLove") {
        mob.in_love_ticks = (in_love as i32).clamp(0, i32::from(u16::MAX)) as u16;
    }
    if let Some(rt) = nbt_get_number(tag, "RabbitType")
        && mob.mob_type == 101
    {
        mob.rabbit_type = (rt as i32).clamp(0, 99) as u8;
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_metadata_byte(meid, 18, mob.rabbit_type),
        );
    }
    if let Some(sit) = nbt_get_bool(tag, "Sitting") {
        mob.sitting = sit;
        if mob.mob_type == 95 || mob.mob_type == 98 {
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_entity_metadata_tameable(
                    meid,
                    mob.tamed,
                    mob.sitting,
                    mob.owner_uuid.as_deref(),
                ),
            );
        }
    }
    if let Some(chunk) = nbt_get_number(tag, "CollarColor") {
        mob.collar_color = (chunk as u8) & 0x0F;
        if mob.mob_type == 95 {
            broadcast_dim(
                players,
                mob.dimension,
                &pkt_entity_metadata_wolf_collar(meid, mob.collar_color),
            );
        }
    }
    if let Some(always_show) = nbt_get_bool(tag, "CustomNameVisible") {
        mob.custom_name_visible = always_show;
    }
    if let Some(cname) = tag.get_string("CustomName") {
        mob.custom_name = Some(cname.to_string());
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_metadata_custom_name_visible(meid, cname, mob.custom_name_visible),
        );
    } else if tag.get("CustomNameVisible").is_some()
        && let Some(ref cname) = mob.custom_name
    {
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_metadata_custom_name_visible(meid, cname, mob.custom_name_visible),
        );
    }
    if let Some(fire) = nbt_get_number(tag, "Fire") {
        mob.fire_ticks = fire as i16;
        mob.burning_synced = mob.fire_ticks > 0;
        let flags = compute_mob_entity_flags(mob, extra.as_deref());
        if let Some(ex) = extra.as_deref_mut() {
            ex.entity_flags_synced = flags;
        }
        broadcast_dim(
            players,
            mob.dimension,
            &pkt_entity_metadata_flags(meid, flags),
        );
    }
    if let Some(persist) = nbt_get_bool(tag, "PersistenceRequired") {
        mob.persistent = persist;
    }
    if let Some(saddle) = nbt_get_bool(tag, "Saddle") {
        mob.saddled = saddle;
    }
    if let Some(color) = nbt_get_number(tag, "Color") {
        mob.sheep_color = (color as u8) & 0x0F;
    }
    if let Some(sheared) = nbt_get_bool(tag, "Sheared") {
        mob.sheared = sheared;
    }
    if let Some(ct) = nbt_get_number(tag, "CatType") {
        mob.cat_type = (ct as u8).min(3);
    }
}

/// Extract a top-level string field from an SNBT compound string via [`parse_snbt_compound`].
#[allow(dead_code)]
pub(crate) fn extract_snbt_string(snbt: &str, key: &str) -> Option<String> {
    parse_snbt_compound(snbt)
        .ok()
        .and_then(|c| c.get_string(key).map(str::to_string))
}

/// Extract a top-level numeric field from an SNBT compound string via [`parse_snbt_compound`].
#[allow(dead_code)]
pub(crate) fn extract_snbt_number(snbt: &str, key: &str) -> Option<f64> {
    parse_snbt_compound(snbt)
        .ok()
        .and_then(|c| nbt_get_number(&c, key))
}


/// Build an NBT snapshot of a TileEntity at `(dim, pos)` for `/testforblock ... <dataTag>`.
pub(super) fn snapshot_tile_entity_nbt(dimension: i32, pos: BlockPos, block_id: u16, world: &ServerWorld) -> NbtCompound {
    let mut compound = NbtCompound::new();
    let key = (dimension as i8, pos);
    compound.set_int("x", pos.x);
    compound.set_int("y", pos.y);
    compound.set_int("z", pos.z);
    if let Some(name) = world.tile_custom_names.get(&key) {
        compound.set_string("CustomName", name);
    }
    if let Some(lock) = world.tile_locks.get(&key) {
        compound.set_string("Lock", lock);
    }
    if let Some(inv) = world.tile_inventories.get(&key) {
        let mut items = Vec::new();
        for (idx, slot) in inv.iter().enumerate() {
            if let Some(st) = slot {
                let mut item_tag = NbtCompound::new();
                item_tag.set_byte("Slot", idx as i8);
                item_tag.set_short("id", st.item_id);
                item_tag.set_byte("Count", st.count as i8);
                item_tag.set_short("Damage", st.damage);
                if let Some(ref tag) = st.nbt {
                    item_tag.set_compound("tag", tag.clone());
                }
                items.push(NbtTag::Compound(item_tag));
            }
        }
        compound.set_list("Items", items);
    }
    match block_id {
        137 => {
            if let Some((cmd, track)) = world.command_blocks.get(&key) {
                compound.set_string("Command", cmd);
                compound.set_bool("TrackOutput", *track);
            }
            if let Some((sc, lo)) = world.command_block_meta.get(&key) {
                compound.set_int("SuccessCount", *sc);
                compound.set_string("LastOutput", lo);
            }
        }
        63 | 68 => {
            if let Some(lines) = world.sign_lines.get(&key) {
                compound.set_string("Text1", &lines[0]);
                compound.set_string("Text2", &lines[1]);
                compound.set_string("Text3", &lines[2]);
                compound.set_string("Text4", &lines[3]);
            }
        }
        61 | 62 => {
            if let Some(f) = world.furnaces.get(&key) {
                compound.set_short("BurnTime", f.burn_time);
                compound.set_short("CookTime", f.cook_time);
                compound.set_short("CookTimeTotal", f.total_cook_time);
            }
        }
        117 => {
            if let Some(b) = world.brewing_stands.get(&key) {
                compound.set_short("BrewTime", b.brew_time);
            }
        }
        138 => {
            if let Some(b) = world.beacons.get(&key) {
                compound.set_int("Levels", i32::from(b.levels));
                compound.set_int("Primary", i32::from(b.primary));
                compound.set_int("Secondary", i32::from(b.secondary));
            }
        }
        84 => {
            if let Some(&rec) = world.jukeboxes.get(&key) {
                compound.set_int("Record", i32::from(rec));
            }
        }
        _ => {}
    }
    compound
}

/// Build an NBT snapshot of an entity for `/testfor <selector> [dataTag]`.
pub(super) fn snapshot_entity_nbt(
    ent: ResolvedEntity,
    world: &ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> NbtCompound {
    let mut compound = NbtCompound::new();
    match ent {
        ResolvedEntity::Player(cid) => {
            if let Some(p) = players.get(&cid) {
                compound.set_int("playerGameType", i32::from(p.gamemode));
                compound.set_float("Health", p.health);
                compound.set_int("foodLevel", p.food);
                compound.set_int("XpLevel", p.xp_level);
                compound.set_int("SelectedItemSlot", i32::from(p.held_slot));
                compound.set_bool("OnGround", p.on_ground);
                compound.set_int("Dimension", p.dimension);
                let mut inv_list = Vec::new();
                for (idx, slot) in p.inventory.iter().enumerate() {
                    if let Some(st) = slot {
                        let inv_slot: Option<i8> = match idx {
                            36..=44 => Some((idx - 36) as i8),
                            9..=35 => Some(idx as i8),
                            8 => Some(100),
                            7 => Some(101),
                            6 => Some(102),
                            5 => Some(103),
                            _ => None,
                        };
                        if let Some(snum) = inv_slot {
                            let mut item_tag = NbtCompound::new();
                            item_tag.set_byte("Slot", snum);
                            item_tag.set_short("id", st.item_id);
                            item_tag.set_byte("Count", st.count as i8);
                            item_tag.set_short("Damage", st.damage);
                            if let Some(ref tag) = st.nbt {
                                item_tag.set_compound("tag", tag.clone());
                            }
                            inv_list.push(NbtTag::Compound(item_tag));
                        }
                    }
                }
                compound.set_list("Inventory", inv_list);
            }
        }
        ResolvedEntity::Mob(eid) => {
            if let Some(m) = world.mobs.iter().find(|m| m.entity_id == eid) {
                compound.set_float("Health", m.hp);
                compound.set_bool("OnGround", m.on_ground);
                compound.set_int("Dimension", m.dimension);
                if let Some(ref cn) = m.custom_name {
                    compound.set_string("CustomName", cn);
                }
                compound.set_bool("CustomNameVisible", m.custom_name_visible);
                compound.set_bool("PersistenceRequired", m.persistent);
                compound.set_bool("Saddle", m.saddled);
                compound.set_bool("Sheared", m.sheared);
                compound.set_byte("Color", m.sheep_color as i8);
                compound.set_int("CatType", i32::from(m.cat_type));
                compound.set_int("RabbitType", i32::from(m.rabbit_type));
                compound.set_int("Age", if m.is_baby { -24000 } else { 0 });
                if let Some(ex) = world.mob_extra.get(&eid) {
                    compound.set_bool("powered", ex.creeper_charged);
                    compound.set_int("Size", i32::from(ex.slime_size));
                    compound.set_bool("CanPickUpLoot", ex.can_pick_up_loot);
                    compound.set_bool("Elder", ex.is_elder);
                }
            }
        }
        ResolvedEntity::ArmorStand(eid) => {
            if let Some(a) = world.armor_stands.iter().find(|a| a.entity_id == eid) {
                compound.set_bool("Small", a.small);
                compound.set_bool("ShowArms", a.show_arms);
                compound.set_bool("NoBasePlate", a.no_base_plate);
                compound.set_bool("Marker", a.marker);
                compound.set_bool("Invisible", a.invisible);
                compound.set_bool("NoGravity", a.no_gravity);
                compound.set_int("DisabledSlots", a.disabled_slots);
            }
        }
        ResolvedEntity::Item(eid) => {
            if let Some(it) = world.dropped_items.iter().find(|i| i.entity_id == eid) {
                let mut item_tag = NbtCompound::new();
                item_tag.set_short("id", it.stack.item_id);
                item_tag.set_byte("Count", it.stack.count as i8);
                item_tag.set_short("Damage", it.stack.damage);
                if let Some(ref tag) = it.stack.nbt {
                    item_tag.set_compound("tag", tag.clone());
                }
                compound.set_compound("Item", item_tag);
                compound.set_short("PickupDelay", it.pickup_delay as i16);
            }
        }
        ResolvedEntity::PrimedTnt(eid) => {
            if let Some(t) = world.primed_tnts.iter().find(|t| t.entity_id == eid) {
                compound.set_byte("Fuse", t.fuse as i8);
            }
        }
        _ => {}
    }
    compound
}


pub(crate) fn parse_gamemode(s: &str) -> Option<u8> {
    match s.to_ascii_lowercase().as_str() {
        "0" | "s" | "survival" => Some(0),
        "1" | "c" | "creative" => Some(1),
        "2" | "a" | "adventure" => Some(2),
        "3" | "sp" | "spectator" => Some(3),
        _ => None,
    }
}

pub(crate) fn gamemode_name(gm: u8) -> &'static str {
    match gm & 0x03 {
        0 => "Survival Mode",
        1 => "Creative Mode",
        2 => "Adventure Mode",
        3 => "Spectator Mode",
        _ => "Survival Mode",
    }
}

pub(crate) fn parse_time_value(s: &str) -> Option<i64> {
    match s.to_ascii_lowercase().as_str() {
        "day" => Some(1_000),
        "noon" => Some(6_000),
        "night" => Some(13_000),
        "midnight" => Some(18_000),
        other => other.parse::<i64>().ok().filter(|&v| v >= 0),
    }
}

pub(crate) fn parse_coord(s: &str, current: f64) -> Option<f64> {
    if let Some(rest) = s.strip_prefix('~') {
        if rest.is_empty() {
            Some(current)
        } else {
            rest.parse::<f64>().ok().map(|d| current + d)
        }
    } else {
        s.parse::<f64>().ok()
    }
}

/// Vanilla 1.8.9 `CommandBase.parseCoordinate(base, arg, centerBlock)`:
/// integer absolute X/Z coordinates without a decimal point are centered by `+0.5`.
pub(crate) fn parse_tp_coord(s: &str, current: f64, center_int: bool) -> Option<f64> {
    let val = parse_coord(s, current)?;
    if center_int && !s.starts_with('~') && !s.contains('.') {
        Some(val + 0.5)
    } else {
        Some(val)
    }
}

pub(crate) fn parse_item_id(s: &str) -> Option<i16> {
    if let Ok(num) = s.parse::<i16>()
        && num > 0
    {
        return Some(num);
    }
    let trimmed = s
        .strip_prefix("minecraft:")
        .unwrap_or(s)
        .to_ascii_lowercase();
    match trimmed.as_str() {
        "stone" => Some(1),
        "grass" => Some(2),
        "dirt" => Some(3),
        "cobblestone" => Some(4),
        "planks" | "oak_planks" => Some(5),
        "sapling" => Some(6),
        "bedrock" => Some(7),
        "flowing_water" => Some(8),
        "water" => Some(9),
        "flowing_lava" => Some(10),
        "lava" => Some(11),
        "sand" => Some(12),
        "gravel" => Some(13),
        "gold_ore" => Some(14),
        "iron_ore" => Some(15),
        "coal_ore" => Some(16),
        "log" | "oak_log" => Some(17),
        "leaves" | "oak_leaves" => Some(18),
        "sponge" => Some(19),
        "glass" => Some(20),
        "lapis_ore" => Some(21),
        "lapis_block" => Some(22),
        "dispenser" => Some(23),
        "sandstone" => Some(24),
        "noteblock" => Some(25),
        "golden_rail" | "powered_rail" => Some(27),
        "detector_rail" => Some(28),
        "sticky_piston" => Some(29),
        "web" => Some(30),
        "tallgrass" => Some(31),
        "deadbush" => Some(32),
        "piston" => Some(33),
        "wool" => Some(35),
        "yellow_flower" | "dandelion" => Some(37),
        "red_flower" | "poppy" => Some(38),
        "brown_mushroom" => Some(39),
        "red_mushroom" => Some(40),
        "gold_block" => Some(41),
        "iron_block" => Some(42),
        "double_stone_slab" => Some(43),
        "stone_slab" => Some(44),
        "brick" | "brick_block" => Some(45),
        "tnt" => Some(46),
        "bookshelf" => Some(47),
        "mossy_cobblestone" => Some(48),
        "obsidian" => Some(49),
        "torch" => Some(50),
        "fire" => Some(51),
        "mob_spawner" => Some(52),
        "oak_stairs" => Some(53),
        "chest" => Some(54),
        "diamond_ore" => Some(56),
        "diamond_block" => Some(57),
        "crafting_table" => Some(58),
        "furnace" => Some(61),
        "ladder" => Some(65),
        "rail" => Some(66),
        "stone_stairs" => Some(67),
        "lever" => Some(69),
        "stone_pressure_plate" => Some(70),
        "wooden_pressure_plate" => Some(72),
        "redstone_ore" => Some(73),
        "redstone_torch" => Some(76),
        "stone_button" => Some(77),
        "snow_layer" => Some(78),
        "ice" => Some(79),
        "snow" => Some(80),
        "cactus" => Some(81),
        "clay" => Some(82),
        "jukebox" => Some(84),
        "fence" | "oak_fence" => Some(85),
        "pumpkin" => Some(86),
        "netherrack" => Some(87),
        "soul_sand" => Some(88),
        "glowstone" => Some(89),
        "lit_pumpkin" => Some(91),
        "stained_glass" => Some(95),
        "trapdoor" => Some(96),
        "monster_egg" => Some(97),
        "stonebrick" => Some(98),
        "brown_mushroom_block" => Some(99),
        "red_mushroom_block" => Some(100),
        "iron_bars" => Some(101),
        "glass_pane" => Some(102),
        "melon_block" => Some(103),
        "vine" => Some(106),
        "fence_gate" | "oak_fence_gate" => Some(107),
        "brick_stairs" => Some(108),
        "stone_brick_stairs" => Some(109),
        "mycelium" => Some(110),
        "waterlily" => Some(111),
        "nether_brick" => Some(112),
        "nether_brick_fence" => Some(113),
        "nether_brick_stairs" => Some(114),
        "enchanting_table" => Some(116),
        "end_portal_frame" => Some(120),
        "end_stone" => Some(121),
        "dragon_egg" => Some(122),
        "redstone_lamp" => Some(123),
        "double_wooden_slab" => Some(125),
        "wooden_slab" => Some(126),
        "cocoa" => Some(127),
        "sandstone_stairs" => Some(128),
        "emerald_ore" => Some(129),
        "ender_chest" => Some(130),
        "tripwire_hook" => Some(131),
        "emerald_block" => Some(133),
        "spruce_stairs" => Some(134),
        "birch_stairs" => Some(135),
        "jungle_stairs" => Some(136),
        "command_block" => Some(137),
        "beacon" => Some(138),
        "cobblestone_wall" => Some(139),
        "wooden_button" => Some(143),
        "anvil" => Some(145),
        "trapped_chest" => Some(146),
        "light_weighted_pressure_plate" => Some(147),
        "heavy_weighted_pressure_plate" => Some(148),
        "daylight_detector" => Some(151),
        "redstone_block" => Some(152),
        "quartz_ore" => Some(153),
        "hopper" => Some(154),
        "quartz_block" => Some(155),
        "quartz_stairs" => Some(156),
        "activator_rail" => Some(157),
        "dropper" => Some(158),
        "stained_hardened_clay" => Some(159),
        "stained_glass_pane" => Some(160),
        "leaves2" => Some(161),
        "log2" => Some(162),
        "acacia_stairs" => Some(163),
        "dark_oak_stairs" => Some(164),
        "slime" | "slime_block" => Some(165),
        "barrier" => Some(166),
        "iron_trapdoor" => Some(167),
        "prismarine" => Some(168),
        "sea_lantern" => Some(169),
        "hay_block" => Some(170),
        "carpet" => Some(171),
        "hardened_clay" => Some(172),
        "coal_block" => Some(173),
        "packed_ice" => Some(174),
        "double_plant" => Some(175),
        "daylight_detector_inverted" => Some(178),
        "red_sandstone" => Some(179),
        "red_sandstone_stairs" => Some(180),
        "double_stone_slab2" => Some(181),
        "stone_slab2" => Some(182),
        "spruce_fence_gate" => Some(183),
        "birch_fence_gate" => Some(184),
        "jungle_fence_gate" => Some(185),
        "dark_oak_fence_gate" => Some(186),
        "acacia_fence_gate" => Some(187),
        "spruce_fence" => Some(188),
        "birch_fence" => Some(189),
        "jungle_fence" => Some(190),
        "dark_oak_fence" => Some(191),
        "acacia_fence" => Some(192),
        // Items >= 256
        "iron_shovel" => Some(256),
        "iron_pickaxe" => Some(257),
        "iron_axe" => Some(258),
        "flint_and_steel" => Some(259),
        "apple" => Some(260),
        "bow" => Some(261),
        "arrow" => Some(262),
        "coal" => Some(263),
        "diamond" => Some(264),
        "iron_ingot" => Some(265),
        "gold_ingot" => Some(266),
        "iron_sword" => Some(267),
        "wooden_sword" => Some(268),
        "wooden_shovel" => Some(269),
        "wooden_pickaxe" => Some(270),
        "wooden_axe" => Some(271),
        "stone_sword" => Some(272),
        "stone_shovel" => Some(273),
        "stone_pickaxe" => Some(274),
        "stone_axe" => Some(275),
        "diamond_sword" => Some(276),
        "diamond_shovel" => Some(277),
        "diamond_pickaxe" => Some(278),
        "diamond_axe" => Some(279),
        "stick" => Some(280),
        "bowl" => Some(281),
        "mushroom_stew" => Some(282),
        "golden_sword" => Some(283),
        "golden_shovel" => Some(284),
        "golden_pickaxe" => Some(285),
        "golden_axe" => Some(286),
        "string" => Some(287),
        "feather" => Some(288),
        "gunpowder" => Some(289),
        "wooden_hoe" => Some(290),
        "stone_hoe" => Some(291),
        "iron_hoe" => Some(292),
        "diamond_hoe" => Some(293),
        "golden_hoe" => Some(294),
        "wheat_seeds" => Some(295),
        "wheat" => Some(296),
        "bread" => Some(297),
        "leather_helmet" => Some(298),
        "leather_chestplate" => Some(299),
        "leather_leggings" => Some(300),
        "leather_boots" => Some(301),
        "chainmail_helmet" => Some(302),
        "chainmail_chestplate" => Some(303),
        "chainmail_leggings" => Some(304),
        "chainmail_boots" => Some(305),
        "iron_helmet" => Some(306),
        "iron_chestplate" => Some(307),
        "iron_leggings" => Some(308),
        "iron_boots" => Some(309),
        "diamond_helmet" => Some(310),
        "diamond_chestplate" => Some(311),
        "diamond_leggings" => Some(312),
        "diamond_boots" => Some(313),
        "golden_helmet" => Some(314),
        "golden_chestplate" => Some(315),
        "golden_leggings" => Some(316),
        "golden_boots" => Some(317),
        "flint" => Some(318),
        "porkchop" => Some(319),
        "cooked_porkchop" => Some(320),
        "painting" => Some(321),
        "golden_apple" => Some(322),
        "sign" => Some(323),
        "wooden_door" => Some(324),
        "bucket" => Some(325),
        "water_bucket" => Some(326),
        "lava_bucket" => Some(327),
        "minecart" => Some(328),
        "saddle" => Some(329),
        "iron_door" => Some(330),
        "redstone" => Some(331),
        "snowball" => Some(332),
        "boat" => Some(333),
        "leather" => Some(334),
        "milk_bucket" => Some(335),
        "brick_item" | "clay_brick" => Some(336),
        "clay_ball" => Some(337),
        "reeds" => Some(338),
        "paper" => Some(339),
        "book" => Some(340),
        "slime_ball" => Some(341),
        "chest_minecart" => Some(342),
        "furnace_minecart" => Some(343),
        "egg" => Some(344),
        "compass" => Some(345),
        "fishing_rod" => Some(346),
        "clock" => Some(347),
        "glowstone_dust" => Some(348),
        "fish" => Some(349),
        "cooked_fish" => Some(350),
        "dye" => Some(351),
        "bone" => Some(352),
        "sugar" => Some(353),
        "cake" => Some(354),
        "bed" => Some(355),
        "repeater" => Some(356),
        "cookie" => Some(357),
        "filled_map" => Some(358),
        "shears" => Some(359),
        "melon" => Some(360),
        "pumpkin_seeds" => Some(361),
        "melon_seeds" => Some(362),
        "beef" => Some(363),
        "cooked_beef" | "steak" => Some(364),
        "chicken" => Some(365),
        "cooked_chicken" => Some(366),
        "rotten_flesh" => Some(367),
        "ender_pearl" => Some(368),
        "blaze_rod" => Some(369),
        "ghast_tear" => Some(370),
        "gold_nugget" => Some(371),
        "nether_wart" => Some(372),
        "potion" => Some(373),
        "glass_bottle" => Some(374),
        "spider_eye" => Some(375),
        "fermented_spider_eye" => Some(376),
        "blaze_powder" => Some(377),
        "magma_cream" => Some(378),
        "brewing_stand" => Some(379),
        "cauldron" => Some(380),
        "ender_eye" => Some(381),
        "speckled_melon" => Some(382),
        "spawn_egg" => Some(383),
        "experience_bottle" => Some(384),
        "fire_charge" => Some(385),
        "writable_book" => Some(386),
        "written_book" => Some(387),
        "emerald" => Some(388),
        "item_frame" => Some(389),
        "flower_pot" => Some(390),
        "carrot" => Some(391),
        "potato" => Some(392),
        "baked_potato" => Some(393),
        "poisonous_potato" => Some(394),
        "map" | "empty_map" => Some(395),
        "golden_carrot" => Some(396),
        "skull" => Some(397),
        "carrot_on_a_stick" => Some(398),
        "nether_star" => Some(399),
        "pumpkin_pie" => Some(400),
        "fireworks" | "firework_rocket" => Some(401),
        "firework_charge" => Some(402),
        "enchanted_book" => Some(403),
        "comparator" => Some(404),
        "netherbrick" => Some(405),
        "quartz" => Some(406),
        "tnt_minecart" => Some(407),
        "hopper_minecart" => Some(408),
        "prismarine_shard" => Some(409),
        "prismarine_crystals" => Some(410),
        "rabbit" => Some(411),
        "cooked_rabbit" => Some(412),
        "rabbit_stew" => Some(413),
        "rabbit_foot" => Some(414),
        "rabbit_hide" => Some(415),
        "armor_stand" => Some(416),
        "iron_horse_armor" => Some(417),
        "golden_horse_armor" => Some(418),
        "diamond_horse_armor" => Some(419),
        "lead" => Some(420),
        "name_tag" => Some(421),
        "command_block_minecart" => Some(422),
        "mutton" => Some(423),
        "cooked_mutton" => Some(424),
        "banner" => Some(425),
        "spruce_door" => Some(427),
        "birch_door" => Some(428),
        "jungle_door" => Some(429),
        "acacia_door" => Some(430),
        "dark_oak_door" => Some(431),
        "record_13" => Some(2256),
        "record_cat" => Some(2257),
        "record_blocks" => Some(2258),
        "record_chirp" => Some(2259),
        "record_far" => Some(2260),
        "record_mall" => Some(2261),
        "record_mellohi" => Some(2262),
        "record_stal" => Some(2263),
        "record_strad" => Some(2264),
        "record_ward" => Some(2265),
        "record_11" => Some(2266),
        "record_wait" => Some(2267),
        _ => None,
    }
}

pub(crate) fn parse_block_id(s: &str) -> Option<u16> {
    if let Ok(num) = s.parse::<u16>()
        && num <= 255
    {
        return Some(num);
    }
    let trimmed = s
        .strip_prefix("minecraft:")
        .unwrap_or(s)
        .to_ascii_lowercase();
    match trimmed.as_str() {
        "air" => Some(0),
        "bed" => Some(26),
        "piston_head" => Some(34),
        "piston_extension" => Some(36),
        "redstone_wire" => Some(55),
        "wheat" => Some(59),
        "farmland" => Some(60),
        "lit_furnace" => Some(62),
        "standing_sign" => Some(63),
        "wooden_door" | "oak_door" => Some(64),
        "wall_sign" => Some(68),
        "iron_door" => Some(71),
        "lit_redstone_ore" => Some(74),
        "unlit_redstone_torch" => Some(75),
        "reeds" => Some(83),
        "portal" => Some(90),
        "cake" => Some(92),
        "unpowered_repeater" | "repeater" => Some(93),
        "powered_repeater" => Some(94),
        "pumpkin_stem" => Some(104),
        "melon_stem" => Some(105),
        "nether_wart" => Some(115),
        "brewing_stand" => Some(117),
        "cauldron" => Some(118),
        "end_portal" => Some(119),
        "lit_redstone_lamp" => Some(124),
        "tripwire_hook" => Some(131),
        "tripwire" => Some(132),
        "flower_pot" => Some(140),
        "carrots" => Some(141),
        "potatoes" => Some(142),
        "skull" => Some(144),
        "light_weighted_pressure_plate" => Some(147),
        "heavy_weighted_pressure_plate" => Some(148),
        "unpowered_comparator" | "comparator" => Some(149),
        "powered_comparator" => Some(150),
        "iron_trapdoor" => Some(167),
        "standing_banner" => Some(176),
        "wall_banner" => Some(177),
        "spruce_door" => Some(193),
        "birch_door" => Some(194),
        "jungle_door" => Some(195),
        "acacia_door" => Some(196),
        "dark_oak_door" => Some(197),
        _ => parse_item_id(s).filter(|&id| (0..=255).contains(&id)).map(|id| id as u16),
    }
}

pub(crate) fn parse_difficulty(s: &str) -> Option<u8> {
    match s.to_ascii_lowercase().as_str() {
        "0" | "p" | "peaceful" => Some(0),
        "1" | "e" | "easy" => Some(1),
        "2" | "n" | "normal" => Some(2),
        "3" | "h" | "hard" => Some(3),
        _ => None,
    }
}

pub(crate) fn difficulty_name(diff: u8) -> &'static str {
    match diff & 0x03 {
        0 => "Peaceful",
        1 => "Easy",
        2 => "Normal",
        3 => "Hard",
        _ => "Normal",
    }
}

pub(crate) fn parse_effect_id(s: &str) -> Option<u8> {
    if let Ok(num) = s.parse::<u8>()
        && (1..=23).contains(&num)
    {
        return Some(num);
    }
    let trimmed = s
        .strip_prefix("minecraft:")
        .unwrap_or(s)
        .to_ascii_lowercase();
    match trimmed.as_str() {
        "speed" => Some(1),
        "slowness" => Some(2),
        "haste" => Some(3),
        "mining_fatigue" => Some(4),
        "strength" => Some(5),
        "instant_health" => Some(6),
        "instant_damage" => Some(7),
        "jump_boost" => Some(8),
        "nausea" => Some(9),
        "regeneration" => Some(10),
        "resistance" => Some(11),
        "fire_resistance" => Some(12),
        "water_breathing" => Some(13),
        "invisibility" => Some(14),
        "blindness" => Some(15),
        "night_vision" => Some(16),
        "hunger" => Some(17),
        "weakness" => Some(18),
        "poison" => Some(19),
        "wither" => Some(20),
        "health_boost" => Some(21),
        "absorption" => Some(22),
        "saturation" => Some(23),
        _ => None,
    }
}

pub(crate) fn parse_enchantment_id(s: &str) -> Option<i16> {
    if let Ok(num) = s.parse::<i16>()
        && num >= 0
    {
        return Some(num);
    }
    let trimmed = s
        .strip_prefix("minecraft:")
        .unwrap_or(s)
        .to_ascii_lowercase();
    match trimmed.as_str() {
        "protection" => Some(0),
        "fire_protection" => Some(1),
        "feather_falling" => Some(2),
        "blast_protection" => Some(3),
        "projectile_protection" => Some(4),
        "respiration" => Some(5),
        "aqua_affinity" => Some(6),
        "thorns" => Some(7),
        "depth_strider" => Some(8),
        "sharpness" => Some(16),
        "smite" => Some(17),
        "bane_of_arthropods" => Some(18),
        "knockback" => Some(19),
        "fire_aspect" => Some(20),
        "looting" => Some(21),
        "efficiency" => Some(32),
        "silk_touch" => Some(33),
        "unbreaking" => Some(34),
        "fortune" => Some(35),
        "power" => Some(48),
        "punch" => Some(49),
        "flame" => Some(50),
        "infinity" => Some(51),
        "luck_of_the_sea" => Some(61),
        "lure" => Some(62),
        _ => None,
    }
}

pub(crate) fn parse_particle_id(s: &str) -> Option<i32> {
    if let Ok(num) = s.parse::<i32>()
        && (0..=41).contains(&num)
    {
        return Some(num);
    }
    match s.to_ascii_lowercase().as_str() {
        "explode" => Some(0),
        "largeexplode" => Some(1),
        "hugeexplosion" => Some(2),
        "fireworksspark" => Some(3),
        "bubble" => Some(4),
        "splash" => Some(5),
        "wake" => Some(6),
        "suspended" => Some(7),
        "depthsuspend" => Some(8),
        "crit" => Some(9),
        "magiccrit" => Some(10),
        "smoke" => Some(11),
        "largesmoke" => Some(12),
        "spell" => Some(13),
        "instantspell" => Some(14),
        "mobspell" => Some(15),
        "mobspellambient" => Some(16),
        "witchmagic" => Some(17),
        "dripwater" => Some(18),
        "driplava" => Some(19),
        "angryvillager" => Some(20),
        "happyvillager" => Some(21),
        "townaura" => Some(22),
        "note" => Some(23),
        "portal" => Some(24),
        "enchantmenttable" => Some(25),
        "flame" => Some(26),
        "lava" => Some(27),
        "footstep" => Some(28),
        "cloud" => Some(29),
        "reddust" => Some(30),
        "snowballpoof" => Some(31),
        "snowshovel" => Some(32),
        "slime" => Some(33),
        "heart" => Some(34),
        "barrier" => Some(35),
        "iconcrack" => Some(36),
        "blockcrack" => Some(37),
        "blockdust" => Some(38),
        "droplet" => Some(39),
        "take" => Some(40),
        "mobappearance" => Some(41),
        _ => None,
    }
}

