use std::collections::HashMap;
use std::io::Cursor;

use valkyria_core::BlockPos;
use valkyria_inventory::advanced_containers::{
    apply_brewing_ingredient_stack, compute_enchanting_offers, enchanting_lapis_cost,
    is_repairable_by, item_enchantability as canonical_item_enchantability, roll_enchantments,
};
use valkyria_inventory::recipes::{crafting_container_item, crafting_manager};
use valkyria_nbt::combat_and_enchants::{
    EnchantmentId, extract_enchantments, is_boots, is_chestplate, is_helmet, is_leggings,
};
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag, read_item_stack};
use valkyria_protocol::read_string;

use crate::*;
// ============================================================================
// Wave 4 Container Systems: Crafting 2x2 & 3x3, Enchanting, Anvil, Brewing,
// Hoppers, Beacons, Dispensers/Droppers & Villager Trading
// ============================================================================

/// Return `true` if `ench` can apply to `item_id` in Anvil / `/enchant` (`Enchantment.canApply`).
pub(crate) fn enchantment_can_apply(ench: EnchantmentId, item_id: i16) -> bool {
    let is_armor = is_helmet(item_id)
        || is_chestplate(item_id)
        || is_leggings(item_id)
        || is_boots(item_id);
    let is_sword = matches!(item_id, 267 | 268 | 272 | 276 | 283);
    let is_axe = matches!(item_id, 258 | 271 | 275 | 279 | 286);
    let is_digger = matches!(
        item_id,
        256 | 257 | 258 | 269 | 270 | 271 | 273 | 274 | 275 | 277 | 278 | 279 | 284 | 285 | 286
    );
    match ench {
        EnchantmentId::Protection
        | EnchantmentId::FireProtection
        | EnchantmentId::BlastProtection
        | EnchantmentId::ProjectileProtection
        | EnchantmentId::Thorns => is_armor,
        EnchantmentId::FeatherFalling | EnchantmentId::DepthStrider => is_boots(item_id),
        EnchantmentId::Respiration | EnchantmentId::AquaAffinity => is_helmet(item_id),
        EnchantmentId::Sharpness | EnchantmentId::Smite | EnchantmentId::BaneOfArthropods => {
            is_sword || is_axe
        }
        EnchantmentId::Knockback | EnchantmentId::FireAspect | EnchantmentId::Looting => is_sword,
        EnchantmentId::Efficiency | EnchantmentId::SilkTouch => is_digger || item_id == 359,
        EnchantmentId::Fortune => is_digger,
        EnchantmentId::Unbreaking => max_tool_durability(item_id) > 0,
        EnchantmentId::Power
        | EnchantmentId::Punch
        | EnchantmentId::Flame
        | EnchantmentId::Infinity => item_id == 261,
        EnchantmentId::LuckOfTheSea | EnchantmentId::Lure => item_id == 346,
    }
}

/// Vanilla 1.8.9 directed `applied.canApplyTogether(existing)` mutual-exclusivity check
/// (`Enchantment.java`, `EnchantmentProtection.java`, `EnchantmentDamage.java`,
/// `EnchantmentUntouching.java:30`, `EnchantmentLootBonus.java:34`).
pub(crate) fn enchantments_compatible(applied: EnchantmentId, existing: EnchantmentId) -> bool {
    if applied == existing {
        return false;
    }
    let is_prot = |e: EnchantmentId| {
        matches!(
            e,
            EnchantmentId::Protection
                | EnchantmentId::FireProtection
                | EnchantmentId::BlastProtection
                | EnchantmentId::ProjectileProtection
        )
    };
    if is_prot(applied) && is_prot(existing) {
        return false;
    }
    let is_dmg = |e: EnchantmentId| {
        matches!(
            e,
            EnchantmentId::Sharpness | EnchantmentId::Smite | EnchantmentId::BaneOfArthropods
        )
    };
    if is_dmg(applied) && is_dmg(existing) {
        return false;
    }
    // Directed 1.8.9 check:
    // - `EnchantmentUntouching` (SilkTouch): conflicts with `Fortune` ONLY.
    // - `EnchantmentLootBonus` (Fortune, Looting, LuckOfTheSea): conflicts with `SilkTouch`.
    if applied == EnchantmentId::SilkTouch && existing == EnchantmentId::Fortune {
        return false;
    }
    if matches!(
        applied,
        EnchantmentId::Fortune | EnchantmentId::Looting | EnchantmentId::LuckOfTheSea
    ) && existing == EnchantmentId::SilkTouch
    {
        return false;
    }
    true
}

/// Vanilla 1.8.9 `ContainerRepair` enchantment weight multiplier (`1->8, 2->4, 5->2, 10->1`), halved min 1 for books.
#[inline]
fn anvil_enchant_weight_cost(ench: EnchantmentId, is_book: bool) -> i32 {
    let w = match ench.weight() {
        1 => 8,
        2 => 4,
        5 => 2,
        10 => 1,
        _ => 1,
    };
    if is_book { (w / 2).max(1) } else { w }
}

/// Roll enchanting table list for `(seed, slot_idx, item_id, level)` matching `ContainerEnchantment.func_178148_a`.
/// Note: `roll_enchantments` in `valkyria-inventory` ALREADY performs the vanilla Book random-drop!
fn roll_enchantments_for_table(
    seed: i32,
    slot_idx: usize,
    item_id: i16,
    level: i32,
) -> Vec<(u16, i16)> {
    roll_enchantments(seed, slot_idx, item_id, level)
}

pub(crate) fn consume_crafting_ingredients(
    player: &mut ConnectedPlayer,
    world: &mut ServerWorld,
    window_id: u8,
    range: std::ops::Range<usize>,
    extra_drops: &mut Vec<ItemStack>,
) {
    let out_id = get_window_slot(player, world, window_id, 0).map(|s| s.item_id);
    let banner_count = range
        .clone()
        .filter(|&i| get_window_slot(player, world, window_id, i).is_some_and(|s| s.item_id == 425))
        .count();
    for idx in range {
        if let Some(mut st) = get_window_slot(player, world, window_id, idx) {
            // Exact vanilla `SlotCrafting.onPickupFromSlot` (`SlotCrafting.java:100-116`) +
            // `RecipesBanners.RecipeDuplicatePattern.getRemainingItems` (`RecipesBanners.java:279-282`) +
            // `RecipeBookCloning.getRemainingItems`:
            // 1. Determine single-item remainder (retained patterned banner, retained written book,
            //    or container remainder such as Empty Bucket 325).
            // 2. Always decrement the grid slot by 1!
            // 3. If the grid slot is now empty, place the remainder in the grid slot;
            //    otherwise insert into player inventory (hotbar 36..45 BEFORE main 9..36) and
            //    drop any overflow as an EntityItem!
            let banner_has_patterns = st.item_id == 425
                && st
                    .nbt
                    .as_ref()
                    .and_then(|n| n.get_compound("BlockEntityTag"))
                    .and_then(|bet| bet.get_list("Patterns"))
                    .is_some_and(|pats| !pats.is_empty());
            let remainder: Option<ItemStack> = if (out_id == Some(387) && st.item_id == 387)
                || (out_id == Some(425) && banner_count == 2 && banner_has_patterns)
            {
                let mut single = st.clone();
                single.count = 1;
                Some(single)
            } else {
                crafting_container_item(st.item_id)
            };

            if st.count <= 1 {
                set_window_slot(player, world, window_id, idx, remainder);
            } else {
                st.count -= 1;
                set_window_slot(player, world, window_id, idx, Some(st));
                if let Some(mut rem) = remainder {
                    let _ = try_insert_into_player_inventory(player, &mut rem);
                    if rem.count > 0 {
                        extra_drops.push(rem);
                    }
                }
            }
        }
    }
}

/// Complete vanilla 1.8.9 crafting recipe evaluator for both 2x2 (`grid_dim = 2`) and 3x3 (`grid_dim = 3`) (K-P0-7),
/// delegated to `valkyria_inventory::recipes::crafting_manager()` (covering all shaped, shapeless, and special recipes).
pub(crate) fn evaluate_crafting_grid(grid: &[Option<ItemStack>], grid_dim: usize) -> Option<ItemStack> {
    let expected_len = grid_dim.checked_mul(grid_dim)?;
    if grid_dim == 0 || grid.len() < expected_len {
        return None;
    }
    crafting_manager().match_grid(grid_dim, grid_dim, &grid[..expected_len])
}

#[inline]
pub(crate) fn is_map_scaling_stack(stack: &ItemStack) -> bool {
    stack.item_id == 358
        && stack
            .nbt
            .as_ref()
            .and_then(|n| n.get_byte("map_is_scaling"))
            == Some(1)
}

