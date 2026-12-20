//! Minecraft 1.8.9 advanced container mechanics: Anvil (`ContainerRepair`),
//! Enchanting Table (`ContainerEnchantment` + `EnchantmentHelper`), Brewing Stand
//! (`TileEntityBrewingStand` + `PotionHelper`), and Furnace (`TileEntityFurnace` +
//! `FurnaceRecipes`).
//!
//! All formulas, RNG sequences, bit-flag operations, enchantability tables, fuel burn
//! times, and smelting recipes are verified line-for-line against decompiled vanilla
//! Minecraft 1.8.9 source.

use valkyria_nbt::combat_and_enchants::{EnchantmentId, item_max_durability};
use valkyria_nbt::item_registry::{
    is_armor, is_axe, is_bow, is_pickaxe, is_shovel, is_sword, item_name,
};
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};

// ============================================================================
// Common Item ID Constants (Vanilla 1.8.9)
// ============================================================================

/// Vanilla 1.8.9 item ID for an empty bucket (`Items.bucket`).
pub const ITEM_ID_BUCKET: i16 = 325;
/// Vanilla 1.8.9 item ID for a water bucket (`Items.water_bucket`).
pub const ITEM_ID_WATER_BUCKET: i16 = 326;
/// Vanilla 1.8.9 item ID for a lava bucket (`Items.lava_bucket`).
pub const ITEM_ID_LAVA_BUCKET: i16 = 327;
/// Vanilla 1.8.9 item ID for a plain book (`Items.book`).
pub const ITEM_ID_BOOK: i16 = 340;
/// Vanilla 1.8.9 item ID for a fishing rod (`Items.fishing_rod`).
pub const ITEM_ID_FISHING_ROD: i16 = 346;
/// Vanilla 1.8.9 item ID for a potion (`Items.potionitem`).
pub const ITEM_ID_POTION: i16 = 373;
/// Vanilla 1.8.9 item ID for an enchanted book (`Items.enchanted_book`).
pub const ITEM_ID_ENCHANTED_BOOK: i16 = 403;

/// Vanilla 1.8.9 Anvil level cost cap in Survival mode (`>= 40` is "Too Expensive!").
pub const ANVIL_TOO_EXPENSIVE_LEVEL: i32 = 40;
/// Vanilla 1.8.9 Brewing Stand cycle duration in ticks (`TileEntityBrewingStand.brewTime`).
pub const BREWING_DURATION_TICKS: u16 = 400;
/// Vanilla 1.8.9 Furnace default cook time per item in ticks (`TileEntityFurnace.getCookTime`).
pub const FURNACE_COOK_TIME_TICKS: u16 = 200;

// ============================================================================
// 1. Anvil (`net.minecraft.inventory.ContainerRepair::updateRepairOutput`)
// ============================================================================

/// Output of [`compute_anvil_output`], matching `ContainerRepair::updateRepairOutput`.
#[derive(Debug, Clone, PartialEq)]
pub struct AnvilResult {
    /// Resulting output stack for Anvil slot 2, or `None` if no valid operation / too expensive.
    pub output: Option<ItemStack>,
    /// Experience level cost (`ContainerRepair.maximumCost`).
    pub level_cost: i32,
    /// Number of right-slot repair material units consumed (`ContainerRepair.materialCost`).
    /// `0` means the entire right slot (if present) is consumed on pickup.
    pub material_cost: i32,
    /// `true` when `level_cost >= 40` in Survival mode (`!is_creative`), gating output to `None`.
    pub too_expensive: bool,
}

impl AnvilResult {
    const fn empty() -> Self {
        Self {
            output: None,
            level_cost: 0,
            material_cost: 0,
            too_expensive: false,
        }
    }
}

/// Return the vanilla 1.8.9 `RepairCost` prior-work penalty stored on `stack` (default `0`).
///
/// Mirrors `ItemStack.getRepairCost()`.
pub fn get_repair_cost(stack: &ItemStack) -> i32 {
    stack
        .nbt
        .as_ref()
        .and_then(|nbt| nbt.get_int("RepairCost"))
        .unwrap_or(0)
}

/// Set the `RepairCost` prior-work penalty integer tag on `stack`.
///
/// Mirrors `ItemStack.setRepairCost(int)`.
pub fn set_repair_cost(stack: &mut ItemStack, cost: i32) {
    stack
        .nbt
        .get_or_insert_with(NbtCompound::new)
        .set_int("RepairCost", cost);
}

/// Compute the next prior-work penalty value (`2 * n + 1`) from `current_repair_cost`.
#[inline]
const fn next_repair_cost(current_repair_cost: i32) -> i32 {
    current_repair_cost.wrapping_mul(2).wrapping_add(1)
}

/// Return `true` if `stack` is damageable in vanilla 1.8.9 (`ItemStack.isItemStackDamageable`).
#[inline]
fn is_item_stack_damageable(stack: &ItemStack) -> bool {
    item_max_durability(stack.item_id).is_some() && !stack.is_unbreakable()
}

/// Return the vanilla 1.8.9 anvil repair material item ID (`Item.getIsRepairable`) for `tool_or_armor_id`.
///
/// Matches `ItemTool.getIsRepairable`, `ItemSword.getIsRepairable`, and `ItemArmor.getIsRepairable`:
/// - Wood tools & sword (`268..=271`) -> Planks (`5`)
/// - Stone tools & sword (`272..=275`) -> Cobblestone (`4`)
/// - Iron tools & sword (`256..=258, 267`) -> Iron Ingot (`265`)
/// - Gold tools & sword (`283..=286`) -> Gold Ingot (`266`)
/// - Diamond tools & sword (`276..=279`) -> Diamond (`264`)
/// - Leather armor (`298..=301`) -> Leather (`334`)
/// - Chainmail & Iron armor (`302..=309`) -> Iron Ingot (`265`)
/// - Diamond armor (`310..=313`) -> Diamond (`264`)
/// - Gold armor (`314..=317`) -> Gold Ingot (`266`)
/// - Note: `ItemHoe` does not override `getIsRepairable` in vanilla 1.8.9 and returns `None`.
pub const fn repair_material_for_item(item_id: i16) -> Option<i16> {
    match item_id {
        // Wood sword, shovel, pickaxe, axe -> Planks (5)
        268 | 269 | 270 | 271 => Some(5),
        // Stone sword, shovel, pickaxe, axe -> Cobblestone (4)
        272 | 273 | 274 | 275 => Some(4),
        // Iron shovel, pickaxe, axe, sword -> Iron Ingot (265)
        256 | 257 | 258 | 267 => Some(265),
        // Gold sword, shovel, pickaxe, axe -> Gold Ingot (266)
        283 | 284 | 285 | 286 => Some(266),
        // Diamond sword, shovel, pickaxe, axe -> Diamond (264)
        276 | 277 | 278 | 279 => Some(264),
        // Leather armor -> Leather (334)
        298..=301 => Some(334),
        // Chainmail & Iron armor -> Iron Ingot (265)
        302..=309 => Some(265),
        // Diamond armor -> Diamond (264)
        310..=313 => Some(264),
        // Gold armor -> Gold Ingot (266)
        314..=317 => Some(266),
        _ => None,
    }
}

/// Return `true` if `material_id` can repair `target_id` on a vanilla 1.8.9 anvil.
#[inline]
pub const fn is_repairable_by(target_id: i16, material_id: i16) -> bool {
    match repair_material_for_item(target_id) {
        Some(expected) => expected == material_id,
        None => false,
    }
}

/// Vanilla 1.8.9 anvil enchantment cost multiplier per level from `Enchantment.getWeight()`.
///
/// Mirrors `ContainerRepair.updateRepairOutput` lines 208–231:
/// - Weight `1` (Very Rare: Thorns, Silk Touch, Infinity): `8` (book: `4`)
/// - Weight `2` (Rare: Blast Prot, Respiration, Aqua Affinity, Depth Strider, Fire Aspect,
///   Looting, Fortune, Punch, Flame, Luck of the Sea, Lure): `4` (book: `2`)
/// - Weight `5` (Uncommon: Fire Prot, Feather Falling, Projectile Prot, Smite, Bane,
///   Knockback, Unbreaking): `2` (book: `1`)
/// - Weight `10` (Common: Protection, Sharpness, Efficiency, Power): `1` (book: `1`)
const fn anvil_enchant_cost_multiplier(ench: EnchantmentId, from_book: bool) -> i32 {
    let base = match ench.weight() {
        1 => 8,
        2 => 4,
        5 => 2,
        10 => 1,
        _ => 0,
    };
    if from_book {
        let half = base / 2;
        if half < 1 { 1 } else { half }
    } else {
        base
    }
}

/// Compute the exact Minecraft 1.8.9 Anvil output, level cost, material cost, and
/// "Too Expensive" status (`ContainerRepair::updateRepairOutput`).
///
/// - `rename_text`:
///   - `None`: keep the left item's existing name (no rename cost).
///   - `Some(s)` where `s.trim().is_empty()`: clear custom name if present (`+1` level), matching
///     `StringUtils.isBlank(repairedItemName)` in vanilla.
///   - `Some(s)` non-blank: set custom `display.Name` to `s` if different from the left item's
///     current custom name (`+1` level).
/// - `is_creative`: bypasses enchantment applicability restrictions and the `>= 40` level cap,
///   matching `thePlayer.capabilities.isCreativeMode`.
pub fn compute_anvil_output(
    left: Option<&ItemStack>,
    right: Option<&ItemStack>,
    rename_text: Option<&str>,
    is_creative: bool,
) -> AnvilResult {
    let Some(left) = left.filter(|s| !s.is_empty()) else {
        return AnvilResult::empty();
    };
    let right = right.filter(|s| !s.is_empty());

    let mut output = left.clone();
    let mut left_enchants = get_stack_enchantments_ordered(&output);

    let mut op_cost: i32 = 0; // ContainerRepair.java var9
    let prior_work_cost: i32 = get_repair_cost(left) + right.map_or(0, get_repair_cost); // var10
    let mut rename_cost: i32 = 0; // var11
    let mut material_cost: i32 = 0;

    if let Some(right) = right {
        let right_is_book = right.item_id == ITEM_ID_ENCHANTED_BOOK
            && !get_stack_enchantments_ordered(right).is_empty();

        if is_item_stack_damageable(&output) && is_repairable_by(left.item_id, right.item_id) {
            let max_dmg = item_max_durability(output.item_id).unwrap_or(0) as i32;
            let mut repair_per_unit = (output.damage as i32).min(max_dmg / 4);
            if repair_per_unit <= 0 {
                return AnvilResult::empty();
            }

            let mut used = 0i32;
            while repair_per_unit > 0 && used < i32::from(right.count) {
                let new_dmg = (output.damage as i32) - repair_per_unit;
                output.damage = new_dmg.max(0) as i16;
                op_cost += 1;
                repair_per_unit = (output.damage as i32).min(max_dmg / 4);
                used += 1;
            }
            material_cost = used;
        } else {
            if !right_is_book
                && (output.item_id != right.item_id || !is_item_stack_damageable(&output))
            {
                return AnvilResult::empty();
            }

            if is_item_stack_damageable(&output) && !right_is_book {
                let max_dmg = item_max_durability(output.item_id).unwrap_or(0) as i32;
                let left_remaining = max_dmg - (left.damage as i32);
                let right_remaining = max_dmg - (right.damage as i32);
                let combined = left_remaining + right_remaining + max_dmg * 12 / 100;
                let new_dmg = (max_dmg - combined).max(0);
                if new_dmg < (output.damage as i32) {
                    output.damage = new_dmg as i16;
                    op_cost += 2;
                }
            }

            let right_enchants = get_stack_enchantments_ordered(right);
            for (ench_id, right_lvl) in right_enchants {
                let Some(ench) = EnchantmentId::from_id(ench_id) else {
                    continue;
                };

                let left_lvl = ordered_map_get(&left_enchants, ench_id).unwrap_or(0) as i32;
                let right_lvl_i32 = right_lvl as i32;
                let mut combined_lvl = if left_lvl == right_lvl_i32 {
                    right_lvl_i32 + 1
                } else {
                    right_lvl_i32.max(left_lvl)
                };

                let mut can_apply = ench.can_apply_to_item(left.item_id);
                if is_creative || left.item_id == ITEM_ID_ENCHANTED_BOOK {
                    can_apply = true;
                }

                // Vanilla 1.8.9 ContainerRepair.java lines 190-195 (client 194-199):
                // Directed `ench.canApplyTogether(existing)` — every incompatible enchantment
                // present on the left item blocks application and adds +1 to op_cost.
                // Note vanilla 1.8.9 asymmetry: `SilkTouch` only rejects `Fortune` (allowing
                // right-hand `SilkTouch` onto a `Looting`/`LuckOfTheSea` book), while
                // `Looting`/`LuckOfTheSea` reject `SilkTouch` in the reverse direction.
                for &(existing_id, _) in &left_enchants {
                    if existing_id != ench_id
                        && let Some(existing_ench) = EnchantmentId::from_id(existing_id)
                        && !ench.can_apply_together(existing_ench)
                    {
                        can_apply = false;
                        op_cost += 1;
                    }
                }

                if can_apply {
                    let max_lvl = ench.max_level() as i32;
                    if combined_lvl > max_lvl {
                        combined_lvl = max_lvl;
                    }

                    ordered_map_set(&mut left_enchants, ench_id, combined_lvl as i16);
                    let mult = anvil_enchant_cost_multiplier(ench, right_is_book);
                    op_cost += mult * combined_lvl;
                }
            }
        }
    }

    // Rename handling (ContainerRepair.java lines 240-250)
    if let Some(name) = rename_text {
        if name.trim().is_empty() {
            if left.display_name().is_some() {
                rename_cost = 1;
                op_cost += rename_cost;
                clear_stack_custom_name(&mut output);
            }
        } else if name != left.display_name().unwrap_or_else(|| item_name(left.item_id)) {
            rename_cost = 1;
            op_cost += rename_cost;
            set_stack_display_name(&mut output, name);
        }
    }

    let mut level_cost = prior_work_cost + op_cost;
    if op_cost <= 0 {
        return AnvilResult {
            output: None,
            level_cost,
            material_cost,
            too_expensive: false,
        };
    }

    // Vanilla 1.8.9 rename-only cap: renaming alone never exceeds 39 levels.
    if rename_cost == op_cost && rename_cost > 0 && level_cost >= ANVIL_TOO_EXPENSIVE_LEVEL {
        level_cost = ANVIL_TOO_EXPENSIVE_LEVEL - 1;
    }

    if level_cost >= ANVIL_TOO_EXPENSIVE_LEVEL && !is_creative {
        return AnvilResult {
            output: None,
            level_cost,
            material_cost,
            too_expensive: true,
        };
    }

    // Prior-work penalty update (ContainerRepair.java lines 265-274)
    let mut new_repair_cost = get_repair_cost(&output);
    if let Some(r) = right {
        let r_cost = get_repair_cost(r);
        if new_repair_cost < r_cost {
            new_repair_cost = r_cost;
        }
    }
    new_repair_cost = next_repair_cost(new_repair_cost);
    set_repair_cost(&mut output, new_repair_cost);
    set_stack_enchantments_ordered(&left_enchants, &mut output);

    AnvilResult {
        output: Some(output),
        level_cost,
        material_cost,
        too_expensive: false,
    }
}

