//! 1-to-1 port of vanilla Minecraft 1.8.9 extra container GUIs:
//! - **Anvil** (`GuiRepair` + `ContainerRepair`, `176×166`, 39 slots, `GuiTextField` rename, cost & red X)
//! - **Enchanting Table** (`GuiEnchantment` + `ContainerEnchantment`, `176×166`, 38 slots, 3 options, clue tooltip)
//! - **Brewing Stand** (`GuiBrewingStand` + `ContainerBrewingStand`, `176×166`, 40 slots, arrow & 7-step bubbles)
//! - **Dispenser / Dropper** (`GuiDispenser` + `ContainerDispenser`, `176×166`, 45 slots, 3×3 grid)
//! - **Hopper** (`GuiHopper` + `ContainerHopper`, `176×133`, 41 slots, 5-slot row)
//! - **Beacon** (`GuiBeacon` + `ContainerBeacon`, `230×219`, 37 slots, 4 pyramid tiers, primary/secondary powers)
//! - **Villager Trade** (`GuiMerchant` + `ContainerMerchant`, `176×166`, 39 slots, prev/next recipes, locked red X)
//! - **Horse Inventory** (`GuiScreenHorseInventory` + `ContainerHorseInventory`, `176×166`, saddle, armor, optional 3×5 donkey/mule chest)
//! - **Command Block** (`GuiCommandBlock`, command `GuiTextField`, `"O"`/`"X"` output toggle, `"Done"` & `"Cancel"`)
//!
//! Uses only authentic vanilla 1.8.9 `ScreenTexture` bindings (`Anvil`, `EnchantingTable`,
//! `BrewingStand`, `Dispenser`, `Hopper`, `GuiWidgets`, `FontAscii`, `Solid`, plus `ItemAtlas` /
//! `BlockAtlas` when textured [`crate::SlotItem`]s are supplied).

pub use crate::components::slots::{
    ANVIL_SLOT_COUNT, ANVIL_SLOT_POSITIONS, BREWING_SLOT_COUNT, BREWING_SLOT_POSITIONS,
    DISPENSER_SLOT_COUNT, DISPENSER_SLOT_POSITIONS, ENCHANTING_SLOT_COUNT, ENCHANTING_SLOT_POSITIONS,
    HOPPER_HEIGHT, HOPPER_SLOT_COUNT, HOPPER_SLOT_POSITIONS, anvil_origin, anvil_slot_at, brewing_origin,
    brewing_slot_at, dispenser_origin, dispenser_slot_at, enchanting_origin, enchanting_slot_at,
    hopper_origin, hopper_slot_at,
};
#[cfg(test)]
use crate::{
    components::slots::{anvil_slot_pos, brewing_slot_pos, dispenser_slot_pos, enchanting_slot_pos, hopper_slot_pos},
    quad::UiDrawList,
    screens::{
        CONTAINER_WIDTH, INVENTORY_HEIGHT, ITEM_GLINT_MASKED_COLOR as ITEM_GLINT_ALPHA_MASKED_COLOR, ItemIconAtlas,
        OUTSIDE_CONTAINER_SLOT, ScreenDrawBatches, ScreenTexture, SlotItem,
    },
    vanilla_hud::ScaledResolution,
};
use std::borrow::Cow;

use crate::quad::measure_sga_text;
use crate::vanilla_hud::sprite_uv;

// ============================================================================
// Exact Vanilla 1.8.9 Dimensions, Slot Counts, UVs (256×256) & Colors
// ============================================================================

/// Vanilla `GuiRepair` maximum rename length (`30`, `GuiRepair.java:44`).
pub const ANVIL_RENAME_MAX_LEN: usize = 30;
/// Vanilla `GuiRepair` survival "Too Expensive!" threshold (`40`, `GuiRepair.java:65`).
pub const ANVIL_TOO_EXPENSIVE_LEVEL: i32 = 40;

/// Vanilla `GuiEnchantment` clickable option count (`3`).
pub const ENCHANTING_OPTION_COUNT: usize = 3;