/// Vanilla 1.8.9 `ItemMap.onCreated()` (`ItemMap.java:183-198`):
/// When taking a scaled map (`map_is_scaling: 1b`) from crafting slot `0`, allocate a brand-new
/// `map_id`, create a `ServerMapData` with `scale = (old.scale + 1).min(4)` and snapped center,
/// and update `stack.damage = new_id`.
pub(crate) fn finalize_crafted_item(
    stack: &mut ItemStack,
    player_dim: i32,
    world: &mut ServerWorld,
) {
    if !is_map_scaling_stack(stack) {
        return;
    }
    let old_id = stack.damage;
    let (old_scale, old_x, old_z, old_dim) = {
        let old_map = world.ensure_map_exists(old_id, player_dim);
        (old_map.scale, old_map.x_center, old_map.z_center, old_map.dimension)
    };
    let new_id = world.allocate_map_id();
    let new_scale = (old_scale + 1).min(4);
    let new_map = ServerMapData::new_centered(
        f64::from(old_x),
        f64::from(old_z),
        old_dim,
        new_scale,
    );
    world.maps.insert(new_id, new_map);
    stack.damage = new_id;
    if let Some(ref mut nbt) = stack.nbt {
        nbt.remove("map_is_scaling");
        if nbt.is_empty() {
            stack.nbt = None;
        }
    }
}

/// Vanilla 1.8.9 item enchantability (> 0 if enchantable on Enchanting Table), delegated to `valkyria-inventory`.
pub(crate) fn item_enchantability(item_id: i16) -> i32 {
    canonical_item_enchantability(item_id)
}

/// Count nearby vanilla 1.8.9 bookshelves (block 47, 2 blocks away horizontally, y..=y+1, max 15).
pub(crate) fn count_nearby_bookshelves(dimension: i32, pos: BlockPos, world: &mut ServerWorld) -> i32 {
    let mut power = 0i32;
    for dz in -1..=1 {
        for dx in -1..=1 {
            if dx == 0 && dz == 0 {
                continue;
            }
            let mid0 = world.get_block_in_dim(dimension, BlockPos::new(pos.x + dx, pos.y, pos.z + dz)) >> 4;
            let mid1 = world.get_block_in_dim(dimension, BlockPos::new(pos.x + dx, pos.y + 1, pos.z + dz)) >> 4;
            if mid0 != 0 || mid1 != 0 {
                continue;
            }
            for dy in 0..=1 {
                if (world.get_block_in_dim(
                    dimension,
                    BlockPos::new(pos.x + dx * 2, pos.y + dy, pos.z + dz * 2),
                ) >> 4)
                    == 47
                {
                    power += 1;
                }
                if dx != 0 && dz != 0 {
                    if (world.get_block_in_dim(
                        dimension,
                        BlockPos::new(pos.x + dx * 2, pos.y + dy, pos.z + dz),
                    ) >> 4)
                        == 47
                    {
                        power += 1;
                    }
                    if (world.get_block_in_dim(
                        dimension,
                        BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz * 2),
                    ) >> 4)
                        == 47
                    {
                        power += 1;
                    }
                }
            }
        }
    }
    power.min(15)
}

pub(crate) fn enchantment_max_level(id: i16) -> i16 {
    EnchantmentId::from_id(id)
        .map(|e| e.max_level())
        .unwrap_or(1)
}

pub(crate) fn repair_material_matches(tool_id: i16, mat_id: i16) -> bool {
    is_repairable_by(tool_id, mat_id)
}

/// Compute Anvil output slot (slot 2) and XP level cost (`S31 prop 0`).
#[allow(dead_code)]
pub(crate) fn compute_anvil_result(
    left_opt: Option<&ItemStack>,
    right_opt: Option<&ItemStack>,
    rename_text: &str,
) -> (Option<ItemStack>, i16) {
    compute_anvil_result_ex(left_opt, right_opt, rename_text, false)
}

/// Compute Anvil output slot (slot 2) and XP level cost with explicit Creative mode flag (`ContainerRepair.java:112-275`).
pub(crate) fn compute_anvil_result_ex(
    left_opt: Option<&ItemStack>,
    right_opt: Option<&ItemStack>,
    rename_text: &str,
    is_creative: bool,
) -> (Option<ItemStack>, i16) {
    let Some(left) = left_opt else {
        return (None, 0);
    };

    let mut out = left.clone();
    let mut op_cost: i32 = 0;
    let mut rename_cost: i32 = 0;

    let prior_left = left
        .nbt
        .as_ref()
        .and_then(|n| n.get_int("RepairCost"))
        .unwrap_or(0)
        .max(0);
    let prior_right = right_opt
        .and_then(|r| r.nbt.as_ref())
        .and_then(|n| n.get_int("RepairCost"))
        .unwrap_or(0)
        .max(0);

    let left_unbreakable = left
        .nbt
        .as_ref()
        .and_then(|n| n.get_byte("Unbreakable"))
        .is_some_and(|b| b != 0);

    if let Some(right) = right_opt {
        let max_d = max_tool_durability(left.item_id);
        if right.item_id == 403 {
            // Enchanted Book -> merge StoredEnchantments onto left item (or onto another Enchanted Book via StoredEnchantments! C-P1-6)
            let left_is_book = left.item_id == 403;
            let book_enchs = valkyria_nbt::combat_and_enchants::extract_stored_enchantments(right);
            if book_enchs.is_empty() {
                return (None, 0);
            }
            let mut map: HashMap<i16, i16> = HashMap::new();
            let left_existing = if left_is_book {
                valkyria_nbt::combat_and_enchants::extract_stored_enchantments(&out)
            } else {
                extract_enchantments(&out)
            };
            for e in left_existing {
                map.insert(e.id.id(), e.level);
            }
            let mut any_applied = false;
            for e in book_enchs {
                let eid = e.id.id();
                let new_lvl = match map.get(&eid).copied() {
                    Some(cur) if cur == e.level => cur.saturating_add(1),
                    Some(cur) => cur.max(e.level),
                    None => e.level,
                }
                .min(enchantment_max_level(eid));
                let mut can_apply =
                    is_creative || left_is_book || enchantment_can_apply(e.id, left.item_id);
                for &existing_id in map.keys() {
                    if existing_id != eid
                        && let Some(existing_ench) = EnchantmentId::from_id(existing_id)
                        && !enchantments_compatible(e.id, existing_ench)
                    {
                        can_apply = false;
                        // Exact vanilla `ContainerRepair.java:191-194, 249-251`:
                        // incompatible enchantment increments `op_cost` (`var9++`) so output IS produced!
                        op_cost += 1;
                    }
                }
                if can_apply {
                    map.insert(eid, new_lvl);
                    op_cost += anvil_enchant_weight_cost(e.id, true) * i32::from(new_lvl).max(1);
                    any_applied = true;
                }
            }
            if any_applied {
                let nbt = out.nbt.get_or_insert_with(NbtCompound::new);
                let mut list = Vec::with_capacity(map.len());
                for (eid, lvl) in map {
                    let mut compound = NbtCompound::new();
                    compound.set_short("id", eid);
                    compound.set_short("lvl", lvl);
                    list.push(NbtTag::Compound(compound));
                }
                nbt.set_list(if left_is_book { "StoredEnchantments" } else { "ench" }, list);
            }
        } else if max_d > 0
            && !left_unbreakable
            && left.damage > 0
            && repair_material_matches(left.item_id, right.item_id)
        {
            // Unit material repair (each unit restores 25% max durability)
            let per_unit = (max_d / 4).max(1);
            let mut rem_dmg = out.damage;
            let mut units_used = 0i32;
            while rem_dmg > 0 && units_used < i32::from(right.count) {
                rem_dmg = (rem_dmg - per_unit).max(0);
                units_used += 1;
            }
            if units_used > 0 {
                out.damage = rem_dmg;
                op_cost += units_used;
            }
        } else if right.item_id == left.item_id && max_d > 0 && !left_unbreakable {
            // Exact vanilla `ContainerRepair.java:155-159` + `ItemStack.isItemStackDamageable` (`ItemStack.java:156-162`):
            // Unbreakable items are NOT damageable and cannot be combined with a same-item sacrifice!
            let rem_l = (max_d - left.damage).max(0);
            let rem_r = (max_d - right.damage).max(0);
            let bonus = max_d * 12 / 100;
            let new_dmg = (max_d - (rem_l + rem_r + bonus)).max(0);
            if new_dmg < out.damage {
                out.damage = new_dmg;
                op_cost += 2;
            }
            let right_enchs = extract_enchantments(right);
            if !right_enchs.is_empty() {
                let mut map: HashMap<i16, i16> = HashMap::new();
                for e in extract_enchantments(&out) {
                    map.insert(e.id.id(), e.level);
                }
                let mut any_applied = false;
                for e in right_enchs {
                    let eid = e.id.id();
                    let new_lvl = match map.get(&eid).copied() {
                        Some(cur) if cur == e.level => cur.saturating_add(1),
                        Some(cur) => cur.max(e.level),
                        None => e.level,
                    }
                    .min(enchantment_max_level(eid));
                    let mut can_apply = is_creative || enchantment_can_apply(e.id, left.item_id);
                    for &existing_id in map.keys() {
                        if existing_id != eid
                            && let Some(existing_ench) = EnchantmentId::from_id(existing_id)
                            && !enchantments_compatible(e.id, existing_ench)
                        {
                            can_apply = false;
                            op_cost += 1;
                        }
                    }
                    if can_apply {
                        map.insert(eid, new_lvl);
                        op_cost +=
                            anvil_enchant_weight_cost(e.id, false) * i32::from(new_lvl).max(1);
                        any_applied = true;
                    }
                }
                if any_applied {
                    let nbt = out.nbt.get_or_insert_with(NbtCompound::new);
                    let mut list = Vec::with_capacity(map.len());
                    for (eid, lvl) in map {
                        let mut compound = NbtCompound::new();
                        compound.set_short("id", eid);
                        compound.set_short("lvl", lvl);
                        list.push(NbtTag::Compound(compound));
                    }
                    nbt.set_list("ench", list);
                }
            }
        } else {
            // Incompatible right item -> no anvil output
            return (None, 0);
        }
    }

    // Apply custom rename from `MC|ItemName` (empty/blank rename strips `display.Name`,
    // and exact case-sensitive match against the item's default display name on an unnamed item
    // does NOT charge +1 rename cost, `ContainerRepair.java:236-246`).
    let current_name = left
        .nbt
        .as_ref()
        .and_then(|n| n.get_compound("display"))
        .and_then(|d| d.get_string("Name"))
        .unwrap_or("");
    let trimmed_rename: String = if rename_text.trim().is_empty() {
        String::new()
    } else {
        rename_text.chars().take(30).collect()
    };
    let matches_default_name = current_name.is_empty()
        && !trimmed_rename.is_empty()
        && matches_default_item_display_name(left, &trimmed_rename);
    if trimmed_rename.is_empty() && !current_name.is_empty() {
        if let Some(ref mut nbt) = out.nbt {
            let remove_display = if let Some(mut disp) = nbt.get_compound("display").cloned() {
                disp.remove("Name");
                if disp.is_empty() {
                    true
                } else {
                    nbt.set_compound("display", disp);
                    false
                }
            } else {
                false
            };
            if remove_display {
                nbt.remove("display");
            }
        }
        rename_cost = 1;
        op_cost += 1;
    } else if !trimmed_rename.is_empty() && !matches_default_name && trimmed_rename != current_name {
        let nbt = out.nbt.get_or_insert_with(NbtCompound::new);
        let mut display = nbt
            .get_compound("display")
            .cloned()
            .unwrap_or_else(NbtCompound::new);
        display.set_string("Name", &trimmed_rename);
        nbt.set_compound("display", display);
        rename_cost = 1;
        op_cost += 1;
    }

    if op_cost <= 0 {
        // ContainerRepair assigns maximumCost before clearing an unchanged result.
        return (None, prior_left.saturating_add(prior_right).min(i32::from(i16::MAX)) as i16);
    }

    // Exact vanilla `ContainerRepair.java:253-255`: rename-only operation
    // (`rename_cost == op_cost && rename_cost > 0`) caps maximumCost at 39!
    let mut total_cost_i32 = op_cost.saturating_add(prior_left).saturating_add(prior_right).max(1);
    if rename_cost == op_cost && rename_cost > 0 && total_cost_i32 >= 40 {
        total_cost_i32 = 39;
    }
    let total_cost = total_cost_i32.min(i32::from(i16::MAX)) as i16;
    let new_prior = prior_left.max(prior_right).wrapping_mul(2).wrapping_add(1);
    let nbt = out.nbt.get_or_insert_with(NbtCompound::new);
    nbt.set_int("RepairCost", new_prior);
    (Some(out), total_cost)
}