/// Extract enchantments in insertion order, matching `EnchantmentHelper.getEnchantments`:
/// reads `"StoredEnchantments"` for `enchanted_book`, `"ench"` for all other items.
fn get_stack_enchantments_ordered(stack: &ItemStack) -> Vec<(i16, i16)> {
    let key = if stack.item_id == ITEM_ID_ENCHANTED_BOOK {
        "StoredEnchantments"
    } else {
        "ench"
    };
    let Some(list) = stack.nbt.as_ref().and_then(|nbt| nbt.get_list(key)) else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(list.len());
    for tag in list {
        if let NbtTag::Compound(entry) = tag {
            let id = entry.get("id").and_then(NbtTag::as_i16_lossy).unwrap_or(0);
            let lvl = entry.get("lvl").and_then(NbtTag::as_i16_lossy).unwrap_or(0);
            ordered_map_set(&mut out, id, lvl);
        }
    }
    out
}

/// Write ordered enchantments back to `stack`, matching `EnchantmentHelper.setEnchantments`.
fn set_stack_enchantments_ordered(enchants: &[(i16, i16)], stack: &mut ItemStack) {
    let mut list = Vec::with_capacity(enchants.len());
    for &(id, lvl) in enchants {
        if EnchantmentId::from_id(id).is_some() {
            let mut entry = NbtCompound::new();
            entry.set_short("id", id);
            entry.set_short("lvl", lvl);
            list.push(NbtTag::Compound(entry));
        }
    }

    if stack.item_id == ITEM_ID_ENCHANTED_BOOK {
        if !list.is_empty() {
            stack
                .nbt
                .get_or_insert_with(NbtCompound::new)
                .set_list("StoredEnchantments", list);
        }
    } else if !list.is_empty() {
        stack
            .nbt
            .get_or_insert_with(NbtCompound::new)
            .set_list("ench", list);
    } else if let Some(nbt) = stack.nbt.as_mut() {
        nbt.remove("ench");
    }
}

fn ordered_map_get(map: &[(i16, i16)], key: i16) -> Option<i16> {
    map.iter().find(|&&(k, _)| k == key).map(|&(_, v)| v)
}

fn ordered_map_set(map: &mut Vec<(i16, i16)>, key: i16, value: i16) {
    if let Some(entry) = map.iter_mut().find(|(k, _)| *k == key) {
        entry.1 = value;
    } else {
        map.push((key, value));
    }
}

fn set_stack_display_name(stack: &mut ItemStack, name: &str) {
    let nbt = stack.nbt.get_or_insert_with(NbtCompound::new);
    if let Some(NbtTag::Compound(display)) = nbt.get_mut("display") {
        display.set_string("Name", name);
    } else {
        let mut display = NbtCompound::new();
        display.set_string("Name", name);
        nbt.set_compound("display", display);
    }
}

fn clear_stack_custom_name(stack: &mut ItemStack) {
    let Some(nbt) = stack.nbt.as_mut() else {
        return;
    };
    let remove_display = if let Some(NbtTag::Compound(display)) = nbt.get_mut("display") {
        display.remove("Name");
        display.is_empty()
    } else {
        false
    };
    if remove_display {
        nbt.remove("display");
    }
    if nbt.is_empty() {
        stack.nbt = None;
    }
}

// ============================================================================
// 2. Enchanting Table (`ContainerEnchantment` + `EnchantmentHelper`)
// ============================================================================

pub use valkyria_core::JavaRandom;

/// A single Enchanting Table slot offer (top `0`, middle `1`, or bottom `2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EnchantingOffer {
    /// Required experience level to select this offer (`0` if unavailable).
    pub level_cost: i32,
    /// Preview/clue enchantment ID (`Enchantment.effectId`), or `-1` if none.
    pub clue_enchant_id: i32,
    /// Preview/clue enchantment level (`1..=5`), or `0` if none.
    pub clue_level: i32,
}

impl EnchantingOffer {
    /// Empty / unavailable enchanting slot offer.
    pub const EMPTY: Self = Self {
        level_cost: 0,
        clue_enchant_id: -1,
        clue_level: 0,
    };

    /// Pack `(clue_enchant_id, clue_level)` into the 1.8.9 `S31PacketWindowProperty` format
    /// (`ContainerEnchantment.enchantmentIds[slot] = effectId | (level << 8)`, or `-1`).
    #[inline]
    pub const fn packed_clue_id(self) -> i32 {
        if self.clue_enchant_id < 0 {
            -1
        } else {
            self.clue_enchant_id | (self.clue_level << 8)
        }
    }
}

/// Return the Lapis Lazuli (and experience level) cost for enchanting table slot `slot_idx` (`0..=2`).
///
/// Mirrors `ContainerEnchantment.enchantItem`: `slot_idx + 1` (`1`, `2`, or `3`).
#[inline]
pub const fn enchanting_lapis_cost(slot_idx: usize) -> i32 {
    (slot_idx as i32) + 1
}

/// Return the vanilla 1.8.9 item enchantability (`Item.getItemEnchantability()`).
///
/// Verified against every override in `net.minecraft.item.*`:
/// - Wood tools/sword (`268..=271`): `15`
/// - Stone tools/sword (`272..=275`): `5`
/// - Iron tools/sword (`256..=258, 267`): `14`
/// - Gold tools/sword (`283..=286`): `22`
/// - Diamond tools/sword (`276..=279`): `10`
/// - Leather armor (`298..=301`): `15`
/// - Chainmail armor (`302..=305`): `12`
/// - Iron armor (`306..=309`): `9`
/// - Gold armor (`314..=317`): `25`
/// - Diamond armor (`310..=313`): `10`
/// - Book (`340`), Bow (`261`), Fishing Rod (`346`): `1`
/// - All other items (including hoes and shears in 1.8.9): `0`
pub const fn item_enchantability(item_id: i16) -> i32 {
    match item_id {
        // Wood sword, shovel, pickaxe, axe
        268 | 269 | 270 | 271 => 15,
        // Stone sword, shovel, pickaxe, axe
        272 | 273 | 274 | 275 => 5,
        // Iron shovel, pickaxe, axe, sword
        256 | 257 | 258 | 267 => 14,
        // Gold sword, shovel, pickaxe, axe
        283 | 284 | 285 | 286 => 22,
        // Diamond sword, shovel, pickaxe, axe
        276 | 277 | 278 | 279 => 10,
        // Leather armor
        298..=301 => 15,
        // Chainmail armor
        302..=305 => 12,
        // Iron armor
        306..=309 => 9,
        // Diamond armor
        310..=313 => 10,
        // Gold armor
        314..=317 => 25,
        // Book, Bow, Fishing Rod
        ITEM_ID_BOOK | 261 | ITEM_ID_FISHING_ROD => 1,
        _ => 0,
    }
}

/// Vanilla 1.8.9 `EnchantmentHelper.calcItemStackEnchantability(Random, int slot, int bookshelves, ItemStack)`.
///
/// Bookshelves are clamped to `0..=15`.
pub fn calc_item_stack_enchantability(
    rng: &mut JavaRandom,
    slot_idx: usize,
    bookshelves: u8,
    item_id: i16,
) -> i32 {
    if item_enchantability(item_id) <= 0 {
        return 0;
    }
    let shelves = (bookshelves as i32).min(15);
    let base = rng.next_int_bound(8) + 1 + (shelves >> 1) + rng.next_int_bound(shelves + 1);
    match slot_idx {
        0 => (base / 3).max(1),
        1 => base * 2 / 3 + 1,
        _ => base.max(shelves * 2),
    }
}

/// Compute all three Enchanting Table offers (`level_cost` + clue enchantment ID & level),
/// matching `ContainerEnchantment::onCraftMatrixChanged` line-for-line.
pub fn compute_enchanting_offers(
    xp_seed: i32,
    item_id: i16,
    bookshelves: u8,
) -> [EnchantingOffer; 3] {
    if item_enchantability(item_id) <= 0 {
        return [EnchantingOffer::EMPTY; 3];
    }

    let mut rng = JavaRandom::new(xp_seed as i64);
    let mut levels = [0i32; 3];

    for (slot_idx, level_slot) in levels.iter_mut().enumerate() {
        let mut lvl = calc_item_stack_enchantability(&mut rng, slot_idx, bookshelves, item_id);
        if lvl < (slot_idx as i32) + 1 {
            lvl = 0;
        }
        *level_slot = lvl;
    }

    let mut offers = [EnchantingOffer::EMPTY; 3];
    for slot_idx in 0..3 {
        let lvl = levels[slot_idx];
        offers[slot_idx].level_cost = lvl;
        if lvl > 0 {
            let list = roll_enchantments_with_rng(&mut rng, xp_seed, slot_idx, item_id, lvl);
            if !list.is_empty() {
                let clue_idx = rng.next_int_bound(list.len() as i32) as usize;
                let (clue_id, clue_lvl) = list[clue_idx];
                offers[slot_idx].clue_enchant_id = i32::from(clue_id);
                offers[slot_idx].clue_level = i32::from(clue_lvl);
            }
        }
    }

    offers
}

/// Roll the exact list of `(enchantment_id, level)` pairs produced when enchanting `item_id`
/// in enchanting table slot `slot_idx` (`0..=2`) at required level `level` with player `xp_seed`.
///
/// Mirrors `ContainerEnchantment::func_178148_a` (including dropping one random enchantment when
/// enchanting a plain book with more than 1 rolled enchantment).
pub fn roll_enchantments(
    xp_seed: i32,
    slot_idx: usize,
    item_id: i16,
    level: i32,
) -> Vec<(u16, i16)> {
    let mut rng = JavaRandom::new(0);
    roll_enchantments_with_rng(&mut rng, xp_seed, slot_idx, item_id, level)
}

fn roll_enchantments_with_rng(
    rng: &mut JavaRandom,
    xp_seed: i32,
    slot_idx: usize,
    item_id: i16,
    level: i32,
) -> Vec<(u16, i16)> {
    rng.set_seed(xp_seed.wrapping_add(slot_idx as i32) as i64);
    let mut list = build_enchantment_list(rng, item_id, level);
    if item_id == ITEM_ID_BOOK && list.len() > 1 {
        let remove_idx = rng.next_int_bound(list.len() as i32) as usize;
        list.remove(remove_idx);
    }
    list
}

/// Tables use a freshly seeded generator. Villagers continue their existing
/// trade RNG through price, level and every enchantment draw.
pub trait EnchantmentRng {
    fn next_int_bound(&mut self, bound: i32) -> i32;
    fn next_float(&mut self) -> f32;
}

impl EnchantmentRng for JavaRandom {
    fn next_int_bound(&mut self, bound: i32) -> i32 {
        JavaRandom::next_int_bound(self, bound)
    }
    fn next_float(&mut self) -> f32 {
        JavaRandom::next_float(self)
    }
}

impl EnchantmentRng for valkyria_nbt::commands_and_loot::JavaRandom {
    fn next_int_bound(&mut self, bound: i32) -> i32 {
        self.next_int(bound as u32) as i32
    }
    fn next_float(&mut self) -> f32 {
        valkyria_nbt::commands_and_loot::JavaRandom::next_float(self)
    }
}

