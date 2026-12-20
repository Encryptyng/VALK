//! Item icons shared by the inventory, creative catalog, hotbar and in-world item meshes.
//!
//! Resolve the atlas layers directly when only the appearance is needed. Tooltip construction
//! belongs to the inventory and the creative catalog, outside the per-frame entity path.

mod block_atlas;
mod catalog;
mod colormaps;
mod mapping;
#[cfg(test)]
mod tests;
mod tooltip;
mod visual;

pub use block_atlas::build_vanilla_block_icon_atlas;
pub use catalog::*;
pub use colormaps::{
    LILY_PAD_WORLD_TINT_RGB, active_biome_colormaps, active_foliage_tint_rgb, active_grass_tint_rgb,
    set_active_biome_colormaps,
};
pub use mapping::{potion_tint, resolve_icon_spec};
pub use tooltip::item_has_subtypes;
pub use visual::resolve_item_visual_uv;

use valkyria_assets::{BlockAtlas, block_icons::BlockIconAtlas};
use valkyria_nbt::ItemStack;
use valkyria_ui::{HotbarSlot, ItemIconAtlas, SlotItem, book_and_tooltips::item_durability_frac};
use tooltip::{build_default_tooltip_lore_ex, format_vanilla_tooltip_title};

/// Exact vanilla 1.8.9 `PotionHelper.getPotionEffects(damage, false)` non-empty check
/// (`PotionHelper.java:447-459`): Water (`0`), Awkward (`16`), Thick (`32`), Mundane (`64`),
/// Extended Mundane (`8192`), and base nibbles `0`/`7`/`15` yield zero effects and NO glint.
#[inline]
pub const fn potion_damage_has_effects(damage: i16) -> bool {
    if damage == 0 {
        return false;
    }
    matches!(damage & 0x0F, 1..=6 | 8..=14)
}

/// Exact vanilla 1.8.9 `Item.hasEffect(ItemStack)` enchantment glint predicate:
/// - Any enchanted stack (`!ench.is_empty()`)
/// - Bottle o' Enchanting (`384`, `ItemExpBottle`)
/// - Written Book (`387`, `ItemEditableBook`)
/// - Nether Star (`399`, `ItemSimpleFoiled`)
/// - Enchanted Book (`403`, `ItemEnchantedBook`)
/// - Enchanted Golden Apple / Notch Apple (`322:1`, `ItemAppleGold`)
/// - Potions (`373`, `ItemPotion`) ONLY when `damage` actually maps to potion effects
#[inline]
pub const fn item_has_glint(item_id: i16, damage: i16, enchanted: bool) -> bool {
    enchanted
        || matches!(item_id, 384 | 387 | 399 | 403)
        || (item_id == 322 && damage > 0)
        || (item_id == 373 && potion_damage_has_effects(damage))
}

/// Returns `true` if `stack` should render with the vanilla 1.8.9 enchantment glint sheen.
/// Exact vanilla `ItemStack.isItemEnchanted()`: presence of `ench` list tag (even empty `ench: []`!) grants glint.
#[inline]
pub fn stack_has_glint(stack: &ItemStack) -> bool {
    if item_has_glint(stack.item_id, stack.damage, false) {
        return true;
    }
    let Some(nbt) = stack.nbt.as_ref() else {
        return false;
    };
    if matches!(nbt.get("ench"), Some(valkyria_nbt::NbtTag::List(_))) {
        return true;
    }
    if let Some(valkyria_nbt::NbtTag::List(stored)) = nbt.get("StoredEnchantments") {
        for tag in stored {
            if let valkyria_nbt::NbtTag::Compound(entry) = tag {
                let raw_id = entry.get("id").and_then(valkyria_nbt::NbtTag::as_i16_lossy).unwrap_or(-1);
                if valkyria_nbt::combat_and_enchants::EnchantmentId::from_id(raw_id).is_some() {
                    return true;
                }
            }
        }
    }
    // Exact vanilla `ItemPotion.getEffects(ItemStack)`: non-empty `CustomPotionEffects` NBT list grants glint
    custom_potion_effects(stack).is_some()
}

/// A nonempty tag list overrides damage-based effects, even when individual tags are malformed.
/// The color pass reads only the ID and amplifier. Tooltips also need the duration.
fn custom_potion_effects(stack: &ItemStack) -> Option<impl Iterator<Item = (u8, i32, &valkyria_nbt::NbtCompound)>> {
    if stack.item_id != 373 {
        return None;
    }
    let tags = stack.nbt.as_ref()?.get_list("CustomPotionEffects").filter(|list| !list.is_empty())?;
    Some(tags.iter().filter_map(|tag| {
        let valkyria_nbt::NbtTag::Compound(c) = tag else { return None };
        let number = |name| c.get_byte(name).map(i32::from).or_else(|| c.get_int(name));
        Some((number("Id")? as u8, number("Amplifier").unwrap_or(0), c))
    }))
}

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
#[inline]
const fn hex_rgb(hex: u32) -> [f32; 4] {
    [((hex >> 16) & 0xFF) as f32 / 255.0, ((hex >> 8) & 0xFF) as f32 / 255.0, (hex & 0xFF) as f32 / 255.0, 1.0]
}