/// Vanilla `GuiBrewingStand` total brew duration in ticks (`400`, `GuiBrewingStand.java:36`).
pub const BREWING_TOTAL_TICKS: u16 = 400;

/// Vanilla `GuiBeacon.xSize` (`230`, `GuiBeacon.java:32`).
pub const BEACON_WIDTH: i32 = 230;
/// Vanilla `GuiBeacon.ySize` (`219`, `GuiBeacon.java:33`).
pub const BEACON_HEIGHT: i32 = 219;
/// Vanilla `ContainerBeacon` slot count (`1` payment + `27` main + `9` hotbar = `37`).
pub const BEACON_SLOT_COUNT: usize = 37;
/// Vanilla `GuiBeacon.Button` square size (`22×22`, `GuiBeacon.java:174`).
pub const BEACON_BUTTON_SIZE: i32 = 22;

/// Vanilla `ContainerMerchant` slot count (`3` trade + `27` main + `9` hotbar = `39`).
pub const MERCHANT_SLOT_COUNT: usize = 39;
/// Vanilla `GuiMerchant.MerchantButton` size (`12×19`, `GuiMerchant.java:174`).
pub const MERCHANT_ARROW_WIDTH: i32 = 12;
pub const MERCHANT_ARROW_HEIGHT: i32 = 19;

/// Vanilla `ContainerHorseInventory` slot count without chest (`2` horse + `27` main + `9` hotbar = `38`).
pub const HORSE_BASE_SLOT_COUNT: usize = 38;
/// Vanilla donkey/mule chest grid slot count (`3×5 = 15`).
pub const HORSE_CHEST_SLOT_COUNT: usize = 15;
/// Vanilla `ContainerHorseInventory` slot count with chest (`2` horse + `15` chest + `27` main + `9` hotbar = `53`).
pub const HORSE_CHESTED_SLOT_COUNT: usize = HORSE_BASE_SLOT_COUNT + HORSE_CHEST_SLOT_COUNT;
/// Vanilla `ContainerHorseInventory` saddle slot `(8, 18)` (`ContainerHorseInventory.java:20`).
pub const HORSE_SADDLE_SLOT_POS: (i32, i32) = (8, 18);
/// Vanilla `ContainerHorseInventory` armor slot `(8, 36)` (`ContainerHorseInventory.java:27`).
pub const HORSE_ARMOR_SLOT_POS: (i32, i32) = (8, 36);
/// Vanilla `GuiScreenHorseInventory` entity preview box `(26, 18, 52, 52)` (`GuiScreenHorseInventory.java:58`).
pub const HORSE_PREVIEW_RECT: (i32, i32, i32, i32) = (26, 18, 52, 52);

/// Vanilla `GuiCommandBlock` maximum command string length (`32767`, `GuiCommandBlock.java:44`).
pub use crate::nametags_and_signs::COMMAND_BLOCK_MAX_LEN;

// Exact 1.8.9 potion IDs from `net.minecraft.potion.Potion` used by `TileEntityBeacon.effectsList`.
pub const BEACON_EFFECT_SPEED: u8 = 1;
pub const BEACON_EFFECT_HASTE: u8 = 3;
pub const BEACON_EFFECT_STRENGTH: u8 = 5;
pub const BEACON_EFFECT_JUMP_BOOST: u8 = 8;
pub const BEACON_EFFECT_REGENERATION: u8 = 10;
pub const BEACON_EFFECT_RESISTANCE: u8 = 11;