/// Vanilla 1.8.9 `EnchantmentHelper.buildEnchantmentList(Random, ItemStack, int level)`.
pub fn build_enchantment_list(rng: &mut impl EnchantmentRng, item_id: i16, level: i32) -> Vec<(u16, i16)> {
    let mut ench = item_enchantability(item_id);
    if ench <= 0 {
        return Vec::new();
    }

    ench /= 2;
    ench = 1 + rng.next_int_bound((ench >> 1) + 1) + rng.next_int_bound((ench >> 1) + 1);
    let modified = ench + level;
    let factor = (rng.next_float() + rng.next_float() - 1.0f32) * 0.15f32;
    let effective_level = (((modified as f32) * (1.0f32 + factor) + 0.5f32) as i32).max(1);

    let mut candidates = map_enchantment_data(effective_level, item_id);
    if candidates.is_empty() {
        return Vec::new();
    }

    let Some(first) = weighted_random_pick(rng, &candidates) else {
        return Vec::new();
    };

    let mut result = vec![first];
    let mut remaining_level = effective_level;
    while rng.next_int_bound(50) <= remaining_level {
        // Exact vanilla 1.8.9 EnchantmentHelper.java:297:
        // directed `chosen.canApplyTogether(candidate)` — allows a plain book that rolls
        // `SilkTouch` first to still roll `Looting` or `LuckOfTheSea`, whereas rolling
        // `Looting` or `LuckOfTheSea` first removes `SilkTouch` from the candidate pool.
        candidates.retain(|entry| {
            let cand_id = entry.ench;
            result.iter().all(|&(chosen_id, _)| {
                EnchantmentId::from_id(chosen_id as i16)
                    .is_some_and(|chosen| chosen.can_apply_together(cand_id))
            })
        });

        if !candidates.is_empty()
            && let Some(extra) = weighted_random_pick(rng, &candidates)
        {
            result.push(extra);
        }

        remaining_level >>= 1;
    }

    result
}

/// Return `true` if `ench`'s primary `EnumEnchantmentType` can enchant `item_id` on an
/// Enchanting Table (`EnumEnchantmentType.canEnchantItem(Item)`).
///
/// Note: Unlike Anvil `canApply`, the Enchanting Table uses `type.canEnchantItem` directly
/// (so axes cannot receive Sharpness/Smite/BoA and non-chestplate armor cannot receive Thorns
/// from the enchanting table).
fn enchantment_table_can_enchant(ench: EnchantmentId, item_id: i16) -> bool {
    if item_id == ITEM_ID_BOOK {
        return true;
    }
    match ench {
        EnchantmentId::Protection
        | EnchantmentId::FireProtection
        | EnchantmentId::BlastProtection
        | EnchantmentId::ProjectileProtection => is_armor(item_id),
        EnchantmentId::FeatherFalling | EnchantmentId::DepthStrider => {
            matches!(item_id, 301 | 305 | 309 | 313 | 317)
        }
        EnchantmentId::Respiration | EnchantmentId::AquaAffinity => {
            matches!(item_id, 298 | 302 | 306 | 310 | 314)
        }
        EnchantmentId::Thorns => matches!(item_id, 299 | 303 | 307 | 311 | 315),
        EnchantmentId::Sharpness
        | EnchantmentId::Smite
        | EnchantmentId::BaneOfArthropods
        | EnchantmentId::Knockback
        | EnchantmentId::FireAspect
        | EnchantmentId::Looting => is_sword(item_id),
        EnchantmentId::Efficiency | EnchantmentId::SilkTouch | EnchantmentId::Fortune => {
            is_pickaxe(item_id) || is_shovel(item_id) || is_axe(item_id)
        }
        EnchantmentId::Unbreaking => item_max_durability(item_id).is_some(),
        EnchantmentId::Power
        | EnchantmentId::Punch
        | EnchantmentId::Flame
        | EnchantmentId::Infinity => is_bow(item_id),
        EnchantmentId::LuckOfTheSea | EnchantmentId::Lure => item_id == ITEM_ID_FISHING_ROD,
    }
}

/// Exact vanilla 1.8.9 `Enchantment.getMinEnchantability(level)`.
const fn enchantment_min_enchantability(ench: EnchantmentId, level: i32) -> i32 {
    match ench {
        EnchantmentId::Protection => 1 + (level - 1) * 11,
        EnchantmentId::FireProtection => 10 + (level - 1) * 8,
        EnchantmentId::FeatherFalling => 5 + (level - 1) * 6,
        EnchantmentId::BlastProtection => 5 + (level - 1) * 8,
        EnchantmentId::ProjectileProtection => 3 + (level - 1) * 6,
        EnchantmentId::Respiration => 10 * level,
        EnchantmentId::AquaAffinity => 1,
        EnchantmentId::Thorns => 10 + 20 * (level - 1),
        EnchantmentId::DepthStrider => level * 10,
        EnchantmentId::Sharpness => 1 + (level - 1) * 11,
        EnchantmentId::Smite | EnchantmentId::BaneOfArthropods => 5 + (level - 1) * 8,
        EnchantmentId::Knockback => 5 + 20 * (level - 1),
        EnchantmentId::FireAspect => 10 + 20 * (level - 1),
        EnchantmentId::Looting
        | EnchantmentId::Fortune
        | EnchantmentId::LuckOfTheSea
        | EnchantmentId::Lure => 15 + (level - 1) * 9,
        EnchantmentId::Efficiency => 1 + 10 * (level - 1),
        EnchantmentId::SilkTouch => 15,
        EnchantmentId::Unbreaking => 5 + (level - 1) * 8,
        EnchantmentId::Power => 1 + (level - 1) * 10,
        EnchantmentId::Punch => 12 + (level - 1) * 20,
        EnchantmentId::Flame | EnchantmentId::Infinity => 20,
    }
}

/// Exact vanilla 1.8.9 `Enchantment.getMaxEnchantability(level)`.
///
/// Note: Several 1.8.9 subclasses call `super.getMinEnchantability(level) + 50` where
/// `Enchantment.getMinEnchantability(level) == 1 + level * 10` (yielding `51 + level * 10`).
const fn enchantment_max_enchantability(ench: EnchantmentId, level: i32) -> i32 {
    let super_min_plus_50 = 1 + level * 10 + 50;
    match ench {
        EnchantmentId::Protection => enchantment_min_enchantability(ench, level) + 20,
        EnchantmentId::FireProtection | EnchantmentId::BlastProtection => {
            enchantment_min_enchantability(ench, level) + 12
        }
        EnchantmentId::FeatherFalling => enchantment_min_enchantability(ench, level) + 10,
        EnchantmentId::ProjectileProtection => enchantment_min_enchantability(ench, level) + 15,
        EnchantmentId::Respiration => enchantment_min_enchantability(ench, level) + 30,
        EnchantmentId::AquaAffinity => enchantment_min_enchantability(ench, level) + 40,
        EnchantmentId::DepthStrider => enchantment_min_enchantability(ench, level) + 15,
        EnchantmentId::Sharpness | EnchantmentId::Smite | EnchantmentId::BaneOfArthropods => {
            enchantment_min_enchantability(ench, level) + 20
        }
        EnchantmentId::Power => enchantment_min_enchantability(ench, level) + 15,
        EnchantmentId::Punch => enchantment_min_enchantability(ench, level) + 25,
        EnchantmentId::Flame | EnchantmentId::Infinity => 50,
        // All call `super.getMinEnchantability(level) + 50` in vanilla 1.8.9:
        EnchantmentId::Thorns
        | EnchantmentId::Knockback
        | EnchantmentId::FireAspect
        | EnchantmentId::Looting
        | EnchantmentId::Efficiency
        | EnchantmentId::SilkTouch
        | EnchantmentId::Unbreaking
        | EnchantmentId::Fortune
        | EnchantmentId::LuckOfTheSea
        | EnchantmentId::Lure => super_min_plus_50,
    }
}

#[derive(Debug, Clone, Copy)]
struct EnchantCandidate {
    ench: EnchantmentId,
    level: i16,
    weight: i32,
}

/// Minimal Java 8 `HashMap<Integer, EnchantCandidate>` emulation so `mapEnchantmentData`
/// iterates values in the exact same bucket order as HotSpot JDK 8 in Minecraft 1.8.9.
struct Java8IntHashMap {
    buckets: Vec<Vec<(i32, EnchantCandidate)>>,
    size: usize,
    threshold: usize,
}

impl Java8IntHashMap {
    fn new() -> Self {
        Self {
            buckets: vec![Vec::new(); 16],
            size: 0,
            threshold: 12, // 16 * 0.75
        }
    }

    #[inline]
    fn hash(key: i32) -> usize {
        let u = key as u32;
        (u ^ (u >> 16)) as usize
    }

    fn put(&mut self, key: i32, val: EnchantCandidate) {
        let idx = Self::hash(key) & (self.buckets.len() - 1);
        if let Some(existing) = self.buckets[idx].iter_mut().find(|(k, _)| *k == key) {
            existing.1 = val;
            return;
        }
        self.buckets[idx].push((key, val));
        self.size += 1;
        if self.size > self.threshold {
            self.resize();
        }
    }

    fn resize(&mut self) {
        let old_cap = self.buckets.len();
        let new_cap = old_cap * 2;
        let mut new_buckets = vec![Vec::new(); new_cap];
        for (j, bucket) in self.buckets.drain(..).enumerate() {
            for (k, v) in bucket {
                if (Self::hash(k) & old_cap) == 0 {
                    new_buckets[j].push((k, v));
                } else {
                    new_buckets[j + old_cap].push((k, v));
                }
            }
        }
        self.buckets = new_buckets;
        self.threshold = (new_cap * 3) / 4;
    }

    fn into_values(self) -> Vec<EnchantCandidate> {
        let mut out = Vec::with_capacity(self.size);
        for bucket in self.buckets {
            for (_, v) in bucket {
                out.push(v);
            }
        }
        out
    }
}

fn map_enchantment_data(effective_level: i32, item_id: i16) -> Vec<EnchantCandidate> {
    let mut map = Java8IntHashMap::new();
    for ench in EnchantmentId::ALL {
        if enchantment_table_can_enchant(ench, item_id) {
            for lvl in 1..=(ench.max_level() as i32) {
                if effective_level >= enchantment_min_enchantability(ench, lvl)
                    && effective_level <= enchantment_max_enchantability(ench, lvl)
                {
                    map.put(
                        i32::from(ench.id()),
                        EnchantCandidate {
                            ench,
                            level: lvl as i16,
                            weight: i32::from(ench.weight()),
                        },
                    );
                }
            }
        }
    }
    map.into_values()
}

fn weighted_random_pick(
    rng: &mut impl EnchantmentRng,
    candidates: &[EnchantCandidate],
) -> Option<(u16, i16)> {
    let total_weight: i32 = candidates.iter().map(|c| c.weight).sum();
    if total_weight <= 0 {
        return None;
    }
    let mut roll = rng.next_int_bound(total_weight);
    for cand in candidates {
        roll -= cand.weight;
        if roll < 0 {
            return Some((cand.ench.id() as u16, cand.level));
        }
    }
    None
}

// ============================================================================
// 3. Brewing Stand (`TileEntityBrewingStand` + `PotionHelper`)
// ============================================================================

/// Exact vanilla 1.8.9 `PotionHelper` ingredient bit-operation strings.
pub mod potion_effect_formula {
    pub const NETHER_WART: &str = "+4";
    pub const SUGAR: &str = "-0+1-2-3&4-4+13";
    pub const GHAST_TEAR: &str = "+0-1-2-3&4-4+13";
    pub const SPIDER_EYE: &str = "-0-1+2-3&4-4+13";
    pub const FERMENTED_SPIDER_EYE: &str = "-0+3-4+13";
    pub const GLISTERING_MELON: &str = "+0-1+2-3&4-4+13";
    pub const BLAZE_POWDER: &str = "+0-1-2+3&4-4+13";
    pub const MAGMA_CREAM: &str = "+0+1-2-3&4-4+13";
    pub const REDSTONE: &str = "-5+6-7";
    pub const GLOWSTONE: &str = "+5-6-7";
    pub const GUNPOWDER: &str = "+14&13-13";
    pub const GOLDEN_CARROT: &str = "-0+1+2-3+13&4-4";
    pub const PUFFERFISH: &str = "+0-1+2+3+13&4-4";
    pub const RABBIT_FOOT: &str = "+0+1-2+3&4-4+13";
}

/// Return the vanilla 1.8.9 `PotionHelper` bit-transformation formula for `(item_id, damage)`,
/// matching `Item.getPotionEffect(ItemStack)` and `ItemFishFood.getPotionEffect(ItemStack)`.
///
/// Pufferfish (`349:3` and `350:3`, since `Items.fish` and `Items.cooked_fish` share `ItemFishFood`)
/// requires `damage == 3`.
pub const fn potion_ingredient_formula(item_id: i16, damage: i16) -> Option<&'static str> {
    match item_id {
        289 => Some(potion_effect_formula::GUNPOWDER),
        331 => Some(potion_effect_formula::REDSTONE),
        348 => Some(potion_effect_formula::GLOWSTONE),
        349 | 350 if damage == 3 => Some(potion_effect_formula::PUFFERFISH),
        353 => Some(potion_effect_formula::SUGAR),
        370 => Some(potion_effect_formula::GHAST_TEAR),
        372 => Some(potion_effect_formula::NETHER_WART),
        375 => Some(potion_effect_formula::SPIDER_EYE),
        376 => Some(potion_effect_formula::FERMENTED_SPIDER_EYE),
        377 => Some(potion_effect_formula::BLAZE_POWDER),
        378 => Some(potion_effect_formula::MAGMA_CREAM),
        382 => Some(potion_effect_formula::GLISTERING_MELON),
        396 => Some(potion_effect_formula::GOLDEN_CARROT),
        414 => Some(potion_effect_formula::RABBIT_FOOT),
        _ => None,
    }
}

/// Return the `PotionHelper` formula by bare `ingredient_id` (treating `349` as Pufferfish).
#[cfg(test)]
const fn potion_ingredient_formula_by_id(ingredient_id: i16) -> Option<&'static str> {
    if ingredient_id == 349 {
        Some(potion_effect_formula::PUFFERFISH)
    } else {
        potion_ingredient_formula(ingredient_id, 0)
    }
}

/// Return `true` if `stack` is a valid vanilla 1.8.9 brewing ingredient (`Item.isPotionIngredient`).
#[inline]
pub const fn is_potion_ingredient(stack: &ItemStack) -> bool {
    !stack.is_empty() && potion_ingredient_formula(stack.item_id, stack.damage).is_some()
}