fn title_case_registry_name(reg: &str) -> String {
    reg.split('_')
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => {
                    let mut s = String::with_capacity(w.len());
                    s.extend(first.to_uppercase());
                    s.push_str(chars.as_str());
                    s
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Returns `true` when `rename_text` matches the item's vanilla 1.8.9 default English display name
/// (exact **case-sensitive** match per `ContainerRepair.java:242`, allowing case-only renames like
/// `"Diamond Sword"` -> `"DIAMOND SWORD"`!).
fn matches_default_item_display_name(item: &ItemStack, rename_text: &str) -> bool {
    let reg = item.item_name();
    // Vanilla 1.8.9 `en_US.lang` display name overrides where English name differs from registry name.
    const COLOR_NAMES: [&str; 16] = [
        "White",
        "Orange",
        "Magenta",
        "Light Blue",
        "Yellow",
        "Lime",
        "Pink",
        "Gray",
        "Light Gray",
        "Cyan",
        "Purple",
        "Blue",
        "Brown",
        "Green",
        "Red",
        "Black",
    ];
    let damage = item.damage;
    let exact_override: Option<&'static str> = match item.item_id {
        1 => Some(match damage {
            1 => "Granite",
            2 => "Polished Granite",
            3 => "Diorite",
            4 => "Polished Diorite",
            5 => "Andesite",
            6 => "Polished Andesite",
            _ => "Stone",
        }),
        2 => Some("Grass Block"),
        3 => Some(match damage {
            1 => "Coarse Dirt",
            2 => "Podzol",
            _ => "Dirt",
        }),
        5 => Some(match damage {
            1 => "Spruce Wood Planks",
            2 => "Birch Wood Planks",
            3 => "Jungle Wood Planks",
            4 => "Acacia Wood Planks",
            5 => "Dark Oak Wood Planks",
            _ => "Oak Wood Planks",
        }),
        6 => Some(match damage & 7 {
            1 => "Spruce Sapling",
            2 => "Birch Sapling",
            3 => "Jungle Sapling",
            4 => "Acacia Sapling",
            5 => "Dark Oak Sapling",
            _ => "Oak Sapling",
        }),
        12 => Some(if damage == 1 { "Red Sand" } else { "Sand" }),
        17 => Some(match damage & 3 {
            1 => "Spruce Wood",
            2 => "Birch Wood",
            3 => "Jungle Wood",
            _ => "Oak Wood",
        }),
        18 => Some(match damage & 3 {
            1 => "Spruce Leaves",
            2 => "Birch Leaves",
            3 => "Jungle Leaves",
            _ => "Oak Leaves",
        }),
        19 => Some(if damage == 1 { "Wet Sponge" } else { "Sponge" }),
        24 => Some(match damage {
            1 => "Chiseled Sandstone",
            2 => "Smooth Sandstone",
            _ => "Sandstone",
        }),
        25 => Some("Note Block"),
        27 => Some("Powered Rail"),
        30 => Some("Cobweb"),
        31 => Some(match damage {
            0 => "Shrub",
            2 => "Fern",
            _ => "Grass",
        }),
        37 => Some("Dandelion"),
        38 => Some(match damage {
            1 => "Blue Orchid",
            2 => "Allium",
            3 => "Azure Bluet",
            4 => "Red Tulip",
            5 => "Orange Tulip",
            6 => "White Tulip",
            7 => "Pink Tulip",
            8 => "Oxeye Daisy",
            _ => "Poppy",
        }),
        39 => Some("Mushroom"),
        40 => Some("Mushroom"),
        41 => Some("Block of Gold"),
        42 => Some("Block of Iron"),
        44 => Some(match damage & 7 {
            1 => "Sandstone Slab",
            2 => "Wooden Slab",
            3 => "Cobblestone Slab",
            4 => "Bricks Slab",
            5 => "Stone Bricks Slab",
            6 => "Nether Brick Slab",
            7 => "Quartz Slab",
            _ => "Stone Slab",
        }),
        45 => Some("Bricks"),
        46 => Some("TNT"),
        48 => Some("Moss Stone"),
        52 => Some("Monster Spawner"),
        53 => Some("Oak Wood Stairs"),
        57 => Some("Block of Diamond"),
        58 => Some("Crafting Table"),
        66 => Some("Rail"),
        67 => Some("Cobblestone Stairs"),
        72 => Some("Wooden Pressure Plate"),
        77 => Some("Button"),
        78 | 80 => Some("Snow"),
        82 => Some("Clay"),
        85 => Some("Oak Fence"),
        91 => Some("Jack o'Lantern"),
        96 => Some("Wooden Trapdoor"),
        97 => Some(match damage {
            1 => "Cobblestone Monster Egg",
            2 => "Stone Brick Monster Egg",
            3 => "Mossy Stone Brick Monster Egg",
            4 => "Cracked Stone Brick Monster Egg",
            5 => "Chiseled Stone Brick Monster Egg",
            _ => "Stone Monster Egg",
        }),
        98 => Some(match damage {
            1 => "Mossy Stone Bricks",
            2 => "Cracked Stone Bricks",
            3 => "Chiseled Stone Bricks",
            _ => "Stone Bricks",
        }),
        107 => Some("Oak Fence Gate"),
        109 => Some("Stone Brick Stairs"),
        111 => Some("Lily Pad"),
        116 => Some("Enchantment Table"),
        126 => Some(match damage & 7 {
            1 => "Spruce Wood Slab",
            2 => "Birch Wood Slab",
            3 => "Jungle Wood Slab",
            4 => "Acacia Wood Slab",
            5 => "Dark Oak Wood Slab",
            _ => "Oak Wood Slab",
        }),
        133 => Some("Block of Emerald"),
        134 => Some("Spruce Wood Stairs"),
        135 => Some("Birch Wood Stairs"),
        136 => Some("Jungle Wood Stairs"),
        139 => Some(if damage == 1 {
            "Mossy Cobblestone Wall"
        } else {
            "Cobblestone Wall"
        }),
        143 => Some("Button"),
        145 => Some(match damage {
            1 => "Slightly Damaged Anvil",
            2 => "Very Damaged Anvil",
            _ => "Anvil",
        }),
        147 => Some("Weighted Pressure Plate (Light)"),
        148 => Some("Weighted Pressure Plate (Heavy)"),
        152 => Some("Block of Redstone"),
        153 => Some("Nether Quartz Ore"),
        155 => Some(match damage {
            1 => "Chiseled Quartz Block",
            2 => "Pillar Quartz Block",
            _ => "Block of Quartz",
        }),
        161 => Some(if (damage & 3) == 1 {
            "Dark Oak Leaves"
        } else {
            "Acacia Leaves"
        }),
        162 => Some(if (damage & 3) == 1 {
            "Dark Oak Wood"
        } else {
            "Acacia Wood"
        }),
        163 => Some("Acacia Wood Stairs"),
        164 => Some("Dark Oak Wood Stairs"),
        165 => Some("Slime Block"),
        168 => Some(match damage {
            1 => "Prismarine Bricks",
            2 => "Dark Prismarine",
            _ => "Prismarine",
        }),
        170 => Some("Hay Bale"),
        172 => Some("Hardened Clay"),
        173 => Some("Block of Coal"),
        175 => Some(match damage & 7 {
            1 => "Lilac",
            2 => "Double Tallgrass",
            3 => "Large Fern",
            4 => "Rose Bush",
            5 => "Peony",
            _ => "Sunflower",
        }),
        179 => Some(match damage {
            1 => "Chiseled Red Sandstone",
            2 => "Smooth Red Sandstone",
            _ => "Red Sandstone",
        }),
        182 => Some("Red Sandstone Slab"),
        259 => Some("Flint and Steel"),
        263 => Some(if damage == 1 { "Charcoal" } else { "Coal" }),
        282 => Some("Mushroom Stew"),
        289 => Some("Gunpowder"),
        295 => Some("Seeds"),
        298 => Some("Leather Cap"),
        299 => Some("Leather Tunic"),
        300 => Some("Leather Pants"),
        301 => Some("Leather Boots"),
        318 => Some("Flint"),
        319 => Some("Raw Porkchop"),
        320 => Some("Cooked Porkchop"),
        322 => Some("Golden Apple"),
        324 => Some("Oak Door"),
        328 => Some("Minecart"),
        331 => Some("Redstone"),
        334 => Some("Leather"),
        335 => Some("Milk"),
        336 => Some("Brick"),
        337 => Some("Clay"),
        338 => Some("Sugar Canes"),
        342 => Some("Minecart with Chest"),
        343 => Some("Minecart with Furnace"),
        348 => Some("Glowstone Dust"),
        349 => Some(match damage {
            1 => "Raw Salmon",
            2 => "Clownfish",
            3 => "Pufferfish",
            _ => "Raw Fish",
        }),
        350 => Some(match damage {
            1 => "Cooked Salmon",
            _ => "Cooked Fish",
        }),
        351 => Some(match damage {
            0 => "Ink Sac",
            1 => "Rose Red",
            2 => "Cactus Green",
            3 => "Cocoa Beans",
            4 => "Lapis Lazuli",
            5 => "Purple Dye",
            6 => "Cyan Dye",
            7 => "Light Gray Dye",
            8 => "Gray Dye",
            9 => "Pink Dye",
            10 => "Lime Dye",
            11 => "Dandelion Yellow",
            12 => "Light Blue Dye",
            13 => "Magenta Dye",
            14 => "Orange Dye",
            15 => "Bone Meal",
            _ => "Ink Sac",
        }),
        356 => Some("Redstone Repeater"),
        358 => Some("Map"),
        360 => Some("Melon"),
        363 => Some("Raw Beef"),
        364 => Some("Steak"),
        365 => Some("Raw Chicken"),
        366 => Some("Cooked Chicken"),
        368 => Some("Ender Pearl"),
        373 => Some(if damage == 0 { "Water Bottle" } else { "Potion" }),
        381 => Some("Eye of Ender"),
        382 => Some("Glistering Melon"),
        384 => Some("Bottle o' Enchanting"),
        386 => Some("Book and Quill"),
        395 => Some("Empty Map"),
        397 => Some(match damage {
            1 => "Wither Skeleton Skull",
            2 => "Zombie Head",
            3 => "Head",
            4 => "Creeper Head",
            _ => "Skeleton Skull",
        }),
        398 => Some("Carrot on a Stick"),
        401 => Some("Firework Rocket"),
        402 => Some("Firework Star"),
        403 => Some("Enchanted Book"),
        404 => Some("Redstone Comparator"),
        405 => Some("Nether Brick"),
        406 => Some("Nether Quartz"),
        407 => Some("Minecart with TNT"),
        408 => Some("Minecart with Hopper"),
        411 => Some("Raw Rabbit"),
        412 => Some("Cooked Rabbit"),
        417 => Some("Iron Horse Armor"),
        418 => Some("Gold Horse Armor"),
        419 => Some("Diamond Horse Armor"),
        420 => Some("Lead"),
        421 => Some("Name Tag"),
        422 => Some("Minecart with Command Block"),
        423 => Some("Raw Mutton"),
        424 => Some("Cooked Mutton"),
        2256..=2267 => Some("Music Disc"),
        _ => None,
    };
    if let Some(name) = exact_override {
        if rename_text == name {
            return true;
        }
        if item.item_id != 373 {
            return false;
        }
    }
    // Colored blocks/items: Wool (35), Stained Glass (95), Stained Clay (159), Glass Pane (160), Carpet (171), Banner (425)
    if let Some(color) = COLOR_NAMES.get((damage & 15) as usize) {
        let suffix = match item.item_id {
            35 => Some("Wool"),
            95 => Some("Stained Glass"),
            159 => Some("Stained Clay"),
            160 => Some("Stained Glass Pane"),
            171 => Some("Carpet"),
            _ => None,
        };
        if let Some(suf) = suffix {
            let full = format!("{color} {suf}");
            return rename_text == full;
        }
        if item.item_id == 425 {
            // Banner item damage 0 = Black .. 15 = White (inverted dye order)
            let bcolor = COLOR_NAMES[15 - ((damage & 15) as usize)];
            let full = format!("{bcolor} Banner");
            return rename_text == full;
        }
    }
    // Potions (`373`): accept `"Potion of ..."` / `"Splash Potion of ..."` matching vanilla default potion name
    if item.item_id == 373 {
        return rename_text.starts_with("Potion of ")
            || rename_text.starts_with("Splash Potion of ")
            || rename_text.ends_with(" Potion");
    }
    // Spawn Eggs (`383`): accept `"Spawn <Mob>"`
    if item.item_id == 383 {
        return rename_text.starts_with("Spawn ");
    }
    // Exact case-sensitive Title-Case fallback (e.g. `"diamond_sword"` -> `"Diamond Sword"` ONLY,
    // allowing case-only renames like `"DIAMOND SWORD"`!).
    rename_text == title_case_registry_name(reg)
}

pub(crate) fn consume_anvil_inputs(player: &mut ConnectedPlayer) {
    let Some(win) = player.open_window.as_mut() else {
        return;
    };
    let OpenContainerKind::Anvil {
        slots, level_cost, ..
    } = &mut win.kind
    else {
        return;
    };
    let left_opt = slots[0].take();
    if let (Some(left), Some(mut right)) = (left_opt, slots[1].take()) {
        let max_d = max_tool_durability(left.item_id);
        let left_unbreakable = left
            .nbt
            .as_ref()
            .and_then(|n| n.get_byte("Unbreakable"))
            .is_some_and(|b| b != 0);
        if max_d > 0
            && !left_unbreakable
            && left.damage > 0
            && repair_material_matches(left.item_id, right.item_id)
        {
            let per_unit = (max_d / 4).max(1);
            let units = (i32::from(left.damage) + i32::from(per_unit) - 1) / i32::from(per_unit);
            let used = units.min(i32::from(right.count)) as u8;
            if right.count > used {
                right.count -= used;
                slots[1] = Some(right);
            }
        }
        // Vanilla `ContainerRepair.java:63-73`: when `materialCost == 0`, slot 1 is cleared (`None`).
    }
    slots[2] = None;
    *level_cost = 0;
}

fn villager_stack_matches_req(actual: &ItemStack, req: &ItemStack) -> bool {
    if actual.item_id != req.item_id || actual.damage != req.damage || actual.count < req.count {
        return false;
    }
    match (&req.nbt, &actual.nbt) {
        (None, _) => true,
        (Some(_), None) => false,
        (Some(req_nbt), Some(act_nbt)) => nbt_tag_matches_subset(
            &NbtTag::Compound(req_nbt.clone()),
            &NbtTag::Compound(act_nbt.clone()),
            false,
        ),
    }
}

/// Exact vanilla `InventoryMerchant.resetRecipeAndSlots` + `MerchantRecipeList.canRecipeBeUsed`
/// (`InventoryMerchant.java:136-166`, `MerchantRecipeList.java:18-49`).
/// Returns `(matched_offer_idx, buy_a_slot_idx, buy_b_slot_idx)` when a non-disabled offer matches:
/// - For single-item trades (`buy_b == None`), requires the second input slot to be `None`!
/// - Compares required NBT via subset match when present.
/// - Scans all offers when `selected_trade == 0` (otherwise checks `offers[selected_trade]` only).
fn find_matching_villager_trade(
    slots: &[Option<ItemStack>],
    offers: &[MerchantTrade],
    selected_trade: usize,
) -> Option<(usize, usize, usize)> {
    let (a_idx, b_idx) = if slots[0].is_none() {
        (1usize, 0usize)
    } else {
        (0usize, 1usize)
    };
    slots[a_idx].as_ref()?;

    let find_for_order = |i1: usize, i2: usize| -> Option<usize> {
        let s1 = slots[i1].as_ref()?;
        let s2 = slots[i2].as_ref();
        let offer_matches = |offer: &MerchantTrade| -> bool {
            if !villager_stack_matches_req(s1, &offer.buy_a) {
                return false;
            }
            match &offer.buy_b {
                None => s2.is_none(),
                Some(req_b) => s2.is_some_and(|st2| villager_stack_matches_req(st2, req_b)),
            }
        };
        if selected_trade > 0 && selected_trade < offers.len() {
            offer_matches(&offers[selected_trade]).then_some(selected_trade)
        } else {
            offers.iter().position(offer_matches)
        }
    };

    if let Some(oidx) = find_for_order(a_idx, b_idx)
        && offers[oidx].uses < offers[oidx].max_uses
    {
        return Some((oidx, a_idx, b_idx));
    }
    if slots[b_idx].is_some()
        && let Some(oidx) = find_for_order(b_idx, a_idx)
        && offers[oidx].uses < offers[oidx].max_uses
    {
        return Some((oidx, b_idx, a_idx));
    }
    None
}

pub(crate) fn consume_villager_trade_inputs(
    player: &mut ConnectedPlayer,
    world: &mut ServerWorld,
) -> Option<(i32, f64, f64, f64, i16)> {
    let win = player.open_window.as_mut()?;
    let OpenContainerKind::Villager {
        entity_id,
        slots,
        selected_trade,
        offers,
    } = &mut win.kind
    else {
        return None;
    };
    let offers_len = offers.len();
    let (matched_idx, idx_a, idx_b) =
        find_matching_villager_trade(slots, offers, *selected_trade)?;
    let offer = offers.get_mut(matched_idx)?;
    if let Some(mut sa) = slots[idx_a].take() {
        if sa.count > offer.buy_a.count {
            sa.count -= offer.buy_a.count;
            slots[idx_a] = Some(sa);
        }
    }
    if let Some(ref buy_b) = offer.buy_b
        && let Some(mut sb) = slots[idx_b].take()
    {
        if sb.count > buy_b.count {
            sb.count -= buy_b.count;
            slots[idx_b] = Some(sb);
        }
    }
    // Persist trade uses per villager entity atomically (preventing concurrent trade-use reset!)
    let uses_vec = world
        .villager_trade_uses
        .entry(*entity_id)
        .or_insert_with(|| vec![0; offers_len]);
    if uses_vec.len() < offers_len {
        uses_vec.resize(offers_len, 0);
    }
    uses_vec[matched_idx] = uses_vec[matched_idx].saturating_add(1);
    offer.uses = uses_vec[matched_idx];
    let used_first_time = offer.uses == 1;
    let updated_offers = offers.clone();
    let veid = *entity_id;
    slots[2] = None;
    player.add_stat("stat.tradedWithVillager", 1);
    // Exact vanilla `EntityVillager.useRecipe` (`EntityVillager.java:560-585`):
    // persist offers on villager, schedule 40-tick post-close restock/tier unlock on BOTH first use
    // AND 20% random branch (`villager_needs_init = true`), mark `willing_to_mate = true`, and add `+5` bonus XP!
    let mut xp_val = 3 + world.rng.next_int(4) as i16;
    let trigger_restock = used_first_time || world.rng.next_int(5) == 0;
    let extra = world.mob_extra.entry(veid).or_default();
    extra.villager_offers = updated_offers;
    extra.villager_last_buyer = Some(player.username.clone());
    if trigger_restock {
        extra.villager_time_until_reset = 40;
        extra.villager_needs_init = true;
        extra.villager_willing_to_mate = true;
        xp_val += 5;
    }
    let (vdim, vx, vy, vz) = world
        .mobs
        .iter()
        .find(|m| m.entity_id == veid)
        .map(|m| (m.dimension, m.x, m.y + 0.5, m.z))
        .unwrap_or((player.dimension, player.x, player.y + 0.5, player.z));
    Some((vdim, vx, vy, vz, xp_val))
}

/// Recompute container-derived outputs & `S31` properties after slot changes.
pub(crate) fn refresh_window_logic(player: &mut ConnectedPlayer, world: &mut ServerWorld, window_id: u8) {
    if window_id == 0 {
        player.inventory[0] = evaluate_crafting_grid(&player.inventory[1..5], 2);
        return;
    }
    let dimension = player.dimension;
    let gm = player.gamemode;
    let Some(win) = player.open_window.as_mut() else {
        return;
    };
    if win.window_id != window_id {
        return;
    }
    match &mut win.kind {
        OpenContainerKind::CraftingTable { slots, .. } => {
            let mut out = evaluate_crafting_grid(&slots[1..10], 3);
            // Exact vanilla `RecipesMapExtending.matches` (`RecipesMapExtending.java:47-48`):
            // cannot extend a map that is already at maximum scale `4`!
            if let Some(ref st) = out
                && is_map_scaling_stack(st)
                && world.maps.get(&st.damage).is_some_and(|m| m.scale >= 4)
            {
                out = None;
            }
            slots[0] = out;
        }
        OpenContainerKind::EnchantingTable {
            pos,
            slots,
            levels,
            seed,
        } => {
            // Exact vanilla `ContainerEnchantment.java:102` + `Item.isItemTool` / `ItemBook.isItemTool`:
            // stacked items (`count != 1`) are NEVER enchantable on an Enchanting Table!
            let item_id_opt = slots[0]
                .as_ref()
                .filter(|st| {
                    item_enchantability(st.item_id) > 0
                        && st.count == 1
                        && extract_enchantments(st).is_empty()
                })
                .map(|st| st.item_id);
            let mut clues = [-1i16; 3];
            if let Some(item_id) = item_id_opt {
                let shelves = count_nearby_bookshelves(dimension, *pos, world).min(15) as u8;
                // Vanilla `ContainerEnchantment.java:140-158`: exact shared RNG state for levels + clues!
                let offers = compute_enchanting_offers(*seed, item_id, shelves);
                for i in 0..3usize {
                    levels[i] = offers[i].level_cost as i16;
                    if offers[i].level_cost > 0 && offers[i].clue_enchant_id >= 0 {
                        clues[i] = ((offers[i].clue_enchant_id as i16) & 0xFF)
                            | (((offers[i].clue_level as i16) & 0xFF) << 8);
                    }
                }
            } else {
                *levels = [0, 0, 0];
            }
            let lvls = *levels;
            let s_val = (*seed & !0x0F) as i16;
            player.send(pkt_window_property(window_id, 0, lvls[0]));
            player.send(pkt_window_property(window_id, 1, lvls[1]));
            player.send(pkt_window_property(window_id, 2, lvls[2]));
            player.send(pkt_window_property(window_id, 3, s_val));
            player.send(pkt_window_property(window_id, 4, clues[0]));
            player.send(pkt_window_property(window_id, 5, clues[1]));
            player.send(pkt_window_property(window_id, 6, clues[2]));
        }
        OpenContainerKind::Anvil {
            slots,
            rename_text,
            level_cost,
            ..
        } => {
            let (out, cost) = compute_anvil_result_ex(
                slots[0].as_ref(),
                slots[1].as_ref(),
                rename_text,
                gm == 1,
            );
            // Survival rejects cost >= 40 as "Too Expensive!" while still sending S31 prop 0 = cost (C-P1-6).
            slots[2] = if cost >= 40 && gm != 1 { None } else { out };
            *level_cost = cost;
            let c_val = *level_cost;
            player.send(pkt_window_property(window_id, 0, c_val));
        }
        OpenContainerKind::Villager {
            slots,
            selected_trade,
            offers,
            ..
        } => {
            slots[2] = find_matching_villager_trade(slots, offers, *selected_trade)
                .map(|(oidx, _, _)| offers[oidx].sell.clone());
        }
        _ => {}
    }
}

/// Handle `C11PacketEnchantItem` (`0x11`): apply real enchantment NBT, deduct XP levels & lapis.
pub(crate) fn handle_enchant_item(
    conn_id: u64,
    window_id: u8,
    enchantment: i8,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    if !(0..=2).contains(&enchantment) {
        return;
    }
    let idx = enchantment as usize;
    let level_deduct = enchanting_lapis_cost(idx);
    let lapis_need = level_deduct as u8;

    let Some(p) = players.get_mut(&conn_id) else {
        return;
    };
    let gm = p.gamemode;
    // Exact vanilla `NetHandlerPlayServer.processEnchantItem` (`NetHandlerPlayServer.java:841-843`):
    // Spectators cannot enchant items.
    if gm == 3 {
        return;
    }
    let xp_lvl = p.xp_level;

    let (cost, cur_seed) = match p.open_window.as_ref() {
        Some(win) if win.window_id == window_id => match &win.kind {
            OpenContainerKind::EnchantingTable { levels, seed, .. } => (levels[idx], *seed),
            _ => return,
        },
        _ => return,
    };

    if cost <= 0 {
        return;
    }
    if gm != 1 && (xp_lvl < i32::from(cost) || xp_lvl < level_deduct) {
        return;
    }

    // Verify item in slot 0 & lapis (351:4) in slot 1 (in survival).
    let (item_id, has_lapis) = match p.open_window.as_ref() {
        Some(win) => match &win.kind {
            OpenContainerKind::EnchantingTable { slots, .. } => {
                let Some(ref item) = slots[0] else {
                    return;
                };
                if item_enchantability(item.item_id) <= 0
                    || item.count != 1
                    || !extract_enchantments(item).is_empty()
                {
                    return;
                }
                let lapis_ok = gm == 1
                    || slots[1].as_ref().is_some_and(|l| {
                        l.item_id == 351 && l.damage == 4 && l.count >= lapis_need
                    });
                (item.item_id, lapis_ok)
            }
            _ => return,
        },
        None => return,
    };
    if !has_lapis {
        return;
    }

    // Deterministic roll matching preview clue (`xpSeed + button`) + Book random-drop (`ContainerEnchantment.java:222`).
    let enchants: Vec<(i16, i16)> =
        roll_enchantments_for_table(cur_seed, idx, item_id, i32::from(cost))
            .into_iter()
            .map(|(eid, lvl)| (eid as i16, lvl))
            .collect();
    if enchants.is_empty() {
        return;
    }
    let next_seed = allocate_enchant_xp_seed(&mut world.rng);
    p.enchant_xp_seed = next_seed;

    if let Some(win) = p.open_window.as_mut()
        && let OpenContainerKind::EnchantingTable {
            slots,
            levels,
            seed,
            ..
        } = &mut win.kind
    {
        if let Some(mut item) = slots[0].take() {
            let list_key = if item.item_id == 340 {
                item.item_id = 403; // Book -> Enchanted Book
                "StoredEnchantments"
            } else {
                "ench"
            };
            let nbt = item.nbt.get_or_insert_with(NbtCompound::new);
            let mut list = Vec::with_capacity(enchants.len());
            for (eid, lvl) in enchants {
                let mut compound = NbtCompound::new();
                compound.set_short("id", eid);
                compound.set_short("lvl", lvl);
                list.push(NbtTag::Compound(compound));
            }
            nbt.set_list(list_key, list);
            slots[0] = Some(item);
        }
        if gm != 1
            && let Some(mut lapis) = slots[1].take()
        {
            if lapis.count > lapis_need {
                lapis.count -= lapis_need;
                slots[1] = Some(lapis);
            }
        }
        *levels = [0, 0, 0];
        *seed = next_seed;
    }

    // Exact vanilla `ContainerEnchantment.enchantItem` (`ContainerEnchantment.java:185-186`):
    // `player.removeExperienceLevel(button + 1)` runs even in Creative mode!
    add_player_xp_levels(p, -level_deduct);
    p.add_stat("stat.itemEnchanted", 1);

    p.send(pkt_window_property(window_id, 0, 0));
    p.send(pkt_window_property(window_id, 1, 0));
    p.send(pkt_window_property(window_id, 2, 0));
    p.send(pkt_window_property(window_id, 3, (next_seed & !0x0F) as i16));
    p.send(pkt_window_property(window_id, 4, -1));
    p.send(pkt_window_property(window_id, 5, -1));
    p.send(pkt_window_property(window_id, 6, -1));
    let items = collect_open_window_items(p, world);
    p.send(pkt_window_items(window_id, &items));
}

/// Handle `C17PacketCustomPayload` channels: `MC|ItemName`, `MC|Beacon`, `MC|TrSel`,
/// `MC|BEdit`, `MC|BSign`, and `MC|AdvCdm`.
pub(crate) fn handle_custom_payload(
    conn_id: u64,
    channel: &str,
    data: &[u8],
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    let mut cur = Cursor::new(data);
    match channel {
        "MC|ItemName" => {
            let filtered = if data.is_empty() {
                String::new()
            } else {
                let Ok(name) = read_string(&mut cur) else {
                    return;
                };
                filter_chat_allowed_chars(&name)
            };
            // Exact vanilla `NetHandlerPlayServer.java:1107-1110`: filter `ChatAllowedCharacters`
            // (`§` & control chars stripped) and ignore if Java UTF-16 `length() > 30`!
            if filtered.encode_utf16().count() > 30 {
                return;
            }
            let Some(p) = players.get_mut(&conn_id) else {
                return;
            };
            let wid = match p.open_window.as_mut() {
                Some(win) => match &mut win.kind {
                    OpenContainerKind::Anvil { rename_text, .. } => {
                        *rename_text = filtered;
                        win.window_id
                    }
                    _ => return,
                },
                None => return,
            };
            refresh_window_logic(p, world, wid);
            let out = get_window_slot(p, world, wid, 2);
            p.send(pkt_set_slot(wid as i8, 2, out.as_ref()));
        }
        "MC|Beacon" => {
            let (Ok(primary), Ok(secondary)) = (read_i32(&mut cur), read_i32(&mut cur)) else {
                return;
            };
            let (dim, bpos, wid, gm, has_payment) = {
                let Some(p) = players.get(&conn_id) else {
                    return;
                };
                let Some(win) = p.open_window.as_ref() else {
                    return;
                };
                let OpenContainerKind::Beacon { pos, slots } = &win.kind else {
                    return;
                };
                let paid = slots[0]
                    .as_ref()
                    .is_some_and(|s| matches!(s.item_id, 264 | 265 | 266 | 388));
                (i32::from(win.dimension), *pos, win.window_id, p.gamemode, paid)
            };
            let _ = gm;
            if !has_payment {
                return;
            }
            let levels = compute_beacon_pyramid_levels(dim, bpos, world);
            // Validate primary & secondary effect IDs against pyramid tier (C-P1-10, TileEntityBeacon.java)
            let valid_primary = match primary {
                0 => true,
                1 | 3 => levels >= 1,       // Speed, Haste
                11 | 8 => levels >= 2,      // Resistance, Jump Boost
                5 => levels >= 3,           // Strength
                _ => false,
            };
            let eff_primary = if valid_primary { primary } else { 0 };
            let valid_secondary = if levels >= 4 && eff_primary > 0 {
                secondary == 0 || secondary == 10 || secondary == eff_primary
            } else {
                secondary == 0
            };
            let eff_secondary = if valid_secondary && levels >= 4 && eff_primary > 0 {
                secondary
            } else {
                0
            };
            if levels <= 0 || (!valid_primary && primary != 0) {
                return;
            }
            if let Some(p) = players.get_mut(&conn_id)
                && let Some(win) = p.open_window.as_mut()
                && let OpenContainerKind::Beacon { slots, .. } = &mut win.kind
                && let Some(mut pay) = slots[0].take()
            {
                if pay.count > 1 {
                    pay.count -= 1;
                    slots[0] = Some(pay);
                }
            }
            let key = (dim as i8, bpos);
            let (prev_l, l, pr, sc) = {
                let st = world.beacons.entry(key).or_default();
                let prev = st.levels;
                st.levels = levels;
                st.primary = eff_primary;
                st.secondary = eff_secondary;
                (prev, st.levels, st.primary, st.secondary)
            };
            // Vanilla `TileEntityBeacon.updateSegmentColors` (`TileEntityBeacon.java:158-163`):
            // grant `achievement.fullBeacon` when reaching tier 4!
            if l == 4 && prev_l < 4 {
                grant_full_beacon_achievement_near(dim, bpos, players);
            }
            world.mark_chunk_dirty_at(dim as i8, bpos);
            // Broadcast S35 UpdateTileEntity (action=3 Beacon) to dimension players (C-P1-10).
            let mut bnbt = NbtCompound::new();
            bnbt.set_string("id", "Beacon");
            bnbt.set_int("x", bpos.x);
            bnbt.set_int("y", bpos.y);
            bnbt.set_int("z", bpos.z);
            bnbt.set_int("Levels", i32::from(l));
            bnbt.set_int("Primary", pr);
            bnbt.set_int("Secondary", sc);
            broadcast_dim(players, dim, &pkt_update_tile_entity(bpos, 3, Some(&bnbt)));

            if let Some(p) = players.get(&conn_id) {
                p.send(pkt_window_property(wid, 0, l));
                p.send(pkt_window_property(wid, 1, pr as i16));
                p.send(pkt_window_property(wid, 2, sc as i16));
                let items = collect_open_window_items(p, world);
                p.send(pkt_window_items(wid, &items));
            }
        }
        "MC|TrSel" => {
            let Ok(idx) = read_i32(&mut cur) else {
                return;
            };
            let Some(p) = players.get_mut(&conn_id) else {
                return;
            };
            let wid = match p.open_window.as_mut() {
                Some(win) => match &mut win.kind {
                    OpenContainerKind::Villager {
                        selected_trade,
                        offers,
                        ..
                    } => {
                        if idx >= 0 && (idx as usize) < offers.len() {
                            *selected_trade = idx as usize;
                        }
                        win.window_id
                    }
                    _ => return,
                },
                None => return,
            };
            refresh_window_logic(p, world, wid);
            let out = get_window_slot(p, world, wid, 2);
            p.send(pkt_set_slot(wid as i8, 2, out.as_ref()));
        }
        "MC|BEdit" | "MC|BSign" => {
            let Ok(Some(sent_book)) = read_item_stack(&mut cur) else {
                return;
            };
            // Vanilla `NetHandlerPlayServer.java:976-1025`:
            // - `MC|BEdit`: sent item MUST be Writable Book (`386`), held MUST be `386`, valid `pages` list.
            // - `MC|BSign`: sent item MUST be Written Book (`387`), held MUST be `386`, valid `pages` list & `title` (1..=16 chars).
            let expected_sent_id = if channel == "MC|BEdit" { 386 } else { 387 };
            if sent_book.item_id != expected_sent_id {
                return;
            }
            let Some(sent_nbt) = sent_book.nbt else {
                return;
            };
            let Some(pages) = sent_nbt.get_list("pages") else {
                return;
            };
            for page in pages {
                match page {
                    NbtTag::String(s) if s.len() <= 32767 => {}
                    _ => return,
                }
            }
            // Exact vanilla `NetHandlerPlayServer.java:1011` -> `ItemEditableBook.validBookTagContents`
            // (`ItemEditableBook.java:22-31`): requires `title` (non-null, `len <= 32`) AND `author` string tag!
            let sign_title = if channel == "MC|BSign" {
                let Some(title) = sent_nbt.get_string("title") else {
                    return;
                };
                if title.is_empty()
                    || title.encode_utf16().count() > 32
                    || sent_nbt.get_string("author").is_none()
                {
                    return;
                }
                Some(title.to_string())
            } else {
                None
            };
            let Some(p) = players.get_mut(&conn_id) else {
                return;
            };
            let slot_idx = 36 + (p.held_slot as usize).min(8);
            let Some(held) = p.inventory[slot_idx].as_mut() else {
                return;
            };
            if held.item_id != 386 {
                return;
            }
            let nbt = held.nbt.get_or_insert_with(NbtCompound::new);
            nbt.set_list("pages", pages.to_vec());
            if let Some(title) = sign_title {
                held.item_id = 387; // Written Book
                nbt.set_string("author", &p.username);
                nbt.set_string("title", &title);
            }
            let updated = held.clone();
            p.send(pkt_set_slot(0, slot_idx as i16, Some(&updated)));
        }
        "MC|AdvCdm" => {
            let Some((allow, dim)) = players
                .get(&conn_id)
                .map(|p| (p.gamemode == 1 && world.config.allow_cheats, p.dimension))
            else {
                return;
            };
            if !allow {
                if let Some(p) = players.get(&conn_id) {
                    p.send(pkt_chat(r#"{"translate":"advMode.notAllowed"}"#, 0));
                }
                return;
            }
            let Ok(mode) = read_u8(&mut cur) else {
                return;
            };
            if mode == 0
                && let (Ok(x), Ok(y), Ok(z), Ok(cmd), Ok(track)) = (
                    read_i32(&mut cur),
                    read_i32(&mut cur),
                    read_i32(&mut cur),
                    read_string(&mut cur),
                    read_bool(&mut cur),
                )
            {
                let pos = BlockPos::new(x, y, z);
                // Verify target block is actually a Command Block (137) in player's dimension (C-P1-12).
                if (world.get_block_in_dim(dim, pos) >> 4) != 137 {
                    return;
                }
                world.command_blocks.insert((dim as i8, pos), (cmd.clone(), track));
                // Exact vanilla `CommandBlockLogic.setCommand` (`CommandBlockLogic.java:72-75`):
                // editing a command resets `SuccessCount` to `0` (and clears `LastOutput` if `!track`)!
                let meta = world
                    .command_block_meta
                    .entry((dim as i8, pos))
                    .or_insert_with(|| (0, String::new()));
                meta.0 = 0;
                if !track {
                    meta.1.clear();
                }
                let last_out_snapshot = meta.1.clone();
                world.mark_chunk_dirty_at(dim as i8, pos);
                update_comparators_around_in_dim(dim, pos, world, players);
                let mut cnbt = NbtCompound::new();
                cnbt.set_string("id", "Control");
                cnbt.set_int("x", pos.x);
                cnbt.set_int("y", pos.y);
                cnbt.set_int("z", pos.z);
                cnbt.set_string("Command", &cmd);
                cnbt.set_int("SuccessCount", 0);
                cnbt.set_byte("TrackOutput", if track { 1 } else { 0 });
                if track && !last_out_snapshot.is_empty() {
                    cnbt.set_string("LastOutput", &last_out_snapshot);
                }
                broadcast_dim(players, dim, &pkt_update_tile_entity(pos, 2, Some(&cnbt)));
                if let Some(p) = players.get(&conn_id) {
                    p.send(pkt_chat_text(
                        &format!("Command set: {cmd}"),
                        None,
                        0,
                    ));
                }
            } else if mode == 1
                && let (Ok(entity_id), Ok(cmd), Ok(track)) = (
                    read_i32(&mut cur),
                    read_string(&mut cur),
                    read_bool(&mut cur),
                )
            {
                // Command Block Minecart (mode == 1) (`NetHandlerPlayServer.java:1066-1071`):
                // MUST verify `VehicleKind::CommandBlockMinecart` in player's dimension and store command
                // on the minecart entity (`vehicle_extra`), NEVER in `world.command_blocks` at its block pos!
                if let Some((vdim, vpos)) = world
                    .vehicles
                    .iter()
                    .find(|v| {
                        v.entity_id == entity_id
                            && v.kind == VehicleKind::CommandBlockMinecart
                            && v.dimension == dim
                    })
                    .map(|v| {
                        (
                            v.dimension,
                            BlockPos::new(
                                v.x.floor() as i32,
                                v.y.floor() as i32,
                                v.z.floor() as i32,
                            ),
                        )
                    })
                {
                    let last_out = {
                        let vex = world.vehicle_extra.entry(entity_id).or_default();
                        vex.command_block_command = cmd.clone();
                        vex.command_block_track_output = track;
                        vex.command_block_success_count = 0;
                        if !track {
                            vex.command_block_last_output.clear();
                        }
                        vex.command_block_last_output.clone()
                    };
                    broadcast_dim(players, vdim, &pkt_entity_metadata_string(entity_id, 23, &cmd));
                    broadcast_dim(
                        players,
                        vdim,
                        &pkt_entity_metadata_string(entity_id, 24, &last_out),
                    );
                    update_comparators_around_in_dim(vdim, vpos, world, players);
                    if let Some(p) = players.get(&conn_id) {
                        p.send(pkt_chat_text(
                            &format!("Command set: {cmd}"),
                            None,
                            0,
                        ));
                    }
                }
            }
        }
        _ => {}
    }
}

/// Vanilla 1.8.9 potion brewing transition: `(bottle_damage, ingredient_item_id, ingredient_damage) -> new_bottle_damage`,
/// delegated to `valkyria-inventory`.
pub(crate) fn brew_potion_result(bottle_dmg: i16, ing_id: i16, ing_dmg: i16) -> Option<i16> {
    apply_brewing_ingredient_stack(bottle_dmg, &ItemStack::new(ing_id, 1, ing_dmg))
}

pub(crate) fn brewing_can_brew(inv: &[Option<ItemStack>]) -> bool {
    let Some(ing) = inv.get(3).and_then(|s| s.as_ref()) else {
        return false;
    };
    (0..3).any(|i| {
        inv.get(i)
            .and_then(|s| s.as_ref())
            .is_some_and(|b| b.item_id == 373 && brew_potion_result(b.damage, ing.item_id, ing.damage).is_some())
    })
}

/// Update bottle visual metadata bits `0..=2` on Brewing Stand (`117`) in `dim` immediately (C-P1-11).
pub(crate) fn sync_brewing_stand_bottle_meta(
    dimension: i32,
    pos: BlockPos,
    world: &mut ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) {
    let cur_state = world.get_block_in_dim(dimension, pos);
    if (cur_state >> 4) != 117 {
        return;
    }
    let inv_snap = world.get_or_init_tile_inventory_in_dim(dimension, pos, 4).clone();
    let mut bottle_meta = 0u16;
    for (i, slot) in inv_snap.iter().take(3).enumerate() {
        if slot.is_some() {
            bottle_meta |= 1u16 << i;
        }
    }
    let new_block_state = (117 << 4) | bottle_meta;
    if new_block_state != cur_state {
        world.set_block_in_dim(dimension, pos, new_block_state);
        broadcast_dim(players, dimension, &pkt_block_change(pos, new_block_state));
    }
}

/// Tick all Brewing Stands (`117`): 400-tick brew timer (`S31 prop 0`) transforming potions!
pub(crate) fn tick_brewing(world: &mut ServerWorld, players: &HashMap<u64, ConnectedPlayer>) {
    // Collect ALL known Brewing Stand positions (from `world.brewing_stands` AND any `tile_inventories` on block `117`,
    // matching `tick_furnaces` so hopper-fed stands work even if never opened by a player!).
    let mut positions: Vec<(i8, BlockPos)> = world.brewing_stands.keys().copied().collect();
    let tile_keys: Vec<(i8, BlockPos)> = world.tile_inventories.keys().copied().collect();
    for (dim, pos) in tile_keys {
        if (world.get_block_in_dim(i32::from(dim), pos) >> 4) == 117
            && !positions.contains(&(dim, pos))
        {
            positions.push((dim, pos));
        }
    }
    if positions.is_empty() {
        return;
    }
    for (dim_i8, pos) in positions {
        let dim = i32::from(dim_i8);
        let key = (dim_i8, pos);
        let cur_state = world.get_block_in_dim(dim, pos);
        if (cur_state >> 4) != 117 {
            world.brewing_stands.remove(&key);
            continue;
        }
        let inventory = world.get_or_init_tile_inventory_in_dim(dim, pos, 4).clone();
        let can_brew = brewing_can_brew(&inventory);
        // Pack item_id + damage (`(id << 4) | (dmg & 0x0F)`) so Pufferfish (`349:3`) vs Raw Fish (`349:0`) is detected!
        let ing_id = inventory[3]
            .as_ref()
            .map(|s| (s.item_id << 4) | (s.damage & 0x0F))
            .unwrap_or(0);

        let (finished, send_prop, brew_time_now) = {
            let st = world.brewing_stands.entry(key).or_default();
            let prev_brew_time = st.brew_time;
            let mut finished = false;
            if st.brew_time > 0 {
                // Exact vanilla `TileEntityBrewingStand.update` (`TileEntityBrewingStand.java:52-63`):
                // decrement `brewTime` FIRST before checking `brewTime == 0`, `!canBrew()`, or ingredient change!
                st.brew_time -= 1;
                if st.brew_time == 0 {
                    finished = true;
                } else if !can_brew || st.ingredient_id != ing_id {
                    st.brew_time = 0;
                    st.ingredient_id = 0;
                }
            } else if can_brew {
                st.brew_time = 400;
                st.ingredient_id = ing_id;
            }
            let brew_time_now = st.brew_time;
            // Exact vanilla `ContainerBrewingStand.detectAndSendChanges` (`ContainerBrewingStand.java:44-49`):
            // emit `S31(prop=0, brew_time)` EVERY tick whenever `brew_time` changes!
            let send_prop = brew_time_now != prev_brew_time;
            (finished, send_prop, brew_time_now)
        };

        if finished || send_prop {
            world.mark_chunk_dirty_at(dim_i8, pos);
        }

        if finished && can_brew {
            let inv_mut = world.get_or_init_tile_inventory_in_dim(dim, pos, 4);
            if let Some(ing) = inv_mut[3].clone() {
                for slot in inv_mut.iter_mut().take(3) {
                    if let Some(bottle) = slot.as_mut()
                        && bottle.item_id == 373
                        && let Some(new_dmg) =
                            brew_potion_result(bottle.damage, ing.item_id, ing.damage)
                    {
                        bottle.damage = new_dmg;
                    }
                }
                if let Some(mut ing_stack) = inv_mut[3].take() {
                    if let Some(rem) = crafting_container_item(ing_stack.item_id) {
                        inv_mut[3] = Some(rem);
                    } else if ing_stack.count > 1 {
                        ing_stack.count -= 1;
                        inv_mut[3] = Some(ing_stack);
                    }
                }
            }
            update_comparators_around_in_dim(dim, pos, world, players);
            for p in players.values() {
                if let Some(ref win) = p.open_window
                    && win.dimension == dim_i8
                    && matches!(win.kind, OpenContainerKind::TileBlock(block_pos) if block_pos == pos)
                {
                    let items = collect_open_window_items(p, world);
                    p.send(pkt_window_items(win.window_id, &items));
                }
            }
        }

        // Exact vanilla `TileEntityBrewingStand.update` (`TileEntityBrewingStand.java:69-84`):
        // keep `HAS_BOTTLE` block metadata synced even when bottles are inserted/extracted by Hoppers!
        sync_brewing_stand_bottle_meta(dim, pos, world, players);

        if send_prop {
            for p in players.values() {
                if let Some(ref win) = p.open_window
                    && win.dimension == dim_i8
                    && matches!(win.kind, OpenContainerKind::TileBlock(block_pos) if block_pos == pos)
                {
                    p.send(pkt_window_property(win.window_id, 0, brew_time_now));
                }
            }
        }
    }
}