// Exact 256×256 sprite sheet UVs (`textures/gui/container/*.png`).
/// Standard `176×166` container panel UV `(0, 0, 176, 166)`.
pub const UV_CONTAINER_176X166: [f32; 4] = sprite_uv(0, 0, 176, 166);
/// `hopper.png` `176×133` panel UV `(0, 0, 176, 133)`.
pub const UV_HOPPER_BG: [f32; 4] = sprite_uv(0, 0, 176, 133);
/// `anvil.png` enabled rename bar UV `(0, 166, 110, 16)` (`GuiRepair.java:135`).
pub const UV_ANVIL_INPUT_ENABLED: [f32; 4] = sprite_uv(0, 166, 110, 16);
/// `anvil.png` disabled rename bar UV `(0, 182, 110, 16)` (`GuiRepair.java:135`).
pub const UV_ANVIL_INPUT_DISABLED: [f32; 4] = sprite_uv(0, 182, 110, 16);
/// `anvil.png` red crossed arrow UV `(176, 0, 28, 21)` (`GuiRepair.java:137`).
pub const UV_ANVIL_CROSS: [f32; 4] = sprite_uv(176, 0, 28, 21);
/// `enchanting_table.png` enabled option button UV `(0, 166, 108, 19)` (`GuiEnchantment.java:170`).
pub const UV_ENCHANT_BUTTON_NORMAL: [f32; 4] = sprite_uv(0, 166, 108, 19);
/// `enchanting_table.png` disabled option button UV `(0, 185, 108, 19)` (`GuiEnchantment.java:153,159`).
pub const UV_ENCHANT_BUTTON_DISABLED: [f32; 4] = sprite_uv(0, 185, 108, 19);
/// `enchanting_table.png` hovered option button UV `(0, 204, 108, 19)` (`GuiEnchantment.java:167`).
pub const UV_ENCHANT_BUTTON_HOVERED: [f32; 4] = sprite_uv(0, 204, 108, 19);
/// `brewing_stand.png` full progress arrow UV `(176, 0, 9, 28)` (`GuiBrewingStand.java:38`).
pub const UV_BREWING_ARROW_FULL: [f32; 4] = sprite_uv(176, 0, 9, 28);
/// `brewing_stand.png` full bubble gauge UV `(185, 0, 12, 29)` (`GuiBrewingStand.java:66`).
pub const UV_BREWING_BUBBLES_FULL: [f32; 4] = sprite_uv(185, 0, 12, 29);

// Exact vanilla 1.8.9 colors.
/// Vanilla green XP / enchantment cost color `#80FF20` (`8453920`, `GuiRepair.java:62`, `GuiEnchantment.java:175`).
pub const ANVIL_COST_OK_COLOR: [f32; 4] = [128.0 / 255.0, 1.0, 32.0 / 255.0, 1.0];
/// Vanilla red anvil unaffordable / "Too Expensive!" color `#FF6060` (`16736352`, `GuiRepair.java:67,71`).
pub const ANVIL_COST_ERR_COLOR: [f32; 4] = [1.0, 96.0 / 255.0, 96.0 / 255.0, 1.0];
/// Vanilla enchanting table unaffordable level text `#407F10` (`4226832`, `GuiEnchantment.java:162`).
pub const ENCHANT_LEVEL_DIM_COLOR: [f32; 4] = [64.0 / 255.0, 127.0 / 255.0, 16.0 / 255.0, 1.0];
/// Vanilla enchanting table rune normal color `#685E4A` (`6839882`, `GuiEnchantment.java:157`).
pub const ENCHANT_RUNE_NORMAL_COLOR: [f32; 4] = [104.0 / 255.0, 94.0 / 255.0, 74.0 / 255.0, 1.0];
/// Vanilla enchanting table rune hover color `#FFFF80` (`16777088`, `GuiEnchantment.java:168`).
pub const ENCHANT_RUNE_HOVER_COLOR: [f32; 4] = [1.0, 1.0, 128.0 / 255.0, 1.0];
/// Vanilla enchanting table rune disabled color `#342F25` (`(6839882 & 0xFEFEFE) >> 1`, `GuiEnchantment.java:161`).
pub const ENCHANT_RUNE_DISABLED_COLOR: [f32; 4] = [52.0 / 255.0, 47.0 / 255.0, 37.0 / 255.0, 1.0];

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const BEACON_HEADER_COLOR: [f32; 4] = [224.0 / 255.0, 224.0 / 255.0, 224.0 / 255.0, 1.0];