/// Return `true` if bit `bit` is set in `value` (`PotionHelper.checkFlag`).
#[inline]
const fn check_flag(value: i32, bit: i32) -> bool {
    (value & (1i32.wrapping_shl(bit as u32))) != 0
}

#[inline]
const fn is_flag_set(value: i32, bit: i32) -> i32 {
    if check_flag(value, bit) { 1 } else { 0 }
}

#[inline]
const fn is_flag_unset(value: i32, bit: i32) -> i32 {
    if check_flag(value, bit) { 0 } else { 1 }
}

#[inline]
const fn is_splash_potion(damage: i32) -> bool {
    (damage & 16384) != 0
}

fn brew_bit_operations(
    mut value: i32,
    bit: i32,
    clear: bool,
    toggle: bool,
    require_set: bool,
) -> i32 {
    if require_set {
        if !check_flag(value, bit) {
            return 0;
        }
    } else if clear {
        value &= !(1i32.wrapping_shl(bit as u32));
    } else if toggle {
        let mask = 1i32.wrapping_shl(bit as u32);
        if (value & mask) == 0 {
            value |= mask;
        } else {
            value &= !mask;
        }
    } else {
        value |= 1i32.wrapping_shl(bit as u32);
    }
    value
}

/// Raw vanilla 1.8.9 `PotionHelper.applyIngredient(int damage, String formula)`.
///
/// Applies the bit-flag transformation string and masks the result to `0x7FFF` (`32767`).
pub fn potion_helper_apply_raw(mut damage: i32, formula: &str) -> i32 {
    let mut has_digits = false;
    let mut toggle = false;
    let mut clear = false;
    let mut require_set = false;
    let mut bit = 0i32;

    for ch in formula.chars() {
        if ch.is_ascii_digit() {
            bit = bit * 10 + (ch as i32 - '0' as i32);
            has_digits = true;
        } else if ch == '!' {
            if has_digits {
                damage = brew_bit_operations(damage, bit, clear, toggle, require_set);
                require_set = false;
                clear = false;
                has_digits = false;
                bit = 0;
            }
            toggle = true;
        } else if ch == '-' {
            if has_digits {
                damage = brew_bit_operations(damage, bit, clear, toggle, require_set);
                require_set = false;
                toggle = false;
                has_digits = false;
                bit = 0;
            }
            clear = true;
        } else if ch == '+' {
            if has_digits {
                damage = brew_bit_operations(damage, bit, clear, toggle, require_set);
                require_set = false;
                toggle = false;
                clear = false;
                has_digits = false;
                bit = 0;
            }
        } else if ch == '&' {
            if has_digits {
                damage = brew_bit_operations(damage, bit, clear, toggle, require_set);
                toggle = false;
                clear = false;
                has_digits = false;
                bit = 0;
            }
            require_set = true;
        }
    }

    if has_digits {
        damage = brew_bit_operations(damage, bit, clear, toggle, require_set);
    }

    damage & 32767
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BrewPotionEffect {
    potion_id: u8,
    duration: i32,
    amplifier: i32,
    is_splash: bool,
}

struct BrewPotionDef {
    id: u8,
    requirement: &'static str,
    amplifier: Option<&'static str>,
    effectiveness: f64,
    is_instant: bool,
}

/// All 13 brewable vanilla 1.8.9 potions in exact `Potion.potionTypes` ID order.
const BREWABLE_POTIONS: [BrewPotionDef; 13] = [
    BrewPotionDef {
        id: 1, // moveSpeed
        requirement: "!0 & 1 & !2 & !3 & 1+6",
        amplifier: Some("5"),
        effectiveness: 1.0,
        is_instant: false,
    },
    BrewPotionDef {
        id: 2, // moveSlowdown
        requirement: "!0 & 1 & !2 & 3 & 3+6",
        amplifier: None,
        effectiveness: 0.5,
        is_instant: false,
    },
    BrewPotionDef {
        id: 5, // damageBoost
        requirement: "0 & !1 & !2 & 3 & 3+6",
        amplifier: Some("5"),
        effectiveness: 1.0,
        is_instant: false,
    },
    BrewPotionDef {
        id: 6, // heal
        requirement: "0 & !1 & 2 & !3",
        amplifier: Some("5"),
        effectiveness: 1.0,
        is_instant: true,
    },
    BrewPotionDef {
        id: 7, // harm
        requirement: "!0 & !1 & 2 & 3",
        amplifier: Some("5"),
        effectiveness: 0.5,
        is_instant: true,
    },
    BrewPotionDef {
        id: 8, // jump
        requirement: "0 & 1 & !2 & 3 & 3+6",
        amplifier: Some("5"),
        effectiveness: 1.0,
        is_instant: false,
    },
    BrewPotionDef {
        id: 10, // regeneration
        requirement: "0 & !1 & !2 & !3 & 0+6",
        amplifier: Some("5"),
        effectiveness: 0.25,
        is_instant: false,
    },
    BrewPotionDef {
        id: 12, // fireResistance
        requirement: "0 & 1 & !2 & !3 & 0+6",
        amplifier: None,
        effectiveness: 1.0,
        is_instant: false,
    },
    BrewPotionDef {
        id: 13, // waterBreathing
        requirement: "0 & !1 & 2 & 3 & 2+6",
        amplifier: None,
        effectiveness: 1.0,
        is_instant: false,
    },
    BrewPotionDef {
        id: 14, // invisibility
        requirement: "!0 & 1 & 2 & 3 & 2+6",
        amplifier: None,
        effectiveness: 1.0,
        is_instant: false,
    },
    BrewPotionDef {
        id: 16, // nightVision
        requirement: "!0 & 1 & 2 & !3 & 2+6",
        amplifier: None,
        effectiveness: 1.0,
        is_instant: false,
    },
    BrewPotionDef {
        id: 18, // weakness
        requirement: "!0 & !1 & !2 & 3 & 3+6",
        amplifier: None,
        effectiveness: 0.5,
        is_instant: false,
    },
    BrewPotionDef {
        id: 19, // poison
        requirement: "!0 & !1 & 2 & !3 & 2+6",
        amplifier: Some("5"),
        effectiveness: 0.25,
        is_instant: false,
    },
];

fn count_set_flags(mut value: i32) -> i32 {
    let mut count = 0;
    while value > 0 {
        value &= value - 1;
        count += 1;
    }
    count
}

fn eval_potion_term(
    invert: bool,
    has_mult: bool,
    negate: bool,
    cmp_op: i8,
    bit_or_count: i32,
    mult: i32,
    damage: i32,
) -> i32 {
    let mut val = if invert {
        is_flag_unset(damage, bit_or_count)
    } else if cmp_op != -1 {
        let bits = count_set_flags(damage);
        if (cmp_op == 0 && bits == bit_or_count)
            || (cmp_op == 1 && bits > bit_or_count)
            || (cmp_op == 2 && bits < bit_or_count)
        {
            1
        } else {
            0
        }
    } else {
        is_flag_set(damage, bit_or_count)
    };

    if has_mult {
        val *= mult;
    }
    if negate {
        val *= -1;
    }
    val
}

/// Exact port of `PotionHelper.parsePotionEffects(String, int start, int end, int damage)`.
fn parse_potion_effects(expr: &[u8], start: usize, end: usize, damage: i32) -> i32 {
    if start >= expr.len() || start >= end {
        return 0;
    }

    if let Some(rel) = expr[start..end].iter().position(|&b| b == b'|') {
        let idx = start + rel;
        let lhs = if idx > 0 {
            parse_potion_effects(expr, start, idx - 1, damage)
        } else {
            0
        };
        if lhs > 0 {
            return lhs;
        }
        let rhs = parse_potion_effects(expr, idx + 1, end, damage);
        return if rhs > 0 { rhs } else { 0 };
    }

    if let Some(rel) = expr[start..end].iter().position(|&b| b == b'&') {
        let idx = start + rel;
        let lhs = if idx > 0 {
            parse_potion_effects(expr, start, idx - 1, damage)
        } else {
            0
        };
        if lhs <= 0 {
            return 0;
        }
        let rhs = parse_potion_effects(expr, idx + 1, end, damage);
        if rhs <= 0 {
            return 0;
        }
        return lhs.max(rhs);
    }

    let mut reading_mult = false;
    let mut has_mult = false;
    let mut has_digits = false;
    let mut invert = false;
    let mut negate = false;
    let mut cmp_op: i8 = -1;
    let mut bit_or_count: i32 = 0;
    let mut mult: i32 = 0;
    let mut total: i32 = 0;

    for &b in &expr[start..end] {
        if b.is_ascii_digit() {
            let d = (b - b'0') as i32;
            if reading_mult {
                mult = d;
                has_mult = true;
            } else {
                bit_or_count = bit_or_count * 10 + d;
                has_digits = true;
            }
        } else if b == b'*' {
            reading_mult = true;
        } else if b == b'!' {
            if has_digits {
                total += eval_potion_term(
                    invert,
                    has_mult,
                    negate,
                    cmp_op,
                    bit_or_count,
                    mult,
                    damage,
                );
                negate = false;
                reading_mult = false;
                has_mult = false;
                has_digits = false;
                mult = 0;
                bit_or_count = 0;
                cmp_op = -1;
            }
            invert = true;
        } else if b == b'-' {
            if has_digits {
                total += eval_potion_term(
                    invert,
                    has_mult,
                    negate,
                    cmp_op,
                    bit_or_count,
                    mult,
                    damage,
                );
                invert = false;
                reading_mult = false;
                has_mult = false;
                has_digits = false;
                mult = 0;
                bit_or_count = 0;
                cmp_op = -1;
            }
            negate = true;
        } else if b == b'=' || b == b'<' || b == b'>' {
            if has_digits {
                total += eval_potion_term(
                    invert,
                    has_mult,
                    negate,
                    cmp_op,
                    bit_or_count,
                    mult,
                    damage,
                );
                invert = false;
                negate = false;
                reading_mult = false;
                has_mult = false;
                has_digits = false;
                mult = 0;
                bit_or_count = 0;
            }
            cmp_op = match b {
                b'=' => 0,
                b'<' => 2,
                b'>' => 1,
                _ => -1,
            };
        } else if b == b'+' && has_digits {
            total += eval_potion_term(
                invert,
                has_mult,
                negate,
                cmp_op,
                bit_or_count,
                mult,
                damage,
            );
            invert = false;
            negate = false;
            reading_mult = false;
            has_mult = false;
            has_digits = false;
            mult = 0;
            bit_or_count = 0;
            cmp_op = -1;
        }
    }

    if has_digits {
        total += eval_potion_term(
            invert,
            has_mult,
            negate,
            cmp_op,
            bit_or_count,
            mult,
            damage,
        );
    }

    total
}

/// Exact port of `PotionHelper.getPotionEffects(int damage, false)`.
///
/// Returns `None` when the potion metadata produces no status effects (e.g. Water, Awkward,
/// Mundane, Thick).
fn potion_effects_for_damage(damage: i32) -> Option<Vec<BrewPotionEffect>> {
    let mut effects: Option<Vec<BrewPotionEffect>> = None;
    let splash = is_splash_potion(damage);

    for def in &BREWABLE_POTIONS {
        let req_bytes = def.requirement.as_bytes();
        let mut dur_units = parse_potion_effects(req_bytes, 0, req_bytes.len(), damage);
        if dur_units > 0 {
            let mut amp = 0;
            if let Some(amp_expr) = def.amplifier {
                let amp_bytes = amp_expr.as_bytes();
                amp = parse_potion_effects(amp_bytes, 0, amp_bytes.len(), damage);
                if amp < 0 {
                    amp = 0;
                }
            }

            if def.is_instant {
                dur_units = 1;
            } else {
                dur_units = 1200 * (dur_units * 3 + (dur_units - 1) * 2);
                dur_units >>= amp;
                // Java Math.round(double) == floor(x + 0.5) for non-negative values
                dur_units = ((dur_units as f64) * def.effectiveness + 0.5).floor() as i32;
                if splash {
                    dur_units = ((dur_units as f64) * 0.75 + 0.5 + 0.5).floor() as i32;
                }
            }

            effects.get_or_insert_with(Vec::new).push(BrewPotionEffect {
                potion_id: def.id,
                duration: dur_units,
                amplifier: amp,
                is_splash: splash,
            });
        }
    }

    effects
}

/// Check whether transforming `old_damage` into `new_damage` is accepted as an effective brew
/// by vanilla 1.8.9 `TileEntityBrewingStand::canBrew` and `brewPotions`.
fn is_effective_potion_brew(old_damage: i32, new_damage: i32) -> bool {
    if !is_splash_potion(old_damage) && is_splash_potion(new_damage) {
        return true;
    }

    let old_effects = potion_effects_for_damage(old_damage);
    let new_effects = potion_effects_for_damage(new_damage);

    // Exact match to TileEntityBrewingStand.java lines 106 & 130-136:
    // (old <= 0 || oldEffects != newEffects)
    //   && (oldEffects == null || (!oldEffects.equals(newEffects) && newEffects != null))
    //   && old != new
    let not_both_empty_nonzero = old_damage <= 0 || old_effects.is_some() || new_effects.is_some();
    let effects_valid_change = match (&old_effects, &new_effects) {
        (None, _) => true,
        (Some(a), Some(b)) => a != b,
        (Some(_), None) => false,
    };

    not_both_empty_nonzero && effects_valid_change && old_damage != new_damage
}

/// Apply a vanilla 1.8.9 brewing ingredient (by item ID) to a potion bottle damage value,
/// returning `Some(new_damage)` if the brewing stand accepts and transforms the bottle, or
/// `None` if the ingredient is invalid or has no valid brewing effect on this bottle.
///
/// Covers all 14 vanilla 1.8.9 brewing ingredients:
/// Nether Wart (`372`), Redstone (`331`), Glowstone (`348`), Gunpowder (`289`),
/// Fermented Spider Eye (`376`), Sugar (`353`), Spider Eye (`375`), Ghast Tear (`370`),
/// Blaze Powder (`377`), Magma Cream (`378`), Glistering Melon (`382`),
/// Golden Carrot (`396`), Pufferfish (`349`), and Rabbit's Foot (`414`).
#[cfg(test)]
fn apply_brewing_ingredient(potion_damage: i16, ingredient_id: i16) -> Option<i16> {
    let formula = potion_ingredient_formula_by_id(ingredient_id)?;
    let old_dmg = i32::from(potion_damage);
    let new_dmg = potion_helper_apply_raw(old_dmg, formula);
    if is_effective_potion_brew(old_dmg, new_dmg) {
        Some(new_dmg as i16)
    } else {
        None
    }
}

/// Apply a brewing ingredient [`ItemStack`] (verifying Pufferfish metadata `349:3`) to `potion_damage`.
pub fn apply_brewing_ingredient_stack(
    potion_damage: i16,
    ingredient: &ItemStack,
) -> Option<i16> {
    if ingredient.is_empty() {
        return None;
    }
    let formula = potion_ingredient_formula(ingredient.item_id, ingredient.damage)?;
    let old_dmg = i32::from(potion_damage);
    let new_dmg = potion_helper_apply_raw(old_dmg, formula);
    if is_effective_potion_brew(old_dmg, new_dmg) {
        Some(new_dmg as i16)
    } else {
        None
    }
}

/// Vanilla 1.8.9 Brewing Stand state (`net.minecraft.tileentity.TileEntityBrewingStand`).
///
/// Slots:
/// - `bottles[0..3]`: potion bottle slots (container slots 0, 1, 2)
/// - `ingredient`: top ingredient slot (container slot 3)
/// - `brew_time`: countdown timer (`400 -> 0`, `0` when idle)
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BrewingStandState {
    /// Three lower potion slots (`0..=2`).
    pub bottles: [Option<ItemStack>; 3],
    /// Top ingredient slot (`3`).
    pub ingredient: Option<ItemStack>,
    /// Remaining ticks in the current brewing cycle (`400 -> 0`; `0` when idle).
    pub brew_time: u16,
    /// Locked ingredient item ID from when the current brew cycle began (`TileEntityBrewingStand.ingredientID`).
    active_ingredient_id: Option<i16>,
}

impl BrewingStandState {
    /// Construct an empty, idle `BrewingStandState`.
    pub const fn new() -> Self {
        Self {
            bottles: [None, None, None],
            ingredient: None,
            brew_time: 0,
            active_ingredient_id: None,
        }
    }

    /// Return `true` if the current ingredient can validly transform at least one potion bottle
    /// (`TileEntityBrewingStand::canBrew`).
    pub fn can_brew(&self) -> bool {
        let Some(ingredient) = self.ingredient.as_ref().filter(|s| !s.is_empty()) else {
            return false;
        };
        if !is_potion_ingredient(ingredient) {
            return false;
        }
        for bottle in self.bottles.iter().flatten() {
            if !bottle.is_empty()
                && bottle.item_id == ITEM_ID_POTION
                && apply_brewing_ingredient_stack(bottle.damage, ingredient).is_some()
            {
                return true;
            }
        }
        false
    }

    /// Advance the brewing stand by one game tick (`TileEntityBrewingStand::update`).
    ///
    /// - When `brew_time == 0` and [`Self::can_brew()`] is `true`, starts a 400-tick brew cycle
    ///   (`brew_time = 400`) and locks the active ingredient ID.
    /// - When `brew_time > 0`, decrements `brew_time` by 1:
    ///   - If `brew_time` hits `0`, transforms all eligible potion bottles, consumes 1 ingredient,
    ///     and returns `true`.
    ///   - If `!can_brew()` or the ingredient item ID changed mid-brew, cancels (`brew_time = 0`).
    ///
    /// Returns `true` on the tick when brewing completes and potions are transformed.
    pub fn tick(&mut self) -> bool {
        if self.brew_time > 0 {
            self.brew_time -= 1;
            if self.brew_time == 0 {
                self.active_ingredient_id = None;
                return self.brew_potions();
            }
            if !self.can_brew() {
                self.brew_time = 0;
                self.active_ingredient_id = None;
                return false;
            }
            let current_id = self.ingredient.as_ref().map(|s| s.item_id);
            match (self.active_ingredient_id, current_id) {
                (Some(locked), Some(curr)) if locked != curr => {
                    self.brew_time = 0;
                    self.active_ingredient_id = None;
                }
                (None, Some(curr)) => {
                    self.active_ingredient_id = Some(curr);
                }
                _ => {}
            }
            false
        } else if self.can_brew() {
            self.brew_time = BREWING_DURATION_TICKS;
            self.active_ingredient_id = self.ingredient.as_ref().map(|s| s.item_id);
            false
        } else {
            false
        }
    }

    /// Transform all valid potion bottles and consume one ingredient (`TileEntityBrewingStand::brewPotions`).
    fn brew_potions(&mut self) -> bool {
        if !self.can_brew() {
            return false;
        }
        let Some(ingredient) = self.ingredient.clone() else {
            return false;
        };

        for bottle in self.bottles.iter_mut().flatten() {
            if !bottle.is_empty()
                && bottle.item_id == ITEM_ID_POTION
                && let Some(new_damage) = apply_brewing_ingredient_stack(bottle.damage, &ingredient)
            {
                bottle.damage = new_damage;
            }
        }

        if let Some(ing) = self.ingredient.as_mut() {
            ing.count = ing.count.saturating_sub(1);
            if ing.count == 0 {
                self.ingredient = None;
            }
        }
        true
    }
}

// ============================================================================
// 4. Furnace (`TileEntityFurnace` + `FurnaceRecipes`)
// ============================================================================

/// Return the vanilla 1.8.9 furnace fuel burn duration in ticks (`TileEntityFurnace::getItemBurnTime`).
///
/// Exact 1.8.9 burn table:
/// - Lava Bucket (`327`): `20000`
/// - Block of Coal (`173`): `16000`
/// - Blaze Rod (`369`): `2400`
/// - Coal / Charcoal (`263`): `1600`
/// - `Material.wood` ItemBlocks (planks, logs, chests, fences, fence gates, crafting table,
///   bookshelf, wooden stairs, jukebox, noteblock, trapdoor, wooden pressure plate, mushroom
///   blocks, daylight detector, banner): `300`
/// - Wooden tools / sword / hoe (`268..=271, 290`): `200`
/// - Wooden Slabs (`126`): `150`
/// - Stick (`280`), Sapling (`6`): `100`
/// - All other items: `0`
pub const fn fuel_burn_time(item_id: i16) -> u16 {
    match item_id {
        126 => 150,
        5 | 17 | 25 | 47 | 53 | 54 | 58 | 72 | 84 | 85 | 96 | 99 | 100 | 107 | 134..=136
        | 146 | 151 | 162 | 163 | 164 | 183..=192 | 425 => 300,
        173 => 16000,
        268 | 269 | 270 | 271 | 290 => 200,
        280 | 6 => 100,
        263 => 1600,
        ITEM_ID_LAVA_BUCKET => 20000,
        369 => 2400,
        _ => 0,
    }
}

/// Return the container item left behind when a fuel item is consumed (`Item.getContainerItem()`).
///
/// For Lava Bucket (`327`), returns Empty Bucket (`325`).
#[inline]
const fn fuel_container_item(item_id: i16) -> Option<i16> {
    match item_id {
        ITEM_ID_LAVA_BUCKET => Some(ITEM_ID_BUCKET),
        _ => None,
    }
}

/// Return the vanilla 1.8.9 furnace smelting result `(output_item_id, output_damage, experience)`
/// for `(item_id, damage)`, matching `net.minecraft.item.crafting.FurnaceRecipes` verbatim.
///
/// Covers all 26 vanilla 1.8.9 smelting recipes (ores, raw meats & cookable fish, potato,
/// cobblestone, sand/red sand, stone brick -> cracked stone brick, clay ball & block, cactus,
/// logs/log2 -> charcoal, wet sponge -> dry sponge, and netherrack).
pub const fn smelting_result(item_id: i16, damage: i16) -> Option<(i16, i16, f32)> {
    match (item_id, damage) {
        // Ores -> ingots / gems / dust
        (15, _) => Some((265, 0, 0.7)),  // iron_ore -> iron_ingot
        (14, _) => Some((266, 0, 1.0)),  // gold_ore -> gold_ingot
        (56, _) => Some((264, 0, 1.0)),  // diamond_ore -> diamond
        (129, _) => Some((388, 0, 1.0)), // emerald_ore -> emerald
        (16, _) => Some((263, 0, 0.1)),  // coal_ore -> coal
        (73, _) => Some((331, 0, 0.7)),  // redstone_ore -> redstone
        (21, _) => Some((351, 4, 0.2)),  // lapis_ore -> lapis lazuli (351:4)
        (153, _) => Some((406, 0, 0.2)), // quartz_ore -> quartz

        // Blocks & raw materials
        (4, _) => Some((1, 0, 0.1)),     // cobblestone -> stone
        (12, _) => Some((20, 0, 0.1)),   // sand / red_sand -> glass
        (98, 0) => Some((98, 2, 0.1)),   // stonebrick (0) -> cracked stonebrick (2)
        (337, _) => Some((336, 0, 0.3)), // clay_ball -> brick
        (82, _) => Some((172, 0, 0.35)), // clay block -> hardened_clay
        (81, _) => Some((351, 2, 0.2)),  // cactus -> cactus green dye (351:2)
        (17, _) => Some((263, 1, 0.15)), // log -> charcoal (263:1)
        (162, _) => Some((263, 1, 0.15)), // log2 -> charcoal (263:1)
        (87, _) => Some((405, 0, 0.1)),  // netherrack -> netherbrick
        (19, 1) => Some((19, 0, 0.15)),  // wet sponge (19:1) -> dry sponge (19:0)

        // Raw meats, potato, and cookable fish
        (319, _) => Some((320, 0, 0.35)), // porkchop -> cooked_porkchop
        (363, _) => Some((364, 0, 0.35)), // beef -> cooked_beef
        (365, _) => Some((366, 0, 0.35)), // chicken -> cooked_chicken
        (411, _) => Some((412, 0, 0.35)), // rabbit -> cooked_rabbit
        (423, _) => Some((424, 0, 0.35)), // mutton -> cooked_mutton
        (392, _) => Some((393, 0, 0.35)), // potato -> baked_potato
        (349, 0) => Some((350, 0, 0.35)), // raw cod -> cooked cod
        (349, 1) => Some((350, 1, 0.35)), // raw salmon -> cooked salmon

        _ => None,
    }
}

/// Vanilla 1.8.9 Furnace state (`net.minecraft.tileentity.TileEntityFurnace`).
#[derive(Debug, Clone, PartialEq)]
pub struct FurnaceLogicState {
    /// Input slot (slot `0`).
    pub input: Option<ItemStack>,
    /// Fuel slot (slot `1`).
    pub fuel: Option<ItemStack>,
    /// Output slot (slot `2`).
    pub output: Option<ItemStack>,
    /// Remaining burn ticks of the active fuel (`furnaceBurnTime`).
    pub burn_time: u16,
    /// Initial burn duration of the currently burning fuel (`currentItemBurnTime`).
    pub current_item_burn_time: u16,
    /// Progress toward completing the current smelt (`cookTime`, `0..total_cook_time`).
    pub cook_time: u16,
    /// Total ticks required to smelt one item (`totalCookTime`, always `200` in vanilla 1.8.9).
    pub total_cook_time: u16,
    /// Cumulative experience banked by completed smelts.
    pub stored_experience: f32,
}

impl Default for FurnaceLogicState {
    fn default() -> Self {
        Self::new()
    }
}

impl FurnaceLogicState {
    /// Construct an empty, unlit `FurnaceLogicState` with `total_cook_time = 200`.
    pub const fn new() -> Self {
        Self {
            input: None,
            fuel: None,
            output: None,
            burn_time: 0,
            current_item_burn_time: 0,
            cook_time: 0,
            total_cook_time: FURNACE_COOK_TIME_TICKS,
            stored_experience: 0.0,
        }
    }

    /// Return `true` if the furnace currently has remaining burn time (`burn_time > 0`).
    #[inline]
    pub const fn is_burning(&self) -> bool {
        self.burn_time > 0
    }

    /// Return `true` if the input stack has a valid smelting recipe and can fit into `output`
    /// (`TileEntityFurnace::canSmelt`).
    pub fn can_smelt(&self) -> bool {
        let Some(input) = self.input.as_ref().filter(|s| !s.is_empty()) else {
            return false;
        };
        let Some((out_id, out_dmg, _)) = smelting_result(input.item_id, input.damage) else {
            return false;
        };
        match self.output.as_ref().filter(|s| !s.is_empty()) {
            None => true,
            Some(existing) => {
                if existing.item_id != out_id || existing.damage != out_dmg {
                    return false;
                }
                let max_stack = existing.max_stack_size().min(64);
                existing.count < max_stack
            }
        }
    }

    /// Advance the furnace by one game tick (`TileEntityFurnace::update`).
    ///
    /// - Decrements `burn_time` if currently burning.
    /// - Consumes a new fuel unit when not burning and [`Self::can_smelt()`] is `true`,
    ///   replacing a consumed Lava Bucket (`327`) with an empty Bucket (`325`).
    /// - Increments `cook_time` while burning and smeltable; completes smelting at `total_cook_time`
    ///   (including vanilla's Wet Sponge + empty Bucket -> Water Bucket rule).
    /// - Decays `cook_time` by `2` per tick when fuel runs out mid-smelt.
    ///
    /// Returns `true` if the furnace state became dirty (consumed fuel, finished smelting, or
    /// toggled burning state).
    pub fn tick(&mut self) -> bool {
        let was_burning = self.is_burning();
        let mut dirty = false;

        if self.is_burning() {
            self.burn_time -= 1;
        }

        let has_fuel = self.fuel.as_ref().is_some_and(|s| !s.is_empty());
        let has_input = self.input.as_ref().is_some_and(|s| !s.is_empty());

        if self.is_burning() || (has_fuel && has_input) {
            if !self.is_burning() && self.can_smelt() {
                let burn = self
                    .fuel
                    .as_ref()
                    .filter(|s| !s.is_empty())
                    .map_or(0, |f| fuel_burn_time(f.item_id));
                self.current_item_burn_time = burn;
                self.burn_time = burn;

                if self.is_burning() {
                    dirty = true;
                    if let Some(fuel_stack) = self.fuel.as_mut() {
                        fuel_stack.count = fuel_stack.count.saturating_sub(1);
                        if fuel_stack.count == 0 {
                            let container = fuel_container_item(fuel_stack.item_id);
                            self.fuel = container.map(|id| ItemStack::new(id, 1, 0));
                        }
                    }
                }
            }

            if self.is_burning() && self.can_smelt() {
                if self.total_cook_time == 0 {
                    self.total_cook_time = FURNACE_COOK_TIME_TICKS;
                }
                self.cook_time += 1;
                if self.cook_time == self.total_cook_time {
                    self.cook_time = 0;
                    self.total_cook_time = FURNACE_COOK_TIME_TICKS;
                    self.smelt_item();
                    dirty = true;
                }
            } else {
                self.cook_time = 0;
            }
        } else if !self.is_burning() && self.cook_time > 0 {
            self.cook_time = self.cook_time.saturating_sub(2).min(self.total_cook_time);
        }

        if was_burning != self.is_burning() {
            dirty = true;
        }

        dirty
    }

    /// Consume one input item and produce its smelting output (`TileEntityFurnace::smeltItem`).
    fn smelt_item(&mut self) {
        if !self.can_smelt() {
            return;
        }
        let Some(input_snapshot) = self.input.clone() else {
            return;
        };
        let Some((out_id, out_dmg, xp)) =
            smelting_result(input_snapshot.item_id, input_snapshot.damage)
        else {
            return;
        };

        match self.output.as_mut() {
            None => {
                self.output = Some(ItemStack::new(out_id, 1, out_dmg));
            }
            Some(existing) if existing.is_empty() => {
                self.output = Some(ItemStack::new(out_id, 1, out_dmg));
            }
            Some(existing) if existing.item_id == out_id => {
                existing.count = existing.count.saturating_add(1);
            }
            _ => {}
        }

        // Vanilla 1.8.9 TileEntityFurnace.java lines 251-256:
        // Smelting a Wet Sponge (19:1) fills an empty bucket in the fuel slot into a Water Bucket.
        if input_snapshot.item_id == 19
            && input_snapshot.damage == 1
            && self
                .fuel
                .as_ref()
                .is_some_and(|f| !f.is_empty() && f.item_id == ITEM_ID_BUCKET)
        {
            self.fuel = Some(ItemStack::new(ITEM_ID_WATER_BUCKET, 1, 0));
        }

        if let Some(input) = self.input.as_mut() {
            input.count = input.count.saturating_sub(1);
            if input.count == 0 {
                self.input = None;
            }
        }

        self.stored_experience += xp;
    }
}

// ============================================================================
// Comprehensive Unit Tests (Anvil, Enchanting, Brewing, Furnace 1-to-1 Parity)
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn make_enchanted(item_id: i16, damage: i16, enchants: &[(i16, i16)]) -> ItemStack {
        let mut stack = ItemStack::new(item_id, 1, damage);
        set_stack_enchantments_ordered(enchants, &mut stack);
        stack
    }

    fn make_book(enchants: &[(i16, i16)]) -> ItemStack {
        make_enchanted(ITEM_ID_ENCHANTED_BOOK, 0, enchants)
    }

    // ------------------------------------------------------------------------
    // Anvil Tests
    // ------------------------------------------------------------------------

    #[test]
    fn anvil_material_repair_25_percent_and_prior_work_penalty() {
        // Diamond sword (max durability 1561): 1561 / 4 = 390 durability restored per diamond.
        // Damage 1000 -> uses 3 diamonds (390 + 390 + 220 = 1000), op_cost = 3, RepairCost 0 -> 1.
        let sword = ItemStack::new(276, 1, 1000);
        let diamonds = ItemStack::new(264, 5, 0);

        let res = compute_anvil_output(Some(&sword), Some(&diamonds), None, false);
        assert!(!res.too_expensive);
        assert_eq!(res.level_cost, 3);
        assert_eq!(res.material_cost, 3);
        let out = res.output.expect("repaired sword");
        assert_eq!(out.damage, 0);
        assert_eq!(get_repair_cost(&out), 1);

        // With only 2 diamonds available: repairs 780 -> damage becomes 220, material_cost = 2.
        let two_diamonds = ItemStack::new(264, 2, 0);
        let res2 = compute_anvil_output(Some(&sword), Some(&two_diamonds), None, false);
        assert_eq!(res2.level_cost, 2);
        assert_eq!(res2.material_cost, 2);
        assert_eq!(res2.output.unwrap().damage, 220);

        // Undamaged item cannot be material-repaired.
        let fresh = ItemStack::new(276, 1, 0);
        let res3 = compute_anvil_output(Some(&fresh), Some(&diamonds), None, false);
        assert_eq!(res3.output, None);
        assert_eq!(res3.level_cost, 0);
        assert_eq!(res3.material_cost, 0);

        // Verify all material tiers: leather, planks, cobble, iron, gold, diamond.
        assert!(is_repairable_by(298, 334)); // leather helmet <- leather
        assert!(is_repairable_by(270, 5)); // wooden pickaxe <- planks
        assert!(is_repairable_by(274, 4)); // stone pickaxe <- cobblestone
        assert!(is_repairable_by(257, 265)); // iron pickaxe <- iron ingot
        assert!(is_repairable_by(303, 265)); // chainmail chestplate <- iron ingot
        assert!(is_repairable_by(283, 266)); // golden sword <- gold ingot
        assert!(is_repairable_by(311, 264)); // diamond chestplate <- diamond
        assert!(!is_repairable_by(293, 264)); // vanilla 1.8.9 hoes are not material-repairable
    }

    #[test]
    fn anvil_item_combine_12_percent_bonus_and_enchant_merge() {
        // Two damaged diamond swords (max 1561):
        // left dmg = 1000 (rem 561), right dmg = 1000 (rem 561)
        // bonus = 1561 * 12 / 100 = 187 -> combined rem = 561 + 561 + 187 = 1309 -> new dmg = 252
        // Repair adds +2 levels.
        // Left: Sharpness III (16, 3), Unbreaking II (34, 2)
        // Right: Sharpness III (16, 3) -> Sharpness IV (weight 10 => mult 1 => +4)
        //        Fire Aspect I (20, 1) -> Fire Aspect I (weight 2 => mult 4 => +4)
        // Total cost = 2 (repair) + 4 (Sharp IV) + 4 (Fire Aspect I) = 10 levels.
        let left = make_enchanted(276, 1000, &[(16, 3), (34, 2)]);
        let right = make_enchanted(276, 1000, &[(16, 3), (20, 1)]);

        let res = compute_anvil_output(Some(&left), Some(&right), None, false);
        assert!(!res.too_expensive);
        assert_eq!(res.level_cost, 10);
        assert_eq!(res.material_cost, 0);
        let out = res.output.expect("combined sword");
        assert_eq!(out.damage, 252);
        assert_eq!(out.enchantment_level(16), Some(4));
        assert_eq!(out.enchantment_level(34), Some(2));
        assert_eq!(out.enchantment_level(20), Some(1));
        assert_eq!(get_repair_cost(&out), 1);
    }

    #[test]
    fn anvil_enchanted_book_halving_and_incompatibility() {
        // Infinity I (weight 1 => item mult 8, book mult 4) on a Bow:
        let bow = ItemStack::new(261, 1, 0);
        let infinity_book = make_book(&[(51, 1)]);
        let res = compute_anvil_output(Some(&bow), Some(&infinity_book), None, false);
        assert_eq!(res.level_cost, 4);
        assert_eq!(res.output.as_ref().unwrap().enchantment_level(51), Some(1));

        // Silk Touch I book (weight 1 => book mult 4) + Fortune III pickaxe:
        // Incompatible! Silk Touch is NOT applied, and 1.8.9 adds +1 conflict penalty.
        let fortune_pick = make_enchanted(278, 0, &[(35, 3)]);
        let silk_book = make_book(&[(33, 1)]);
        let conflict = compute_anvil_output(Some(&fortune_pick), Some(&silk_book), None, false);
        assert_eq!(conflict.level_cost, 1);
        let out = conflict.output.expect("1.8.9 conflict yields output");
        assert_eq!(out.enchantment_level(35), Some(3));
        assert_eq!(out.enchantment_level(33), None);

        // Sharpness V sword + Smite V book -> incompatible, Smite not applied, Sharpness V kept.
        let sharp_sword = make_enchanted(276, 0, &[(16, 5)]);
        let smite_book = make_book(&[(17, 5)]);
        let sword_conflict =
            compute_anvil_output(Some(&sharp_sword), Some(&smite_book), None, false);
        assert_eq!(sword_conflict.level_cost, 1);
        let out_sword = sword_conflict.output.unwrap();
        assert_eq!(out_sword.enchantment_level(16), Some(5));
        assert_eq!(out_sword.enchantment_level(17), None);

        // Depth Strider III book (weight 2 => book mult 2) on Diamond Boots -> cost 2 * 3 = 6.
        let boots = ItemStack::new(313, 1, 0);
        let ds_book = make_book(&[(8, 3)]);
        let ds_res = compute_anvil_output(Some(&boots), Some(&ds_book), None, false);
        assert_eq!(ds_res.level_cost, 6);
        assert_eq!(ds_res.output.unwrap().enchantment_level(8), Some(3));
    }

    #[test]
    fn anvil_rename_cap_and_too_expensive_survival_vs_creative() {
        // Prior work penalty progression: 0 -> 1 -> 3 -> 7 -> 15 -> 31 -> 63
        let mut r = 0;
        for expected in [1, 3, 7, 15, 31, 63] {
            r = next_repair_cost(r);
            assert_eq!(r, expected);
        }

        // Sword with RepairCost = 39:
        // - Rename only: 39 + 1 = 40 -> capped at 39 in 1.8.9, NOT too expensive!
        let mut high_pen_sword = ItemStack::new(276, 1, 500);
        set_repair_cost(&mut high_pen_sword, 39);
        let rename_only =
            compute_anvil_output(Some(&high_pen_sword), None, Some("Excalibur"), false);
        assert!(!rename_only.too_expensive);
        assert_eq!(rename_only.level_cost, 39);
        let renamed = rename_only.output.expect("rename-only succeeds at cap 39");
        assert_eq!(renamed.display_name(), Some("Excalibur"));
        assert_eq!(get_repair_cost(&renamed), 79);

        // Clearing custom name with blank string costs +1 (capped at 39 when prior work is 79).
        let clear = compute_anvil_output(Some(&renamed), None, Some("   "), false);
        assert!(!clear.too_expensive);
        assert_eq!(clear.level_cost, 39);
        assert_eq!(clear.output.unwrap().display_name(), None);

        // Repairing with a diamond when RepairCost = 39: 39 + 1 = 40 -> Too Expensive in survival!
        let diamond = ItemStack::new(264, 1, 0);
        let survival = compute_anvil_output(Some(&high_pen_sword), Some(&diamond), None, false);
        assert!(survival.too_expensive);
        assert_eq!(survival.level_cost, 40);
        assert_eq!(survival.output, None);

        // Same operation in Creative mode bypasses the >= 40 gate!
        let creative = compute_anvil_output(Some(&high_pen_sword), Some(&diamond), None, true);
        assert!(!creative.too_expensive);
        assert_eq!(creative.level_cost, 40);
        assert!(creative.output.is_some());
    }

    // ------------------------------------------------------------------------
    // Enchanting Table Tests
    // ------------------------------------------------------------------------

    #[test]
    fn java_random_matches_openjdk_exact_sequence() {
        // Verified against exact 48-bit java.util.Random(12345L) LCG arithmetic:
        // nextInt(8) = 2, nextInt(16) = 8, nextInt(50) = 41, nextFloat() = 0.9171147
        let mut rng = JavaRandom::new(12345);
        assert_eq!(rng.next_int_bound(8), 2);
        assert_eq!(rng.next_int_bound(16), 8);
        assert_eq!(rng.next_int_bound(50), 41);
        let f = rng.next_float();
        assert!((f - 0.917_114_7).abs() < 1e-6, "got {f}");

        // Negative seed sign-extension parity (xpSeed: i32 -> i64).
        let mut neg_a = JavaRandom::new(-1i32 as i64);
        let mut neg_b = JavaRandom::new(0);
        neg_b.set_seed(-1i64);
        assert_eq!(neg_a.raw_seed(), neg_b.raw_seed());
        assert_eq!(neg_a.next_int_bound(100), neg_b.next_int_bound(100));
    }

    #[test]
    fn anvil_book_combine_and_unbreakable_and_creative_override() {
        // Two Sharpness IV books -> Sharpness V book (cost = 1 * 5 = 5, RepairCost = 1)
        let book_a = make_book(&[(16, 4)]);
        let book_b = make_book(&[(16, 4)]);
        let res = compute_anvil_output(Some(&book_a), Some(&book_b), None, false);
        assert!(!res.too_expensive);
        assert_eq!(res.level_cost, 5);
        let out = res.output.expect("combined book");
        assert_eq!(out.item_id, ITEM_ID_ENCHANTED_BOOK);
        assert_eq!(out.stored_enchantments().len(), 1);
        assert_eq!(out.enchantment_level(16), Some(5));
        assert_eq!(get_repair_cost(&out), 1);

        // Axe + Sharpness V book succeeds via Anvil (unlike Enchanting Table!)
        let axe = ItemStack::new(279, 1, 0);
        let sharp_book = make_book(&[(16, 5)]);
        let axe_res = compute_anvil_output(Some(&axe), Some(&sharp_book), None, false);
        assert_eq!(axe_res.level_cost, 5);
        assert_eq!(axe_res.output.unwrap().enchantment_level(16), Some(5));

        // Sword + Efficiency book fails in Survival (no applicable enchant, op_cost == 0)
        // but succeeds in Creative mode!
        let sword = ItemStack::new(276, 1, 0);
        let eff_book = make_book(&[(32, 3)]);
        let surv = compute_anvil_output(Some(&sword), Some(&eff_book), None, false);
        assert_eq!(surv.output, None);
        let crea = compute_anvil_output(Some(&sword), Some(&eff_book), None, true);
        assert_eq!(crea.level_cost, 3);
        assert_eq!(crea.output.unwrap().enchantment_level(32), Some(3));
    }

    #[test]
    fn furnace_smelts_multiple_items_with_one_coal() {
        // 1 coal = 1600 ticks -> smelts exactly 8 iron ore (8 * 200 = 1600 ticks).
        let mut furnace = FurnaceLogicState::new();
        furnace.input = Some(ItemStack::new(15, 9, 0)); // 9 Iron Ore
        furnace.fuel = Some(ItemStack::new(263, 1, 0)); // 1 Coal (1600 ticks)

        for _ in 0..1600 {
            furnace.tick();
        }
        assert_eq!(furnace.output, Some(ItemStack::new(265, 8, 0)));
        assert_eq!(furnace.input, Some(ItemStack::new(15, 1, 0)));
        assert_eq!(furnace.burn_time, 1); // 1600 -> consumed on tick 1, decremented 1599 times

        // Tick 1601 burns the last burn tick -> burn_time = 0, no fuel left -> cook_time cools.
        furnace.tick();
        assert_eq!(furnace.burn_time, 0);
        assert_eq!(furnace.output, Some(ItemStack::new(265, 8, 0)));
        assert!((furnace.stored_experience - 5.6).abs() < 1e-4);
    }

    #[test]
    fn enchanting_item_enchantability_and_lapis_costs() {
        assert_eq!(item_enchantability(268), 15); // wood sword
        assert_eq!(item_enchantability(272), 5); // stone sword
        assert_eq!(item_enchantability(267), 14); // iron sword
        assert_eq!(item_enchantability(283), 22); // gold sword
        assert_eq!(item_enchantability(276), 10); // diamond sword
        assert_eq!(item_enchantability(340), 1); // book
        assert_eq!(item_enchantability(261), 1); // bow
        assert_eq!(item_enchantability(346), 1); // fishing rod
        assert_eq!(item_enchantability(298), 15); // leather armor
        assert_eq!(item_enchantability(302), 12); // chain armor
        assert_eq!(item_enchantability(306), 9); // iron armor
        assert_eq!(item_enchantability(314), 25); // gold armor
        assert_eq!(item_enchantability(310), 10); // diamond armor
        assert_eq!(item_enchantability(1), 0); // stone (not enchantable)

        assert_eq!(enchanting_lapis_cost(0), 1);
        assert_eq!(enchanting_lapis_cost(1), 2);
        assert_eq!(enchanting_lapis_cost(2), 3);
    }

    #[test]
    fn enchanting_offers_and_rolls_are_deterministic_and_consistent() {
        let xp_seed = 0x1A2B_3C4D;
        let offers = compute_enchanting_offers(xp_seed, 276, 15); // Diamond sword, 15 shelves

        // With 15 shelves, slot 2 must be level 30 (`max(base, 15 * 2) == 30` since base <= 30).
        assert_eq!(offers[2].level_cost, 30);
        assert!(offers[0].level_cost >= 1 && offers[0].level_cost <= 10);
        assert!(offers[1].level_cost >= offers[0].level_cost);

        // Bookshelves above 15 are clamped to 15.
        assert_eq!(compute_enchanting_offers(xp_seed, 276, 30), offers);

        // Every offer's clue enchantment MUST appear in `roll_enchantments` for that slot!
        for slot in 0..3 {
            let offer = offers[slot];
            assert!(offer.clue_enchant_id >= 0);
            assert!(offer.clue_level >= 1);
            let rolled = roll_enchantments(xp_seed, slot, 276, offer.level_cost);
            assert!(!rolled.is_empty());
            assert!(
                rolled.contains(&(offer.clue_enchant_id as u16, offer.clue_level as i16)),
                "slot {slot}: clue {:?} missing from rolled {:?}",
                offer,
                rolled
            );

            // All rolled enchantments must be mutually compatible and valid for sword.
            for (i, &(id_a, lvl_a)) in rolled.iter().enumerate() {
                let ench_a = EnchantmentId::from_id(id_a as i16).expect("valid enchant id");
                assert!(enchantment_table_can_enchant(ench_a, 276));
                assert!(lvl_a >= 1 && lvl_a <= ench_a.max_level());
                for &(id_b, _) in &rolled[(i + 1)..] {
                    let ench_b = EnchantmentId::from_id(id_b as i16).expect("valid enchant id");
                    assert!(
                        ench_a.is_compatible_with(ench_b),
                        "incompatible pair {ench_a:?} & {ench_b:?}"
                    );
                }
            }
        }

        // Unenchantable items produce empty offers.
        assert_eq!(
            compute_enchanting_offers(xp_seed, 4, 15),
            [EnchantingOffer::EMPTY; 3]
        );

        // Plain book (340) can roll enchantments from any category and still matches its clue.
        let book_offers = compute_enchanting_offers(xp_seed, ITEM_ID_BOOK, 15);
        assert_eq!(book_offers[2].level_cost, 30);
        let book_rolled = roll_enchantments(xp_seed, 2, ITEM_ID_BOOK, book_offers[2].level_cost);
        assert!(book_rolled.contains(&(
            book_offers[2].clue_enchant_id as u16,
            book_offers[2].clue_level as i16
        )));

        // Diamond axe (279) on enchanting table must NEVER roll sword-only Sharpness/Smite/BoA.
        for seed in 0..200 {
            let axe_rolled = roll_enchantments(seed, 2, 279, 30);
            for &(id, _) in &axe_rolled {
                assert!(
                    !matches!(id, 16 | 17 | 18 | 19 | 20 | 21),
                    "axe rolled weapon-only enchant {id} at seed {seed}"
                );
            }
        }
    }

    // ------------------------------------------------------------------------
    // Brewing Stand Tests
    // ------------------------------------------------------------------------

    #[test]
    fn brewing_all_14_vanilla_189_ingredients() {
        // 1. Water (0) + Nether Wart (372) -> Awkward (16)
        assert_eq!(apply_brewing_ingredient(0, 372), Some(16));
        // Awkward + Nether Wart again -> None (no change)
        assert_eq!(apply_brewing_ingredient(16, 372), None);
        // Awkward + Redstone (331) -> None (neither has potion effects, old > 0)
        assert_eq!(apply_brewing_ingredient(16, 331), None);

        // 2. Awkward (16) + Sugar (353) -> Swiftness (8194)
        let swift = apply_brewing_ingredient(16, 353).unwrap();
        assert_eq!(swift, 8194);
        // 3. Swiftness + Redstone (331) -> Extended Swiftness (8258, 8:00)
        let swift_ext = apply_brewing_ingredient(swift, 331).unwrap();
        assert_eq!(swift_ext, 8258);
        // 4. Swiftness + Glowstone (348) -> Swiftness II (8226, 1:30)
        let swift_ii = apply_brewing_ingredient(swift, 348).unwrap();
        assert_eq!(swift_ii, 8226);
        // 5. Swiftness + Gunpowder (289) -> Splash Swiftness (16386)
        let swift_splash = apply_brewing_ingredient(swift, 289).unwrap();
        assert_eq!(swift_splash, 16386);
        // Splash Swiftness + Gunpowder again -> None
        assert_eq!(apply_brewing_ingredient(swift_splash, 289), None);
        // Water + Gunpowder -> None
        assert_eq!(apply_brewing_ingredient(0, 289), None);

        // 6. Fermented Spider Eye (376):
        // Water (0) -> Weakness (8200); Swiftness (8194) -> Slowness (8202)
        assert_eq!(apply_brewing_ingredient(0, 376), Some(8200));
        assert_eq!(apply_brewing_ingredient(8194, 376), Some(8202));

        // 7. Awkward (16) + Spider Eye (375) -> Poison (8196)
        let poison = apply_brewing_ingredient(16, 375).unwrap();
        assert_eq!(poison, 8196);
        // Poison + Fermented Spider Eye -> Harming (8204)
        assert_eq!(apply_brewing_ingredient(poison, 376), Some(8204));

        // 8. Awkward (16) + Ghast Tear (370) -> Regeneration (8193)
        assert_eq!(apply_brewing_ingredient(16, 370), Some(8193));

        // 9. Awkward (16) + Blaze Powder (377) -> Strength (8201)
        assert_eq!(apply_brewing_ingredient(16, 377), Some(8201));

        // 10. Awkward (16) + Magma Cream (378) -> Fire Resistance (8195)
        let fire_res = apply_brewing_ingredient(16, 378).unwrap();
        assert_eq!(fire_res, 8195);
        // Fire Resistance cannot be amplified with Glowstone in 1.8.9!
        assert_eq!(apply_brewing_ingredient(fire_res, 348), None);
        // Fire Resistance CAN be extended with Redstone (8259).
        assert_eq!(apply_brewing_ingredient(fire_res, 331), Some(8259));

        // 11. Awkward (16) + Glistering Melon (382) -> Healing (8197)
        let healing = apply_brewing_ingredient(16, 382).unwrap();
        assert_eq!(healing, 8197);
        // Instant Health cannot be extended with Redstone in 1.8.9!
        assert_eq!(apply_brewing_ingredient(healing, 331), None);
        // Instant Health CAN be upgraded to Healing II with Glowstone (8229).
        assert_eq!(apply_brewing_ingredient(healing, 348), Some(8229));

        // 12. Awkward (16) + Golden Carrot (396) -> Night Vision (8198)
        let night_vis = apply_brewing_ingredient(16, 396).unwrap();
        assert_eq!(night_vis, 8198);
        // Night Vision + Fermented Spider Eye -> Invisibility (8206)
        assert_eq!(apply_brewing_ingredient(night_vis, 376), Some(8206));

        // 13. Awkward (16) + Pufferfish (349:3) -> Water Breathing (8205)
        assert_eq!(apply_brewing_ingredient(16, 349), Some(8205));
        assert_eq!(
            apply_brewing_ingredient_stack(16, &ItemStack::new(349, 1, 3)),
            Some(8205)
        );
        // Raw Cod (349:0) is NOT a valid brewing ingredient!
        assert_eq!(
            apply_brewing_ingredient_stack(16, &ItemStack::new(349, 1, 0)),
            None
        );

        // 14. Awkward (16) + Rabbit's Foot (414) -> Leaping (8203)
        assert_eq!(apply_brewing_ingredient(16, 414), Some(8203));
    }

    #[test]
    fn brewing_stand_400_tick_cycle_and_interruption() {
        let mut stand = BrewingStandState::new();
        stand.bottles[0] = Some(ItemStack::new(ITEM_ID_POTION, 1, 0)); // Water
        stand.bottles[2] = Some(ItemStack::new(ITEM_ID_POTION, 1, 0)); // Water
        stand.ingredient = Some(ItemStack::new(372, 2, 0)); // 2 Nether Wart

        assert!(stand.can_brew());

        // Tick 1 initiates the 400-tick countdown.
        assert!(!stand.tick());
        assert_eq!(stand.brew_time, 400);

        // Ticks 2..=400 count 399..=1 without completing yet.
        for expected_remaining in (1..400).rev() {
            assert!(!stand.tick());
            assert_eq!(stand.brew_time, expected_remaining);
        }

        // Final tick (401st) reaches 0, transforms bottles to Awkward (16), consumes 1 wart.
        assert!(stand.tick());
        assert_eq!(stand.brew_time, 0);
        assert_eq!(stand.bottles[0].as_ref().unwrap().damage, 16);
        assert_eq!(stand.bottles[1], None);
        assert_eq!(stand.bottles[2].as_ref().unwrap().damage, 16);
        assert_eq!(stand.ingredient.as_ref().unwrap().count, 1);
        assert!(!stand.can_brew()); // Awkward + Nether Wart cannot brew again.

        // Start a Sugar brew and swap ingredient mid-brew -> resets brew_time to 0.
        stand.ingredient = Some(ItemStack::new(353, 1, 0)); // Sugar
        assert!(!stand.tick());
        assert_eq!(stand.brew_time, 400);
        assert!(!stand.tick());
        assert_eq!(stand.brew_time, 399);
        stand.ingredient = Some(ItemStack::new(377, 1, 0)); // Swap to Blaze Powder
        assert!(!stand.tick());
        assert_eq!(stand.brew_time, 0);
    }

    // ------------------------------------------------------------------------
    // Furnace Tests
    // ------------------------------------------------------------------------

    #[test]
    fn furnace_fuel_table_and_smelting_recipes_match_189() {
        // Fuel burn times
        assert_eq!(fuel_burn_time(327), 20000); // lava_bucket
        assert_eq!(fuel_burn_time(173), 16000); // coal_block
        assert_eq!(fuel_burn_time(369), 2400); // blaze_rod
        assert_eq!(fuel_burn_time(263), 1600); // coal / charcoal
        assert_eq!(fuel_burn_time(5), 300); // planks
        assert_eq!(fuel_burn_time(17), 300); // log
        assert_eq!(fuel_burn_time(162), 300); // log2
        assert_eq!(fuel_burn_time(54), 300); // chest
        assert_eq!(fuel_burn_time(85), 300); // fence
        assert_eq!(fuel_burn_time(425), 300); // banner
        assert_eq!(fuel_burn_time(270), 200); // wooden_pickaxe
        assert_eq!(fuel_burn_time(290), 200); // wooden_hoe
        assert_eq!(fuel_burn_time(126), 150); // wooden_slab
        assert_eq!(fuel_burn_time(280), 100); // stick
        assert_eq!(fuel_burn_time(6), 100); // sapling
        assert_eq!(fuel_burn_time(325), 0); // empty bucket

        // All 26 vanilla smelting recipes spot checks
        assert_eq!(smelting_result(15, 0), Some((265, 0, 0.7))); // iron_ore
        assert_eq!(smelting_result(14, 0), Some((266, 0, 1.0))); // gold_ore
        assert_eq!(smelting_result(56, 0), Some((264, 0, 1.0))); // diamond_ore
        assert_eq!(smelting_result(129, 0), Some((388, 0, 1.0))); // emerald_ore
        assert_eq!(smelting_result(16, 0), Some((263, 0, 0.1))); // coal_ore
        assert_eq!(smelting_result(73, 0), Some((331, 0, 0.7))); // redstone_ore
        assert_eq!(smelting_result(21, 0), Some((351, 4, 0.2))); // lapis_ore
        assert_eq!(smelting_result(153, 0), Some((406, 0, 0.2))); // quartz_ore
        assert_eq!(smelting_result(4, 0), Some((1, 0, 0.1))); // cobble -> stone
        assert_eq!(smelting_result(12, 1), Some((20, 0, 0.1))); // red sand -> glass
        assert_eq!(smelting_result(98, 0), Some((98, 2, 0.1))); // stonebrick -> cracked
        assert_eq!(smelting_result(98, 1), None); // mossy stonebrick cannot smelt
        assert_eq!(smelting_result(337, 0), Some((336, 0, 0.3))); // clay ball -> brick
        assert_eq!(smelting_result(82, 0), Some((172, 0, 0.35))); // clay block -> hardened clay
        assert_eq!(smelting_result(81, 0), Some((351, 2, 0.2))); // cactus -> green dye
        assert_eq!(smelting_result(17, 2), Some((263, 1, 0.15))); // birch log -> charcoal
        assert_eq!(smelting_result(162, 1), Some((263, 1, 0.15))); // dark oak log -> charcoal
        assert_eq!(smelting_result(87, 0), Some((405, 0, 0.1))); // netherrack -> netherbrick
        assert_eq!(smelting_result(19, 1), Some((19, 0, 0.15))); // wet sponge -> dry sponge
        assert_eq!(smelting_result(19, 0), None); // dry sponge cannot smelt
        assert_eq!(smelting_result(319, 0), Some((320, 0, 0.35))); // porkchop
        assert_eq!(smelting_result(363, 0), Some((364, 0, 0.35))); // beef
        assert_eq!(smelting_result(365, 0), Some((366, 0, 0.35))); // chicken
        assert_eq!(smelting_result(411, 0), Some((412, 0, 0.35))); // rabbit
        assert_eq!(smelting_result(423, 0), Some((424, 0, 0.35))); // mutton
        assert_eq!(smelting_result(392, 0), Some((393, 0, 0.35))); // potato
        assert_eq!(smelting_result(349, 0), Some((350, 0, 0.35))); // cod
        assert_eq!(smelting_result(349, 1), Some((350, 1, 0.35))); // salmon
        assert_eq!(smelting_result(349, 2), None); // clownfish
        assert_eq!(smelting_result(349, 3), None); // pufferfish
    }

    #[test]
    fn furnace_tick_lava_bucket_empty_and_wet_sponge_water_bucket() {
        let mut furnace = FurnaceLogicState::new();
        furnace.input = Some(ItemStack::new(19, 1, 1)); // Wet Sponge
        furnace.fuel = Some(ItemStack::new(ITEM_ID_LAVA_BUCKET, 1, 0));

        // Tick 1: consumes lava bucket -> leaves empty bucket (325), burn_time = 20000, cook_time = 1.
        assert!(furnace.tick());
        assert_eq!(furnace.burn_time, 20000);
        assert_eq!(furnace.current_item_burn_time, 20000);
        assert_eq!(furnace.cook_time, 1);
        assert_eq!(furnace.fuel, Some(ItemStack::new(ITEM_ID_BUCKET, 1, 0)));

        // Advance remaining 199 ticks to finish smelting Wet Sponge.
        for _ in 0..198 {
            assert!(!furnace.tick());
        }
        assert!(furnace.tick()); // 200th tick completes smelt!
        assert_eq!(furnace.cook_time, 0);
        assert_eq!(furnace.input, None);
        assert_eq!(furnace.output, Some(ItemStack::new(19, 1, 0))); // Dry Sponge
        // Empty bucket in fuel slot became a Water Bucket!
        assert_eq!(
            furnace.fuel,
            Some(ItemStack::new(ITEM_ID_WATER_BUCKET, 1, 0))
        );
        assert!((furnace.stored_experience - 0.15).abs() < 1e-6);
    }

    #[test]
    fn furnace_cook_time_cools_down_by_2_when_fuel_runs_out() {
        // 1 stick = 100 burn ticks (not enough to smelt 1 iron ore = 200 ticks).
        let mut furnace = FurnaceLogicState::new();
        furnace.input = Some(ItemStack::new(15, 1, 0)); // Iron Ore
        furnace.fuel = Some(ItemStack::new(280, 1, 0)); // 1 Stick (100 ticks)

        // Tick 1: consumes stick, burn_time = 100, cook_time = 1.
        furnace.tick();
        assert_eq!(furnace.burn_time, 100);
        assert_eq!(furnace.cook_time, 1);
        assert_eq!(furnace.fuel, None);

        // Next 99 ticks: burn_time drops 99..=1, cook_time rises 2..=100.
        for _ in 0..99 {
            furnace.tick();
        }
        assert_eq!(furnace.burn_time, 1);
        assert_eq!(furnace.cook_time, 100);

        // Next tick: burn_time drops 1 -> 0, no fuel left, cook_time cools down 100 -> 98!
        furnace.tick();
        assert_eq!(furnace.burn_time, 0);
        assert_eq!(furnace.cook_time, 98);
        assert_eq!(furnace.output, None);
    }

    #[test]
    fn wave1b_anvil_unnamed_repair_no_extra_rename_cost_and_cooked_pufferfish_brewing() {
        // Unnamed damaged diamond sword (276) repaired with 1 diamond (264), passing its
        // default name `"diamond_sword"` in the anvil text box must NOT charge +1 rename level
        // or write `display.Name`.
        let sword = ItemStack::new(276, 1, 300);
        let diamond = ItemStack::new(264, 1, 0);
        let res = compute_anvil_output(Some(&sword), Some(&diamond), Some("diamond_sword"), false);
        assert_eq!(res.level_cost, 1, "pure 1-material repair without custom rename costs 1 level");
        let out = res.output.expect("repaired sword");
        assert_eq!(out.display_name(), None, "must not write italicized display.Name on pure repair");

        // Pufferfish brewing accepts both 349:3 and 350:3 (ItemFishFood.java:35), rejects 350:0.
        assert_eq!(
            apply_brewing_ingredient_stack(16, &ItemStack::new(349, 1, 3)),
            Some(8205)
        );
        assert_eq!(
            apply_brewing_ingredient_stack(16, &ItemStack::new(350, 1, 3)),
            Some(8205)
        );
        assert_eq!(
            apply_brewing_ingredient_stack(16, &ItemStack::new(350, 1, 0)),
            None
        );
    }

    #[test]
    fn wave12a_directed_enchantment_compatibility_asymmetry_anvil_and_table() {
        // 1. Anvil (`ContainerRepair.java:191` / client `:195`):
        // Directed check `right_ench.canApplyTogether(left_ench)`:
        // - `SilkTouch` (33) only rejects `Fortune` (35) (`EnchantmentUntouching.java:29-31`),
        //   so Left=`Looting III` + Right=`Silk Touch I` COMBINES!
        let looting_book = make_book(&[(21, 3)]);
        let silk_book = make_book(&[(33, 1)]);
        let forward = compute_anvil_output(Some(&looting_book), Some(&silk_book), None, false);
        assert_eq!(forward.level_cost, 4, "Silk Touch book mult 4 * level 1 = 4");
        let fwd_out = forward.output.expect("Looting + Silk Touch book combines in 1.8.9");
        assert_eq!(fwd_out.enchantment_level(21), Some(3));
        assert_eq!(fwd_out.enchantment_level(33), Some(1));

        // - Reverse: Left=`Silk Touch I` + Right=`Looting III`:
        //   `Looting.canApplyTogether(SilkTouch)` is FALSE (`EnchantmentLootBonus.java:33-35`),
        //   so Looting is rejected with +1 conflict cost!
        let reverse = compute_anvil_output(Some(&silk_book), Some(&looting_book), None, false);
        assert_eq!(reverse.level_cost, 1);
        let rev_out = reverse.output.expect("conflict yields output with +1 cost");
        assert_eq!(rev_out.enchantment_level(33), Some(1));
        assert_eq!(rev_out.enchantment_level(21), None);

        // - Same asymmetry for `LuckOfTheSea` (61) vs `SilkTouch` (33):
        let luck_book = make_book(&[(61, 3)]);
        let luck_plus_silk = compute_anvil_output(Some(&luck_book), Some(&silk_book), None, false);
        assert_eq!(luck_plus_silk.level_cost, 4);
        let ls_out = luck_plus_silk.output.expect("LuckOfTheSea + SilkTouch combines");
        assert_eq!(ls_out.enchantment_level(61), Some(3));
        assert_eq!(ls_out.enchantment_level(33), Some(1));

        let silk_plus_luck = compute_anvil_output(Some(&silk_book), Some(&luck_book), None, false);
        assert_eq!(silk_plus_luck.level_cost, 1);
        let sl_out = silk_plus_luck.output.expect("conflict yields output with +1 cost");
        assert_eq!(sl_out.enchantment_level(33), Some(1));
        assert_eq!(sl_out.enchantment_level(61), None);

        // - `Fortune` (35) and `SilkTouch` (33) reject each other in BOTH directions:
        let fortune_book = make_book(&[(35, 3)]);
        let f_plus_s = compute_anvil_output(Some(&fortune_book), Some(&silk_book), None, false);
        assert_eq!(f_plus_s.level_cost, 1);
        assert_eq!(f_plus_s.output.as_ref().unwrap().enchantment_level(33), None);
        let s_plus_f = compute_anvil_output(Some(&silk_book), Some(&fortune_book), None, false);
        assert_eq!(s_plus_f.level_cost, 1);
        assert_eq!(s_plus_f.output.as_ref().unwrap().enchantment_level(35), None);

        // 2. Enchanting Table (`EnchantmentHelper.java:297`):
        // Plain book (`ITEM_ID_BOOK`) uses directed `chosen.canApplyTogether(candidate)`:
        // rolling `SilkTouch` (33) first ALLOWS `Looting` (21) or `LuckOfTheSea` (61) later,
        // whereas rolling `Looting` or `LuckOfTheSea` first NEVER allows `SilkTouch` later.
        let mut saw_silk_then_looting = false;
        let mut saw_silk_then_luck = false;
        for seed in 0..20_000i64 {
            let mut rng = JavaRandom::new(seed);
            let rolled = build_enchantment_list(&mut rng, ITEM_ID_BOOK, 30);
            let silk_pos = rolled.iter().position(|&(id, _)| id == 33);
            let looting_pos = rolled.iter().position(|&(id, _)| id == 21);
            let luck_pos = rolled.iter().position(|&(id, _)| id == 61);
            let fortune_pos = rolled.iter().position(|&(id, _)| id == 35);

            assert!(
                !(silk_pos.is_some() && fortune_pos.is_some()),
                "SilkTouch and Fortune are mutually exclusive (seed {seed}: {rolled:?})"
            );
            if let (Some(sp), Some(lp)) = (silk_pos, looting_pos) {
                assert!(
                    sp < lp,
                    "Looting before SilkTouch must be impossible (seed {seed}: {rolled:?})"
                );
                saw_silk_then_looting = true;
            }
            if let (Some(sp), Some(lp)) = (silk_pos, luck_pos) {
                assert!(
                    sp < lp,
                    "LuckOfTheSea before SilkTouch must be impossible (seed {seed}: {rolled:?})"
                );
                saw_silk_then_luck = true;
            }
        }
        assert!(
            saw_silk_then_looting,
            "expected at least one book seed rolling SilkTouch then Looting"
        );
        assert!(
            saw_silk_then_luck,
            "expected at least one book seed rolling SilkTouch then LuckOfTheSea"
        );
    }
}
