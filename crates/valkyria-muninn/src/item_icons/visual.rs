//! Resolve atlas layers and apply stack-specific colors without generating tooltip text.

use super::mapping::{dye_damage_tint, resolve_icon_overlay};
use super::{WHITE, hex_rgb, resolve_icon_spec};
use valkyria_assets::{
    BlockAtlas,
    block_icons::{BlockIconAtlas, banner_icon_key},
};
use valkyria_nbt::ItemStack;
use valkyria_ui::ItemIconAtlas;

fn lookup_atlas_uv(
    atlas_kind: ItemIconAtlas,
    tex_name: &str,
    block_atlas: &BlockAtlas,
    item_atlas: &BlockAtlas,
) -> (ItemIconAtlas, [f32; 4]) {
    let (atlas, tile) = match atlas_kind {
        ItemIconAtlas::Blocks | ItemIconAtlas::BlockIcons => (ItemIconAtlas::Blocks, block_atlas.get(tex_name)),
        ItemIconAtlas::Items => {
            if let Some(tile) = item_atlas.get_opt(tex_name) {
                (ItemIconAtlas::Items, tile)
            } else if let Some(tile) = block_atlas.get_opt(tex_name) {
                (ItemIconAtlas::Blocks, tile)
            } else {
                (ItemIconAtlas::Items, item_atlas.get(tex_name))
            }
        }
    };
    (atlas, [tile.u0, tile.v0, tile.u1, tile.v1])
}

#[inline]
pub(super) fn lookup_iso_block_icon(
    block_icon_atlas: Option<&BlockIconAtlas>,
    item_id: i16,
    damage: i16,
) -> Option<[f32; 4]> {
    let ba = block_icon_atlas?;
    if item_id == 397 || item_id == 144 {
        ba.get(144, (damage.max(0) as u16).min(4))
    } else if matches!(item_id, 176 | 177 | 425) {
        let color_meta = (damage.max(0) as u16) & 15;
        ba.get(425, color_meta).or_else(|| ba.get_named(banner_icon_key(color_meta)))
    } else {
        ba.get(item_id.max(0) as u16, damage.max(0) as u16)
    }
}

/// Zero-allocation visual icon UV/tint lookup for 3D held items, dropped items, item frames,
/// and hotbar slots — skips tooltip title/lore/enchantment `Vec<String>` allocations completely!
pub fn resolve_item_visual_uv(
    stack: &ItemStack,
    block_atlas: &BlockAtlas,
    item_atlas: &BlockAtlas,
    block_icon_atlas: Option<&BlockIconAtlas>,
) -> (ItemIconAtlas, [f32; 4], [f32; 4], Option<[f32; 4]>, [f32; 4]) {
    let banner_base = if matches!(stack.item_id, 176 | 177 | 425) {
        stack
            .nbt
            .as_ref()
            .and_then(|n| n.get_compound("BlockEntityTag"))
            .and_then(|b| b.get_int("Base"))
            .map(|b| b as i16)
    } else {
        None
    };
    if let Some(iso_uv) = lookup_iso_block_icon(block_icon_atlas, stack.item_id, banner_base.unwrap_or(stack.damage)) {
        return (ItemIconAtlas::BlockIcons, iso_uv, WHITE, None, WHITE);
    }

    let (atlas_kind, tex_name, default_color) = resolve_icon_spec(stack.item_id, stack.damage);
    let (resolved_atlas, uv) = lookup_atlas_uv(atlas_kind, tex_name, block_atlas, item_atlas);
    let (color, overlay_spec) = resolve_stack_tint_and_overlay(stack, default_color, banner_base);
    let (overlay_uv, overlay_color) = match overlay_spec {
        Some((ov_tex, ov_col)) => {
            let (_, ouv) = lookup_atlas_uv(ItemIconAtlas::Items, ov_tex, block_atlas, item_atlas);
            (Some(ouv), ov_col)
        }
        None => (None, WHITE),
    };
    (resolved_atlas, uv, color, overlay_uv, overlay_color)
}