// Authentic 1.8.9 `EnchantmentNameParts.java:8` word list for deterministic fallback runes.
const ENCHANT_NAME_PARTS: &[&str] = &[
    "the", "elder", "scrolls", "klaatu", "berata", "niktu", "xyzzy", "bless", "curse", "light",
    "darkness", "fire", "air", "earth", "water", "hot", "dry", "cold", "wet", "ignite", "snuff",
    "embiggen", "twist", "shorten", "stretch", "fiddle", "destroy", "imbue", "galvanize",
    "enchant", "free", "limited", "range", "of", "towards", "inside", "sphere", "cube", "self",
    "other", "ball", "mental", "physical", "grow", "shrink", "demon", "elemental", "spirit",
    "animal", "creature", "beast", "humanoid", "undead", "fresh", "stale",
];

mod anvil;
pub use anvil::*;
mod enchanting;
pub use enchanting::*;
mod brewing;
pub use brewing::*;
mod storage;
pub use storage::{build_dispenser_screen, build_hopper_screen};
mod beacon;
pub use beacon::*;
mod merchant;
pub use merchant::*;
mod horse;
pub use horse::*;
mod command_block;
pub use command_block::*;

// ============================================================================
// Shared Internal Layout, Hit-Testing, and Rendering Helpers
// ============================================================================

/// Exact vanilla `GuiContainer.isPointInRegion` (`GuiContainer.java:485-491`).
#[inline]
const fn is_point_in_region(rel_x: i32, rel_y: i32, rx: i32, ry: i32, rw: i32, rh: i32) -> bool {
    crate::screens::is_point_in_region(rx, ry, rw, rh, rel_x, rel_y)
}

/// Exact vanilla `GuiRepair.java:75` shadow color derivation: `(color & 0xFCFCFC) >> 2`.
fn vanilla_anvil_shadow_color(color: [f32; 4]) -> [f32; 4] {
    let r = (((color[0].clamp(0.0, 1.0) * 255.0).round() as u32) & 0xFC) >> 2;
    let g = (((color[1].clamp(0.0, 1.0) * 255.0).round() as u32) & 0xFC) >> 2;
    let b = (((color[2].clamp(0.0, 1.0) * 255.0).round() as u32) & 0xFC) >> 2;
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, color[3]]
}

/// Exact port of `EnchantmentNameParts.generateNewRandomName()` (`EnchantmentNameParts.java:18-31`).
fn generate_enchant_rune_phrase_from_rng(rng: &mut valkyria_core::JavaLcg) -> String {
    let word_count = rng.next_int(2) + 3;
    let mut out = String::new();
    for i in 0..word_count {
        if i > 0 {
            out.push(' ');
        }
        let idx = rng.next_int(ENCHANT_NAME_PARTS.len() as i32) as usize;
        out.push_str(ENCHANT_NAME_PARTS[idx]);
    }
    out
}