/// The tooltip and durability bar both read the byte tag, even on a stack with arbitrary NBT.
fn unbreakable(stack: &ItemStack) -> bool {
    stack.nbt.as_ref().and_then(|n| n.get_bool("Unbreakable")).unwrap_or(false)
}

fn durability(stack: &ItemStack) -> Option<f32> {
    if unbreakable(stack) { None } else { item_durability_frac(stack.item_id, stack.damage) }
}

/// Catalog entries never show a durability bar and have their own glint rules.
fn slot_with_visual(
    stack: &ItemStack,
    block_atlas: &BlockAtlas,
    item_atlas: &BlockAtlas,
    block_icon_atlas: Option<&BlockIconAtlas>,
    has_glint: bool,
    durability_frac: Option<f32>,
) -> SlotItem {
    let (atlas, uv, color, overlay_uv, overlay_color) =
        resolve_item_visual_uv(stack, block_atlas, item_atlas, block_icon_atlas);
    SlotItem {
        item_id: stack.item_id as u16,
        count: stack.count,
        atlas,
        uv: Some(uv),
        color,
        overlay_uv,
        overlay_color,
        durability_frac,
        has_glint,
        ..SlotItem::default()
    }
}

/// Convert a 1.8.9 `ItemStack` into a UI `SlotItem` with real 3D block / 2-layer item atlas UV,
/// durability bar fraction, enchantment glint, & tooltip.
pub fn to_slot_item(
    stack: &ItemStack,
    block_atlas: &BlockAtlas,
    item_atlas: &BlockAtlas,
    block_icon_atlas: Option<&BlockIconAtlas>,
) -> SlotItem {
    to_slot_item_with_advanced(stack, block_atlas, item_atlas, block_icon_atlas, false)
}

/// Convert a 1.8.9 `ItemStack` into a UI `SlotItem` with optional `F3+H` advanced tooltip lines
/// unified directly into `display_name` and `lore` (no overlapping second tooltip box!).
pub fn to_slot_item_with_advanced(
    stack: &ItemStack,
    block_atlas: &BlockAtlas,
    item_atlas: &BlockAtlas,
    block_icon_atlas: Option<&BlockIconAtlas>,
    advanced: bool,
) -> SlotItem {
    if stack.item_id <= 0 || stack.count == 0 {
        return SlotItem::default();
    }

    let mut slot =
        slot_with_visual(stack, block_atlas, item_atlas, block_icon_atlas, stack_has_glint(stack), durability(stack));
    let mut display_name = format_vanilla_tooltip_title(stack);
    if advanced {
        // Exact vanilla 1.8.9 `ItemStack.java:450-463`:
        // reset style (`§r`) before `" ("` so renamed italic items never italicize `(#0276)`,
        // and append `/{damage}` ONLY when `item_has_subtypes(item_id)` is true!
        let id = stack.item_id.max(0) as u16;
        if item_has_subtypes(stack.item_id) {
            display_name.push_str(&format!("§r (#{id:04}/{})", stack.damage));
        } else {
            display_name.push_str(&format!("§r (#{id:04})"));
        }
    } else if stack.display_name().is_none() && stack.item_id == 358 {
        // Exact vanilla 1.8.9 `ItemStack.java:464-466`: unrenamed Filled Map (`358`) appends ` #<id>`
        display_name.push_str(&format!("§r #{}", stack.damage));
    }

    slot.display_name = display_name;
    slot.lore = build_default_tooltip_lore_ex(stack, advanced);
    slot
}

/// Convert a 1.8.9 `ItemStack` into a HUD `HotbarSlot` (zero tooltip/lore String allocations!).
pub fn to_hotbar_slot(
    stack: &ItemStack,
    block_atlas: &BlockAtlas,
    item_atlas: &BlockAtlas,
    block_icon_atlas: Option<&BlockIconAtlas>,
) -> HotbarSlot {
    if stack.item_id <= 0 || stack.count == 0 {
        return HotbarSlot::default();
    }

    let durability_frac = durability(stack);
    let has_glint = stack_has_glint(stack);
    let (atlas, uv, color, overlay_uv, overlay_color) =
        resolve_item_visual_uv(stack, block_atlas, item_atlas, block_icon_atlas);
    HotbarSlot {
        item_id: stack.item_id.max(0) as u16,
        count: stack.count,
        uv: Some(uv),
        atlas_kind: match atlas {
            ItemIconAtlas::Items => 0,
            ItemIconAtlas::Blocks => 1,
            ItemIconAtlas::BlockIcons => 2,
        },
        color,
        overlay_uv,
        overlay_color,
        durability_frac,
        has_glint,
        pop_anim: 0.0,
    }
}