/// Resolves custom NBT dye/banner/firework tint overrides for a live `ItemStack`.
fn resolve_stack_tint_and_overlay(
    stack: &ItemStack,
    default_color: [f32; 4],
    banner_base: Option<i16>,
) -> ([f32; 4], Option<(&'static str, [f32; 4])>) {
    let mut color = default_color;
    let mut overlay = resolve_icon_overlay(stack.item_id, stack.damage);

    if matches!(stack.item_id, 298..=301)
        && let Some(rgb) = stack.nbt.as_ref().and_then(|n| n.get_compound("display")).and_then(|d| d.get_int("color"))
    {
        color = hex_rgb(rgb as u32);
    }

    // Vanilla `ItemPotion.getColorFromDamage` / `PotionHelper.calcPotionLiquidColor`:
    // override liquid tint from NBT `CustomPotionEffects` when present!
    if let Some(custom) = super::custom_potion_effects(stack) {
        let (mut r_sum, mut g_sum, mut b_sum, mut weight) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for (eff_id, amp, _) in custom {
            let rgb = potion_effect_liquid_color(eff_id);
            let w = (amp.max(0) as u32 + 1) as f32;
            r_sum += (((rgb >> 16) & 0xFF) as f32 / 255.0) * w;
            g_sum += (((rgb >> 8) & 0xFF) as f32 / 255.0) * w;
            b_sum += ((rgb & 0xFF) as f32 / 255.0) * w;
            weight += w;
        }
        if weight > 0.0 {
            color = [r_sum / weight, g_sum / weight, b_sum / weight, 1.0];
        }
    }

    if let Some(base) = banner_base {
        overlay = Some(("banner_overlay", dye_damage_tint(base)));
    }

    if stack.item_id == 402
        && let Some(colors) =
            stack.nbt.as_ref().and_then(|n| n.get_compound("Explosion")).and_then(|e| e.get_int_array("Colors"))
        && !colors.is_empty()
    {
        let (mut r, mut g, mut b) = (0u64, 0u64, 0u64);
        for &c in colors {
            r += ((c as u32) >> 16) as u64 & 0xFF;
            g += ((c as u32) >> 8) as u64 & 0xFF;
            b += (c as u32) as u64 & 0xFF;
        }
        let n = colors.len() as u64;
        let avg = (((r / n) as u32) << 16) | (((g / n) as u32) << 8) | ((b / n) as u32);
        overlay = Some(("fireworks_charge_overlay", hex_rgb(avg)));
    }

    (color, overlay)
}

fn potion_effect_liquid_color(eff_id: u8) -> u32 {
    match eff_id {
        1 => 0x7CAFC6,  // Speed
        2 => 0x5A6C81,  // Slowness
        3 => 0xD9C043,  // Haste
        4 => 0x4A4217,  // Mining Fatigue
        5 => 0x932423,  // Strength
        6 => 0xF82423,  // Instant Health
        7 => 0x430A09,  // Instant Damage
        8 => 0x22FF4C,  // Jump Boost
        9 => 0x551D4A,  // Nausea
        10 => 0xCD5CAB, // Regeneration
        11 => 0x99453A, // Resistance
        12 => 0xE49A3A, // Fire Resistance
        13 => 0x2E5299, // Water Breathing
        14 => 0x7F8392, // Invisibility
        15 => 0x1F1F23, // Blindness
        16 => 0x1F1FA1, // Night Vision
        17 => 0x587653, // Hunger
        18 => 0x484D48, // Weakness
        19 => 0x4E9331, // Poison
        20 => 0x352A27, // Wither
        21 => 0xF87D23, // Health Boost
        22 => 0x2552A5, // Absorption
        23 => 0xF82423, // Saturation
        _ => 0x385DC6,
    }
}