/// Sanitizes & translates raw vanilla 1.8.9 container/entity translation keys
/// (e.g. `"container.enchant"` -> `"Enchant"`, `"entity.Villager.name"` -> `"Villager"`)
/// via [`crate::i18n_bridge::tr`] with exact `en_US.lang` fallbacks.
pub fn resolve_container_title<'a>(
    raw: &'a str,
    default_key: &str,
    default_fallback: &'a str,
) -> Cow<'a, str> {
    if raw.is_empty() {
        return crate::i18n_bridge::tr(default_key, default_fallback);
    }
    let known_fallback = match raw {
        "container.enchant" => Some("Enchant"),
        "container.furnace" => Some("Furnace"),
        "container.repair" => Some("Repair & Name"),
        "container.brewing" => Some("Brewing Stand"),
        "container.dispenser" => Some("Dispenser"),
        "container.dropper" => Some("Dropper"),
        "container.hopper" => Some("Item Hopper"),
        "container.beacon" => Some("Beacon"),
        "container.chest" => Some("Chest"),
        "container.chestDouble" => Some("Large Chest"),
        "container.crafting" => Some("Crafting"),
        "container.inventory" => Some("Inventory"),
        "container.enderchest" => Some("Ender Chest"),
        "container.minecart" => Some("Minecart with Chest"),
        "tile.chest.name" => Some("Chest"),
        "tile.chestTrap.name" => Some("Trapped Chest"),
        "tile.enderChest.name" => Some("Ender Chest"),
        "tile.furnace.name" => Some("Furnace"),
        "tile.workbench.name" => Some("Crafting Table"),
        "tile.anvil.name" => Some("Anvil"),
        "tile.enchantmentTable.name" => Some("Enchantment Table"),
        "tile.brewingStand.name" => Some("Brewing Stand"),
        "tile.dispenser.name" => Some("Dispenser"),
        "tile.dropper.name" => Some("Dropper"),
        "tile.hopper.name" => Some("Hopper"),
        "tile.beacon.name" => Some("Beacon"),
        "entity.MinecartChest.name" => Some("Minecart with Chest"),
        "entity.MinecartHopper.name" => Some("Minecart with Hopper"),
        "entity.Villager.name" => Some("Villager"),
        "entity.Villager.farmer" => Some("Farmer"),
        "entity.Villager.fisherman" => Some("Fisherman"),
        "entity.Villager.shepherd" => Some("Shepherd"),
        "entity.Villager.fletcher" => Some("Fletcher"),
        "entity.Villager.librarian" => Some("Librarian"),
        "entity.Villager.cleric" => Some("Cleric"),
        "entity.Villager.armor" => Some("Armorer"),
        "entity.Villager.weapon" => Some("Weapon Smith"),
        "entity.Villager.tool" => Some("Tool Smith"),
        "entity.Villager.butcher" => Some("Butcher"),
        "entity.Villager.leather" => Some("Leatherworker"),
        "entity.horse.name" | "entity.EntityHorse.name" => Some("Horse"),
        "entity.donkey.name" => Some("Donkey"),
        "entity.mule.name" => Some("Mule"),
        "entity.zombiehorse.name" => Some("Zombie Horse"),
        "entity.skeletonhorse.name" => Some("Skeleton Horse"),
        _ => None,
    };
    if let Some(fallback) = known_fallback {
        return crate::i18n_bridge::tr(raw, fallback);
    }
    if raw.starts_with("container.") || raw.starts_with("entity.") || raw.starts_with("tile.") {
        return crate::i18n_bridge::tr(raw, default_fallback);
    }
    Cow::Borrowed(raw)
}

/// Wraps an enchanting table SGA rune string strictly to `line0_max_width` on line 0
/// (`GuiEnchantment.java:146`: `86px`) and `line1_max_width` on line 1 (leaving clearance
/// for the right-aligned green level number), measuring with exact vanilla `ascii_sga.png` widths.
fn wrap_sga_lines(text: &str, line0_max_width: i32, line1_max_width: i32) -> Vec<String> {
    let max_widths = [line0_max_width.max(1) as f32, line1_max_width.max(1) as f32];
    let mut lines = Vec::with_capacity(2);
    let mut current = String::new();

    for word in text.split_whitespace() {
        let line_idx = lines.len();
        if line_idx >= 2 {
            break;
        }
        let max_w = max_widths[line_idx];
        let candidate = if current.is_empty() {
            word.to_string()
        } else {
            format!("{current} {word}")
        };
        if measure_sga_text(1.0, &candidate) <= max_w {
            current = candidate;
            continue;
        }

        if !current.is_empty() {
            lines.push(current);
            current = String::new();
            if lines.len() >= 2 {
                break;
            }
        }

        let next_max_w = max_widths[lines.len()];
        if measure_sga_text(1.0, word) <= next_max_w {
            current.push_str(word);
        } else {
            // Hard-trim overlong single word to fit the active line width cleanly.
            let mut end = 0;
            for (idx, ch) in word.char_indices() {
                let next_end = idx + ch.len_utf8();
                if measure_sga_text(1.0, &word[..next_end]) > next_max_w {
                    break;
                }
                end = next_end;
            }
            if end > 0 {
                current.push_str(&word[..end]);
            }
        }
    }
    if !current.is_empty() && lines.len() < 2 {
        lines.push(current);
    }
    lines
}

#[cfg(test)]
mod tests;
