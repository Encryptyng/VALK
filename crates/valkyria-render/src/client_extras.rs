//! Vanilla Minecraft 1.8.9 client utilities, WorldBorder 3D forcefield mesh,
//! screenshot encoder (F2), Pick-Block (Middle Mouse Button), and debug/UI
//! toggles (`F1`, `F3`, `F3+B`, `F3+G`, `F11`).
//!
//! 1-to-1 parity with the decompiled 1.8.9 client:
//! - `net.minecraft.client.Minecraft.middleClickMouse` &
//!   `net.minecraft.entity.player.InventoryPlayer.setCurrentItem`
//! - `net.minecraft.util.ScreenShotHelper`
//! - `net.minecraft.client.renderer.RenderGlobal.renderWorldBorder`,
//!   `net.minecraft.world.border.WorldBorder`, &
//!   `net.minecraft.world.border.EnumBorderStatus`
//! - `net.minecraft.client.renderer.entity.RenderManager.renderDebugBoundingBox`
//! - `net.minecraft.client.Minecraft` (`F1` / `F3` / `F3+B` / `F3+G` / `F11`)

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

// ============================================================================
// 1. Exact 1.8.9 Pick-Block (Middle Mouse Button)
// ============================================================================

/// Vanilla 1.8.9 gamemode constants.
pub const GAMEMODE_SURVIVAL: u8 = 0;
pub const GAMEMODE_CREATIVE: u8 = 1;
pub const GAMEMODE_ADVENTURE: u8 = 2;
pub const GAMEMODE_SPECTATOR: u8 = 3;

/// Number of hotbar slots (`0..9`) in `InventoryPlayer.mainInventory`.
pub const HOTBAR_SIZE: usize = 9;
/// Total main inventory slots (`0..36`: `0..9` hotbar, `9..36` main bag).
pub const MAIN_INVENTORY_SIZE: usize = 36;

/// Minimal item slot snapshot passed to [`pick_block_action`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct InventoryItem {
    /// Vanilla 1.8.9 numeric item ID (block items `1..=197`, items `256..=2267`).
    pub item_id: i16,
    /// Item metadata / damage value (`0` for items without subtypes).
    pub damage: i16,
    /// Stack size (`0` is treated as empty).
    pub count: u8,
}

impl InventoryItem {
    #[inline]
    pub const fn new(item_id: i16, damage: i16, count: u8) -> Self {
        Self {
            item_id,
            damage,
            count,
        }
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.count == 0 || self.item_id <= 0
    }
}

/// Result of resolving a placed 1.8.9 block state via `Block.getItem` and
/// `Block.getDamageValue`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PickedItem {
    /// Vanilla 1.8.9 item ID returned by `Block.getItem`.
    pub item_id: i16,
    /// Vanilla 1.8.9 item damage/metadata returned by `Block.getDamageValue`.
    pub damage: i16,
    /// Mirrors `Item.getHasSubtypes()` used by `InventoryPlayer.setCurrentItem`.
    pub has_subtypes: bool,
}

impl PickedItem {
    #[inline]
    pub const fn new(item_id: i16, damage: i16, has_subtypes: bool) -> Self {
        Self {
            item_id,
            damage,
            has_subtypes,
        }
    }
}

/// Entity archetype for Creative-mode entity Pick-Block (`Minecraft.middleClickMouse`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PickableEntityKind {
    Painting,
    LeashKnot,
    ItemFrame,
    MinecartRideable,
    MinecartChest,
    MinecartFurnace,
    MinecartTnt,
    MinecartHopper,
    MinecartCommandBlock,
    Boat,
    ArmorStand,
    /// Living mob with a vanilla spawn egg entity ID (e.g. `50` Creeper, `90` Pig).
    MobSpawnEgg(i16),
}

/// Action returned by [`pick_block_action`] for the caller / network layer to execute.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PickBlockOutcome {
    /// Target block cannot be picked (air, liquid, portal, spawner, etc.),
    /// player is in Spectator mode, or Survival player does not carry the item.
    None,
    /// Item is already present in hotbar slot `0..9`; switch held slot (`C09HeldItemChange`).
    SelectHotbar(u8),
    /// Survival/Adventure: item was found in main inventory slot `9..36` and should
    /// be swapped into `target_hotbar` (`0..9`) (prefers first empty hotbar slot,
    /// else current selected hotbar slot).
    SwapFromInventory { inv_slot: u8, target_hotbar: u8 },
    /// Creative mode: set `hotbar_slot` (`0..9`) to `(item_id, damage)` and send
    /// `C10CreativeInventoryAction` for protocol slot `36 + hotbar_slot`.
    CreativeSetSlot {
        hotbar_slot: u8,
        item_id: i16,
        damage: i16,
    },
}

/// Convert a hotbar slot index `0..=8` into the vanilla 1.8.9 `ContainerPlayer`
/// slot index (`36..=44`) sent in `C10PacketCreativeInventoryAction`.
#[inline]
pub const fn creative_protocol_slot(hotbar_slot: u8) -> i16 {
    36 + (hotbar_slot as i16)
}

/// Map a Minecraft 1.8.9 packed block state (`block_id << 4 | meta`) to the
/// exact `(item_id, damage, has_subtypes)` produced by `Minecraft.middleClickMouse`
/// (`Block.getItem` + `Block.getDamageValue` + `Item.getHasSubtypes`).
///
/// Returns `None` for air and blocks whose `Block.getItem` returns `null` or that
/// have no registered `ItemBlock` in 1.8.9 (`flowing_water`, `water`,
/// `flowing_lava`, `lava`, `piston_extension`, `fire`, `mob_spawner`, `portal`,
/// `end_portal`, or out-of-range block IDs).
pub const fn block_state_to_pick_item(block_state: u16) -> Option<PickedItem> {
    let block_id = block_state >> 4;
    let meta = (block_state & 0x0F) as i16;

    match block_id {
        // Air & unpickable blocks (no ItemBlock or getItem() == null)
        0 | 8 | 9 | 10 | 11 | 36 | 51 | 52 | 90 | 119 => None,
        // 122: dragon_egg -> dragon_egg (122:0)
        122 => Some(PickedItem::new(122, 0, false)),

        // 1: stone (BlockStone: 0..=6)
        1 => Some(PickedItem::new(1, if meta <= 6 { meta } else { 0 }, true)),
        // 2: grass -> grass (2:0)
        2 => Some(PickedItem::new(2, 0, false)),
        // 3: dirt (BlockDirt.getDamageValue preserves podzol = 2!)
        3 => Some(PickedItem::new(3, if meta <= 2 { meta } else { 0 }, true)),
        // 5: planks (0..=5)
        5 => Some(PickedItem::new(5, if meta <= 5 { meta } else { 0 }, true)),
        // 6: sapling (bits 0..2 = wood type 0..=5, bit 3 = growth stage)
        6 => {
            let v = meta & 7;
            Some(PickedItem::new(6, if v <= 5 { v } else { 0 }, true))
        }
        // 12: sand (0 = sand, 1 = red sand)
        12 => Some(PickedItem::new(12, meta & 1, true)),
        // 17: log (BlockOldLog: bits 0..1 = variant 0..=3, upper bits = axis)
        17 => Some(PickedItem::new(17, meta & 3, true)),
        // 18: leaves (BlockOldLeaf: bits 0..1 = variant 0..=3)
        18 => Some(PickedItem::new(18, meta & 3, true)),
        // 19: sponge (0 = dry, 1 = wet)
        19 => Some(PickedItem::new(19, meta & 1, true)),
        // 21: lapis_ore (BlockOre.getDamageValue explicitly returns 0, NOT blue dye 4)
        21 => Some(PickedItem::new(21, 0, false)),
        // 24: sandstone (0..=2)
        24 => Some(PickedItem::new(24, if meta <= 2 { meta } else { 0 }, true)),
        // 26: bed -> Items.bed (355:0)
        26 => Some(PickedItem::new(355, 0, false)),
        // 31: tallgrass (0 = shrub, 1 = grass, 2 = fern)
        31 => Some(PickedItem::new(31, if meta <= 2 { meta } else { 0 }, true)),
        // 34: piston_head -> sticky_piston (29) if bit 3 set, else piston (33)
        34 => Some(PickedItem::new(if (meta & 8) != 0 { 29 } else { 33 }, 0, false)),
        // 35: wool (0..=15)
        35 => Some(PickedItem::new(35, meta & 15, true)),
        // 37: yellow_flower (ItemMultiTexture, subtype 0 = dandelion)
        37 => Some(PickedItem::new(37, 0, true)),
        // 38: red_flower (0..=8)
        38 => Some(PickedItem::new(38, if meta <= 8 { meta } else { 0 }, true)),
        // 43: double_stone_slab & 44: stone_slab -> stone_slab (44 : meta & 7)
        43 | 44 => Some(PickedItem::new(44, meta & 7, true)),
        // 55: redstone_wire -> Items.redstone (331:0)
        55 => Some(PickedItem::new(331, 0, false)),
        // 59: wheat -> Items.wheat_seeds (295:0)
        59 => Some(PickedItem::new(295, 0, false)),
        // 60: farmland -> Blocks.dirt (3:0)
        60 => Some(PickedItem::new(3, 0, true)),
        // 61: furnace & 62: lit_furnace -> Blocks.furnace (61:0)
        61 | 62 => Some(PickedItem::new(61, 0, false)),
        // 63: standing_sign & 68: wall_sign -> Items.sign (323:0)
        63 | 68 => Some(PickedItem::new(323, 0, false)),
        // 64: wooden_door (oak_door) -> Items.oak_door (324:0)
        64 => Some(PickedItem::new(324, 0, false)),
        // 71: iron_door -> Items.iron_door (330:0)
        71 => Some(PickedItem::new(330, 0, false)),
        // 73: redstone_ore & 74: lit_redstone_ore -> Blocks.redstone_ore (73:0)
        73 | 74 => Some(PickedItem::new(73, 0, false)),
        // 75: unlit_redstone_torch & 76: redstone_torch -> Blocks.redstone_torch (76:0)
        75 | 76 => Some(PickedItem::new(76, 0, false)),
        // 83: reeds -> Items.reeds (338:0)
        83 => Some(PickedItem::new(338, 0, false)),
        // 92: cake -> Items.cake (354:0)
        92 => Some(PickedItem::new(354, 0, false)),
        // 93: unpowered_repeater & 94: powered_repeater -> Items.repeater (356:0)
        93 | 94 => Some(PickedItem::new(356, 0, false)),
        // 95: stained_glass (0..=15)
        95 => Some(PickedItem::new(95, meta & 15, true)),
        // 97: monster_egg (BlockSilverfish: 0..=5)
        97 => Some(PickedItem::new(97, if meta <= 5 { meta } else { 0 }, true)),
        // 98: stonebrick (0..=3)
        98 => Some(PickedItem::new(98, if meta <= 3 { meta } else { 0 }, true)),
        // 99: brown_mushroom_block -> brown_mushroom (39:0)
        99 => Some(PickedItem::new(39, 0, false)),
        // 100: red_mushroom_block -> red_mushroom (40:0)
        100 => Some(PickedItem::new(40, 0, false)),
        // 104: pumpkin_stem -> Items.pumpkin_seeds (361:0)
        104 => Some(PickedItem::new(361, 0, false)),
        // 105: melon_stem -> Items.melon_seeds (362:0)
        105 => Some(PickedItem::new(362, 0, false)),
        // 115: nether_wart -> Items.nether_wart (372:0)
        115 => Some(PickedItem::new(372, 0, false)),
        // 117: brewing_stand -> Items.brewing_stand (379:0)
        117 => Some(PickedItem::new(379, 0, false)),
        // 118: cauldron -> Items.cauldron (380:0)
        118 => Some(PickedItem::new(380, 0, false)),
        // 123: redstone_lamp & 124: lit_redstone_lamp -> Blocks.redstone_lamp (123:0)
        123 | 124 => Some(PickedItem::new(123, 0, false)),
        // 125: double_wooden_slab & 126: wooden_slab -> wooden_slab (126 : meta & 7)
        125 | 126 => {
            let v = meta & 7;
            Some(PickedItem::new(126, if v <= 5 { v } else { 0 }, true))
        }
        // 127: cocoa -> Items.dye (351 : EnumDyeColor.BROWN.getDyeDamage() == 3)
        127 => Some(PickedItem::new(351, 3, true)),
        // 132: tripwire -> Items.string (287:0)
        132 => Some(PickedItem::new(287, 0, false)),
        // 139: cobblestone_wall (0 = normal, 1 = mossy)
        139 => Some(PickedItem::new(139, meta & 1, true)),
        // 140: flower_pot -> Items.flower_pot (390:0 when empty / no TE)
        140 => Some(PickedItem::new(390, 0, false)),
        // 141: carrots -> Items.carrot (391:0)
        141 => Some(PickedItem::new(391, 0, false)),
        // 142: potatoes -> Items.potato (392:0)
        142 => Some(PickedItem::new(392, 0, false)),
        // 144: skull -> Items.skull (397:0 when no TE)
        144 => Some(PickedItem::new(397, 0, true)),
        // 145: anvil (BlockAnvil: damage is in bits 2..3 -> 0..=2)
        145 => {
            let dmg = (meta >> 2) & 3;
            Some(PickedItem::new(145, if dmg <= 2 { dmg } else { 2 }, true))
        }
        // 149: unpowered_comparator & 150: powered_comparator -> Items.comparator (404:0)
        149 | 150 => Some(PickedItem::new(404, 0, false)),
        // 151: daylight_detector & 178: daylight_detector_inverted -> daylight_detector (151:0)
        151 | 178 => Some(PickedItem::new(151, 0, false)),
        // 155: quartz_block (LINES_X=3 and LINES_Z=4 collapse to LINES_Y=2)
        155 => {
            let dmg = match meta {
                0 => 0,
                1 => 1,
                2 | 3 | 4 => 2,
                _ => 0,
            };
            Some(PickedItem::new(155, dmg, true))
        }
        // 159: stained_hardened_clay (0..=15)
        159 => Some(PickedItem::new(159, meta & 15, true)),
        // 160: stained_glass_pane (0..=15)
        160 => Some(PickedItem::new(160, meta & 15, true)),
        // 161: leaves2 (BlockNewLeaf: meta & 3 -> 0 = acacia, 1 = dark_oak)
        161 => Some(PickedItem::new(161, meta & 1, true)),
        // 162: log2 (BlockNewLog: meta & 3 -> 0 = acacia, 1 = dark_oak)
        162 => Some(PickedItem::new(162, meta & 1, true)),
        // 168: prismarine (0 = rough, 1 = bricks, 2 = dark)
        168 => Some(PickedItem::new(168, if meta <= 2 { meta } else { 0 }, true)),
        // 171: carpet (0..=15)
        171 => Some(PickedItem::new(171, meta & 15, true)),
        // 175: double_plant (lower half bits 0..2 = variant 0..=5)
        175 => {
            let v = meta & 7;
            Some(PickedItem::new(175, if v <= 5 { v } else { 0 }, true))
        }
        // 176: standing_banner & 177: wall_banner -> Items.banner (425:0 when no TE)
        176 | 177 => Some(PickedItem::new(425, 0, true)),
        // 179: red_sandstone (0..=2)
        179 => Some(PickedItem::new(179, if meta <= 2 { meta } else { 0 }, true)),
        // 181: double_stone_slab2 & 182: stone_slab2 -> stone_slab2 (182:0)
        181 | 182 => Some(PickedItem::new(182, 0, true)),
        // 193..=197: spruce/birch/jungle/acacia/dark_oak doors -> items 427..=431
        193 => Some(PickedItem::new(427, 0, false)),
        194 => Some(PickedItem::new(428, 0, false)),
        195 => Some(PickedItem::new(429, 0, false)),
        196 => Some(PickedItem::new(430, 0, false)),
        197 => Some(PickedItem::new(431, 0, false)),

        // All remaining valid 1.8.9 blocks (1..=197) map 1-to-1 to their own ItemBlock with damage 0.
        1..=197 => Some(PickedItem::new(block_id as i16, 0, false)),

        // Out of range for 1.8.9
        _ => None,
    }
}

/// Variant of [`block_state_to_pick_item`] that also inspects the block directly below
/// (`below_state`) when targeting the upper half of a vanilla 1.8.9 double plant
/// (`block_id == 175`, `meta & 8 != 0`), matching `BlockDoublePlant.getDamageValue` / `getVariant`.
#[cfg(test)]
pub(crate) const fn block_state_to_pick_item_with_below(
    block_state: u16,
    below_state: Option<u16>,
) -> Option<PickedItem> {
    let block_id = block_state >> 4;
    let meta = block_state & 0x0F;
    if block_id == 175 && (meta & 8) != 0 {
        if let Some(lower) = below_state
            && (lower >> 4) == 175
        {
            let v = (lower & 7) as i16;
            return Some(PickedItem::new(175, if v <= 5 { v } else { 0 }, true));
        }
    }
    block_state_to_pick_item(block_state)
}

/// Resolve a Creative-mode entity Pick-Block (`Minecraft.middleClickMouse`,
/// entity branch).
///
/// For [`PickableEntityKind::ItemFrame`], pass `frame_displayed_item = Some((id, damage))`
/// if the frame holds an item (vanilla picks the framed item instead of the frame itself).
#[cfg(test)]
pub(crate) const fn pick_entity_item(
    kind: PickableEntityKind,
    frame_displayed_item: Option<(i16, i16)>,
) -> Option<PickedItem> {
    match kind {
        PickableEntityKind::Painting => Some(PickedItem::new(321, 0, false)),
        PickableEntityKind::LeashKnot => Some(PickedItem::new(420, 0, false)),
        PickableEntityKind::ItemFrame => match frame_displayed_item {
            Some((item_id, damage)) if item_id > 0 => Some(PickedItem::new(item_id, damage, true)),
            _ => Some(PickedItem::new(389, 0, false)),
        },
        PickableEntityKind::MinecartRideable => Some(PickedItem::new(328, 0, false)),
        PickableEntityKind::MinecartChest => Some(PickedItem::new(342, 0, false)),
        PickableEntityKind::MinecartFurnace => Some(PickedItem::new(343, 0, false)),
        PickableEntityKind::MinecartTnt => Some(PickedItem::new(407, 0, false)),
        PickableEntityKind::MinecartHopper => Some(PickedItem::new(408, 0, false)),
        PickableEntityKind::MinecartCommandBlock => Some(PickedItem::new(422, 0, false)),
        PickableEntityKind::Boat => Some(PickedItem::new(333, 0, false)),
        PickableEntityKind::ArmorStand => Some(PickedItem::new(416, 0, false)),
        PickableEntityKind::MobSpawnEgg(entity_id) => {
            if entity_id > 0 {
                Some(PickedItem::new(383, entity_id, true))
            } else {
                None
            }
        }
    }
}

/// Returns `true` if `slot` matches `picked` under vanilla 1.8.9
/// `InventoryPlayer.setCurrentItem` rules (`has_subtypes` checks both ID and damage).
#[inline]
fn slot_matches_picked(slot: Option<InventoryItem>, picked: PickedItem) -> bool {
    let Some(item) = slot else {
        return false;
    };
    if item.is_empty() || item.item_id != picked.item_id {
        return false;
    }
    if picked.has_subtypes {
        item.damage == picked.damage
    } else {
        true
    }
}

/// Find the first empty hotbar slot in `0..9`, matching `InventoryPlayer.getFirstEmptyStack()`.
#[inline]
fn first_empty_hotbar_slot(slots: &[Option<InventoryItem>]) -> Option<u8> {
    let hotbar_len = slots.len().min(HOTBAR_SIZE);
    for (idx, slot) in slots[..hotbar_len].iter().enumerate() {
        if slot.is_none_or(InventoryItem::is_empty) {
            return Some(idx as u8);
        }
    }
    if hotbar_len < HOTBAR_SIZE {
        return Some(hotbar_len as u8);
    }
    None
}

/// Compute the exact vanilla 1.8.9 Middle-Mouse-Button Pick-Block action.
///
/// - `targeted_block_state`: packed 1.8.9 block state (`block_id << 4 | meta`).
/// - `gamemode`: `0` = Survival, `1` = Creative, `2` = Adventure, `3` = Spectator.
/// - `hotbar_and_inv_slots`: player main inventory (`0..9` = hotbar, `9..36` = main bag).
/// - `selected_hotbar`: currently selected hotbar index (`0..=8`).
pub fn pick_block_action(
    targeted_block_state: u16,
    gamemode: u8,
    hotbar_and_inv_slots: &[Option<InventoryItem>],
    selected_hotbar: u8,
) -> PickBlockOutcome {
    if gamemode == GAMEMODE_SPECTATOR {
        return PickBlockOutcome::None;
    }

    let Some(picked) = block_state_to_pick_item(targeted_block_state) else {
        return PickBlockOutcome::None;
    };

    let selected = selected_hotbar.min((HOTBAR_SIZE - 1) as u8);
    let hotbar_len = hotbar_and_inv_slots.len().min(HOTBAR_SIZE);

    // 1. If already in hotbar 0..9 -> select that hotbar slot directly (Survival & Creative).
    for (slot_idx, &slot) in hotbar_and_inv_slots[..hotbar_len].iter().enumerate() {
        if slot_matches_picked(slot, picked) {
            return PickBlockOutcome::SelectHotbar(slot_idx as u8);
        }
    }

    let empty_hotbar = first_empty_hotbar_slot(hotbar_and_inv_slots);

    // 2. Creative mode: pick first empty hotbar slot (or current slot) and set via C10.
    if gamemode == GAMEMODE_CREATIVE {
        let hotbar_slot = empty_hotbar.unwrap_or(selected);
        return PickBlockOutcome::CreativeSetSlot {
            hotbar_slot,
            item_id: picked.item_id,
            damage: picked.damage,
        };
    }

    // 3. Survival / Adventure: search main inventory 9..36 and swap into hotbar.
    let inv_end = hotbar_and_inv_slots.len().min(MAIN_INVENTORY_SIZE);
    if inv_end > HOTBAR_SIZE {
        for (offset, &slot) in hotbar_and_inv_slots[HOTBAR_SIZE..inv_end]
            .iter()
            .enumerate()
        {
            if slot_matches_picked(slot, picked) {
                let inv_slot = (HOTBAR_SIZE + offset) as u8;
                let target_hotbar = empty_hotbar.unwrap_or(selected);
                return PickBlockOutcome::SwapFromInventory {
                    inv_slot,
                    target_hotbar,
                };
            }
        }
    }

    PickBlockOutcome::None
}

// ============================================================================
// 2. Exact 1.8.9 Screenshot Saver (`ScreenShotHelper.java`)
// ============================================================================

/// Wall-clock calendar timestamp formatted as vanilla 1.8.9 `YYYY-MM-DD_HH.MM.SS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScreenshotDateTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl ScreenshotDateTime {
    #[inline]
    pub const fn new(year: i32, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Self {
        Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        }
    }

    /// Convert a signed Unix timestamp (seconds since `1970-01-01 00:00:00 UTC`)
    /// into a proleptic Gregorian calendar date & time using Howard Hinnant's
    /// exact civil-from-days algorithm.
    pub const fn from_unix_timestamp(unix_secs: i64) -> Self {
        let days = unix_secs.div_euclid(86_400);
        let secs_of_day = unix_secs.rem_euclid(86_400) as u32;

        let hour = (secs_of_day / 3600) as u8;
        let minute = ((secs_of_day % 3600) / 60) as u8;
        let second = (secs_of_day % 60) as u8;

        // Shift epoch from 1970-01-01 to 0000-03-01.
        let z = days + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = (z - era * 146_097) as u64; // [0, 146096]
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
        let y = (yoe as i64) + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
        let mp = (5 * doy + 2) / 153; // [0, 11]
        let d = (doy - (153 * mp + 2) / 5 + 1) as u8; // [1, 31]
        let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8; // [1, 12]
        let year = (y + if m <= 2 { 1 } else { 0 }) as i32;

        Self {
            year,
            month: m,
            day: d,
            hour,
            minute,
            second,
        }
    }

    /// Current UTC wall-clock date/time from [`SystemTime::now`].
    pub fn now_utc() -> Self {
        let secs = match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(d) => d.as_secs() as i64,
            Err(e) => -(e.duration().as_secs() as i64),
        };
        Self::from_unix_timestamp(secs)
    }

    /// Vanilla 1.8.9 `SimpleDateFormat("yyyy-MM-dd_HH.mm.ss")` stem.
    pub fn format_vanilla_stem(self) -> String {
        format!(
            "{:04}-{:02}-{:02}_{:02}.{:02}.{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// Errors returned by [`encode_rgba_png`] and [`save_screenshot_png`].
#[derive(Debug)]
pub enum ScreenshotError {
    /// Width or height was zero, or exceeded PNG/buffer limits.
    InvalidDimensions { width: u32, height: u32 },
    /// Provided RGBA buffer length did not equal `width * height * 4`.
    BufferSizeMismatch { expected: usize, actual: usize },
    /// Underlying filesystem error creating `screenshots/` or writing the PNG.
    Io(io::Error),
}

impl fmt::Display for ScreenshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions { width, height } => {
                write!(f, "invalid screenshot dimensions: {width}x{height}")
            }
            Self::BufferSizeMismatch { expected, actual } => {
                write!(
                    f,
                    "RGBA buffer size mismatch: expected {expected} bytes, got {actual}"
                )
            }
            Self::Io(err) => write!(f, "screenshot I/O error: {err}"),
        }
    }
}

impl std::error::Error for ScreenshotError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(err) => Some(err),
            _ => None,
        }
    }
}

impl From<io::Error> for ScreenshotError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

/// Successful screenshot save metadata matching `ScreenShotHelper.saveScreenshot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenshotResult {
    /// Full filesystem path of the saved PNG file.
    pub path: PathBuf,
    /// Bare filename (e.g. `2026-12-06_17.32.45.png` or `2026-12-06_17.32.45_2.png`).
    pub filename: String,
    /// Exact vanilla `screenshot.success` chat message (`"Saved screenshot as <filename>"`).
    pub chat_message: String,
}

/// Generate the next non-colliding vanilla 1.8.9 screenshot path inside `screenshots_dir`
/// for an explicit [`ScreenshotDateTime`].
///
/// Mirrors `ScreenShotHelper.getTimestampedPNGFileForDirectory`:
/// tries `<YYYY-MM-DD_HH.MM.SS>.png`, then `_2.png`, `_3.png`, ... until unused.
pub fn vanilla_screenshot_filename_for_datetime(
    screenshots_dir: &Path,
    dt: ScreenshotDateTime,
) -> PathBuf {
    let stem = dt.format_vanilla_stem();
    let mut counter: u32 = 1;
    loop {
        let name = if counter == 1 {
            format!("{stem}.png")
        } else {
            format!("{stem}_{counter}.png")
        };
        let candidate = screenshots_dir.join(&name);
        if !candidate.exists() {
            return candidate;
        }
        counter = counter.saturating_add(1);
    }
}

/// Generate the next non-colliding vanilla 1.8.9 screenshot path (`YYYY-MM-DD_HH.MM.SS.png`,
/// with `_2`, `_3`, ... collision suffix) inside `screenshots_dir` using the current time.
pub fn vanilla_screenshot_filename(screenshots_dir: &Path) -> PathBuf {
    vanilla_screenshot_filename_for_datetime(screenshots_dir, ScreenshotDateTime::now_utc())
}

/// Flip a top-down/bottom-up RGBA framebuffer vertically (useful if readback comes
/// from an OpenGL bottom-left origin instead of wgpu's top-left origin).
#[cfg(test)]
pub(crate) fn flip_rgba_vertical(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, ScreenshotError> {
    if width == 0 || height == 0 {
        return Err(ScreenshotError::InvalidDimensions { width, height });
    }
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or(ScreenshotError::InvalidDimensions { width, height })?;
    let expected = row_bytes
        .checked_mul(height as usize)
        .ok_or(ScreenshotError::InvalidDimensions { width, height })?;
    if rgba.len() != expected {
        return Err(ScreenshotError::BufferSizeMismatch {
            expected,
            actual: rgba.len(),
        });
    }
    let mut out = vec![0u8; expected];
    let h = height as usize;
    for y in 0..h {
        let src = (h - 1 - y) * row_bytes;
        let dst = y * row_bytes;
        out[dst..dst + row_bytes].copy_from_slice(&rgba[src..src + row_bytes]);
    }
    Ok(out)
}

/// Compute standard IEEE 802.3 CRC-32 (polynomial `0xEDB88320`, reflected) for PNG chunks.
fn png_crc32(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in chunk_type.iter().chain(data.iter()) {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

/// Append a length-prefixed, CRC-32-protected PNG chunk to `out`.
fn push_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let crc = png_crc32(chunk_type, data);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Zero-dependency RFC 1950 / ISO 15948 compliant 8-bit RGBA PNG encoder.
///
/// Uses valid zlib-framed uncompressed DEFLATE stored blocks (`BTYPE = 00`) with
/// per-row filter byte `0` (None), Adler-32 checksum, and IEEE 802.3 CRC-32 on
/// every chunk (`IHDR`, `IDAT`, `IEND`). Readable by every standard PNG decoder.
pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, ScreenshotError> {
    if width == 0 || height == 0 {
        return Err(ScreenshotError::InvalidDimensions { width, height });
    }
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or(ScreenshotError::InvalidDimensions { width, height })?;
    let expected = row_bytes
        .checked_mul(height as usize)
        .ok_or(ScreenshotError::InvalidDimensions { width, height })?;
    if rgba.len() != expected {
        return Err(ScreenshotError::BufferSizeMismatch {
            expected,
            actual: rgba.len(),
        });
    }

    // Build raw filtered scanlines: [filter=0, R, G, B, A, ...] * height
    let scanline_stride = row_bytes + 1;
    let raw_len = scanline_stride
        .checked_mul(height as usize)
        .ok_or(ScreenshotError::InvalidDimensions { width, height })?;
    let mut raw = Vec::with_capacity(raw_len);
    for y in 0..(height as usize) {
        raw.push(0u8); // Filter type 0 (None)
        let start = y * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }

    // Compute Adler-32 checksum over raw uncompressed scanline data (RFC 1950).
    const ADLER_MOD: u32 = 65_521;
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for chunk in raw.chunks(5552) {
        for &b in chunk {
            s1 += u32::from(b);
            s2 += s1;
        }
        s1 %= ADLER_MOD;
        s2 %= ADLER_MOD;
    }
    let adler32 = (s2 << 16) | s1;

    // Wrap raw scanlines in a zlib stream using uncompressed DEFLATE stored blocks.
    const MAX_STORED_BLOCK: usize = 65_535;
    let num_blocks = raw.len().div_ceil(MAX_STORED_BLOCK).max(1);
    let mut zlib = Vec::with_capacity(2 + raw.len() + num_blocks * 5 + 4);
    zlib.push(0x78); // CMF: DEFLATE (8), 32 KiB window (7)
    zlib.push(0x01); // FLG: FCHECK makes (0x7801 % 31 == 0), no dict, fastest level

    let mut offset = 0;
    while offset < raw.len() {
        let len = (raw.len() - offset).min(MAX_STORED_BLOCK);
        let is_last = offset + len == raw.len();
        zlib.push(if is_last { 0x01 } else { 0x00 }); // BFINAL | BTYPE=00
        let len16 = len as u16;
        let nlen16 = !len16;
        zlib.extend_from_slice(&len16.to_le_bytes());
        zlib.extend_from_slice(&nlen16.to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + len]);
        offset += len;
    }
    zlib.extend_from_slice(&adler32.to_be_bytes());

    // Assemble final PNG byte stream.
    let mut png = Vec::with_capacity(8 + 25 + 12 + zlib.len() + 12);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]); // PNG signature

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // Bit depth: 8 bits/channel
    ihdr[9] = 6; // Color type: 6 = Truecolour with alpha (RGBA)
    ihdr[10] = 0; // Compression method: DEFLATE
    ihdr[11] = 0; // Filter method: adaptive
    ihdr[12] = 0; // Interlace method: none
    push_png_chunk(&mut png, b"IHDR", &ihdr);
    push_png_chunk(&mut png, b"IDAT", &zlib);
    push_png_chunk(&mut png, b"IEND", &[]);

    Ok(png)
}

/// Both GPU paths publish the actual filename or failure to the requesting session.
/// Resolve automatic names here so queued shots in the same second cannot reuse a path.
pub(crate) fn write_frame_screenshot(
    frame: &crate::FrameExtras,
    width: u32,
    height: u32,
    rgba: &[u8],
) {
    let result = if let Some(target) = &frame.screenshot_path {
        encode_rgba_png(width, height, rgba).and_then(|png| {
            valkyria_core::storage::atomic_write(target, &png)?;
            Ok(target.clone())
        })
    } else {
        save_screenshot_png(&valkyria_core::game_paths::paths().root, width, height, rgba)
            .map(|saved| saved.path)
    };
    match &result {
        Ok(path) => log::info!("Captured screenshot: {:?}", path),
        Err(error) => log::warn!("Screenshot save failed: {error}"),
    }
    if let Some(reply) = &frame.screenshot_reply {
        let _ = reply.send(result.map_err(|error| error.to_string()));
    }
}

/// Save an RGBA framebuffer screenshot into `<game_dir>/screenshots/<timestamp>.png`
/// using an explicit [`ScreenshotDateTime`] and return the exact vanilla chat message
/// (`"Saved screenshot as <filename>"`).
pub fn save_screenshot_png_with_datetime(
    game_dir: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
    dt: ScreenshotDateTime,
) -> Result<ScreenshotResult, ScreenshotError> {
    let png_bytes = encode_rgba_png(width, height, rgba)?;
    let screenshots_dir = game_dir.join("screenshots");
    fs::create_dir_all(&screenshots_dir)?;

    let path = vanilla_screenshot_filename_for_datetime(&screenshots_dir, dt);
    fs::write(&path, &png_bytes)?;

    let filename = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| format!("{}.png", dt.format_vanilla_stem()));
    let chat_message = format!("Saved screenshot as {filename}");

    Ok(ScreenshotResult {
        path,
        filename,
        chat_message,
    })
}

/// Save an RGBA framebuffer screenshot into `<game_dir>/screenshots/YYYY-MM-DD_HH.MM.SS.png`
/// (with `_2`, `_3` collision suffixes) and return `"Saved screenshot as <filename>"`.
///
/// Mirrors `net.minecraft.util.ScreenShotHelper.saveScreenshot`.
pub fn save_screenshot_png(
    game_dir: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<ScreenshotResult, ScreenshotError> {
    save_screenshot_png_with_datetime(game_dir, width, height, rgba, ScreenshotDateTime::now_utc())
}

// ============================================================================
// 3. 1-to-1 WorldBorder 3D Forcefield Mesh (`RenderGlobal.renderWorldBorder`)
// ============================================================================

/// Vanilla 1.8.9 forcefield diagonal-stripe texture path inside `1.8.9.jar`.
pub const FORCEFIELD_TEXTURE_PATH: &str = "assets/minecraft/textures/misc/forcefield.png";

/// Default vanilla 1.8.9 maximum world radius (`WorldBorder.worldSize = 29999984`).
pub const DEFAULT_WORLD_BORDER_WORLD_SIZE: f64 = 29_999_984.0;

/// Vanilla 1.8.9 `EnumBorderStatus` packed 24-bit RGB colors.
pub const WORLD_BORDER_COLOR_STATIONARY: u32 = 0x20_A0_FF; // 2138367 (cyan)
pub const WORLD_BORDER_COLOR_GROWING: u32 = 0x40_FF_80; // 4259712 (green)
pub const WORLD_BORDER_COLOR_SHRINKING: u32 = 0xFF_30_30; // 16724016 (red)

/// Vanilla 1.8.9 `WorldBorder` animation period in milliseconds (`Minecraft.getSystemTime() % 3000L`).
pub const WORLD_BORDER_SCROLL_PERIOD_MS: u64 = 3000;

/// Vanilla 1.8.9 `net.minecraft.world.border.EnumBorderStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WorldBorderStatus {
    #[default]
    Stationary,
    Growing,
    Shrinking,
}

impl WorldBorderStatus {
    /// Exact 24-bit RGB color returned by `EnumBorderStatus.getID()`.
    #[inline]
    pub const fn color_hex(self) -> u32 {
        match self {
            Self::Stationary => WORLD_BORDER_COLOR_STATIONARY,
            Self::Growing => WORLD_BORDER_COLOR_GROWING,
            Self::Shrinking => WORLD_BORDER_COLOR_SHRINKING,
        }
    }

    /// Normalized `[r, g, b]` color matching `RenderGlobal.renderWorldBorder`.
    #[inline]
    pub const fn color_rgb(self) -> [f32; 3] {
        let hex = self.color_hex();
        [
            ((hex >> 16) & 0xFF) as f32 / 255.0,
            ((hex >> 8) & 0xFF) as f32 / 255.0,
            (hex & 0xFF) as f32 / 255.0,
        ]
    }
}

/// World-border parameters matching `net.minecraft.world.border.WorldBorder`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldBorderParams {
    pub center_x: f64,
    pub center_z: f64,
    /// Half-width (`diameter / 2.0`).
    pub radius: f64,
    /// Hard world boundary clamp (`29_999_984.0` in vanilla 1.8.9).
    pub world_size: f64,
    /// Stationary (cyan), Growing (green), or Shrinking (red).
    pub status: WorldBorderStatus,
}

impl Default for WorldBorderParams {
    fn default() -> Self {
        Self {
            center_x: 0.0,
            center_z: 0.0,
            radius: 3.0e7,
            world_size: DEFAULT_WORLD_BORDER_WORLD_SIZE,
            status: WorldBorderStatus::Stationary,
        }
    }
}

impl WorldBorderParams {
    #[inline]
    pub const fn new(
        center_x: f64,
        center_z: f64,
        radius: f64,
        status: WorldBorderStatus,
    ) -> Self {
        Self {
            center_x,
            center_z,
            radius,
            world_size: DEFAULT_WORLD_BORDER_WORLD_SIZE,
            status,
        }
    }

    #[inline]
    pub fn min_x(&self) -> f64 {
        (self.center_x - self.radius).max(-self.world_size)
    }

    #[inline]
    pub fn max_x(&self) -> f64 {
        (self.center_x + self.radius).min(self.world_size)
    }

    #[inline]
    pub fn min_z(&self) -> f64 {
        (self.center_z - self.radius).max(-self.world_size)
    }

    #[inline]
    pub fn max_z(&self) -> f64 {
        (self.center_z + self.radius).min(self.world_size)
    }

    /// Exact `WorldBorder.getClosestDistance(double x, double z)`.
    #[inline]
    pub fn closest_distance(&self, x: f64, z: f64) -> f64 {
        let d_min_z = z - self.min_z();
        let d_max_z = self.max_z() - z;
        let d_min_x = x - self.min_x();
        let d_max_x = self.max_x() - x;
        d_min_x.min(d_max_x).min(d_min_z).min(d_max_z)
    }
}

/// World-space textured translucent vertex for the WorldBorder forcefield.
///
/// Identical `#[repr(C)]` memory layout to `ParticleVertex` / `sky_tex.wgsl`
/// (`pos: [f32; 3]`, `uv: [f32; 2]`, `color: [f32; 4]`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct WorldBorderVertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
}

/// Output geometry produced by [`build_world_border_mesh`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WorldBorderMesh {
    pub vertices: Vec<WorldBorderVertex>,
    pub indices: Vec<u32>,
    /// Computed vanilla opacity `(1.0 - closest_dist / render_dist)^4` clamped to `[0, 1]`.
    pub alpha: f32,
}

impl WorldBorderMesh {
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }
}

/// Emit a single 4-vertex / 6-index translucent quad into `mesh`.
#[inline]
fn push_border_quad(
    mesh: &mut WorldBorderMesh,
    p0: [f32; 3],
    uv0: [f32; 2],
    p1: [f32; 3],
    uv1: [f32; 2],
    p2: [f32; 3],
    uv2: [f32; 2],
    p3: [f32; 3],
    uv3: [f32; 2],
    color: [f32; 4],
) {
    let base = mesh.vertices.len() as u32;
    mesh.vertices.push(WorldBorderVertex {
        pos: p0,
        uv: uv0,
        color,
    });
    mesh.vertices.push(WorldBorderVertex {
        pos: p1,
        uv: uv1,
        color,
    });
    mesh.vertices.push(WorldBorderVertex {
        pos: p2,
        uv: uv2,
        color,
    });
    mesh.vertices.push(WorldBorderVertex {
        pos: p3,
        uv: uv3,
        color,
    });
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Build the 1-to-1 vanilla 1.8.9 WorldBorder 3D forcefield mesh (`RenderGlobal.renderWorldBorder`).
///
/// - `border`: WorldBorder center, radius, world size clamp, and status color.
/// - `cam_pos`: Interpolated camera/viewer position `[x, y, z]` in world space.
/// - `render_distance_chunks`: Client chunk render distance (converted to `chunks * 16.0` blocks).
/// - `system_time_ms`: Monotonic clock in milliseconds for the 3000 ms diagonal UV scroll.
pub fn build_world_border_mesh(
    border: &WorldBorderParams,
    cam_pos: [f64; 3],
    render_distance_chunks: u32,
    system_time_ms: u64,
) -> WorldBorderMesh {
    let rd = (render_distance_chunks as f64) * 16.0;
    if rd <= 0.0 || border.radius <= 0.0 {
        return WorldBorderMesh::default();
    }

    let min_x = border.min_x();
    let max_x = border.max_x();
    let min_z = border.min_z();
    let max_z = border.max_z();

    let cam_x = cam_pos[0];
    let cam_z = cam_pos[2];

    // Exact early-out from RenderGlobal.renderWorldBorder line 1525:
    // render only if within `rd` blocks of at least one of the 4 walls.
    if cam_x < max_x - rd && cam_x > min_x + rd && cam_z < max_z - rd && cam_z > min_z + rd {
        return WorldBorderMesh::default();
    }

    // Exact alpha ramp: pow(clamp(1.0 - closestDistance / rd, 0.0, 1.0), 4.0)
    let closest = border.closest_distance(cam_x, cam_z);
    let linear = (1.0 - closest / rd).clamp(0.0, 1.0);
    let alpha = linear.powi(4) as f32;
    if alpha <= 1e-4 {
        return WorldBorderMesh::default();
    }

    let [r, g, b] = border.status.color_rgb();
    let color = [r, g, b, alpha];

    // Exact diagonal UV scroll: (Minecraft.getSystemTime() % 3000L) / 3000.0F
    let scroll = (system_time_ms % WORLD_BORDER_SCROLL_PERIOD_MS) as f32
        / (WORLD_BORDER_SCROLL_PERIOD_MS as f32);
    let v_top = scroll;
    let v_bottom = scroll + 128.0;

    // Each visible border wall is a single planar quad using hardware `AddressMode::Repeat`
    // on `forcefield.png` (exact UV span `(span * 0.5)` and `v_bottom = scroll + 128.0` ->
    // 100% pixel-identical to vanilla's 1-block Tessellator strips with at most 4 quads / 16 verts!).
    let mut mesh = WorldBorderMesh {
        vertices: Vec::with_capacity(16),
        indices: Vec::with_capacity(24),
        alpha,
    };

    // East (+X) and West (-X) walls spanning Z in [max(floor(cam_z - rd), min_z), min(ceil(cam_z + rd), max_z)]
    let z_start = (cam_z - rd).floor().max(min_z);
    let z_end = (cam_z + rd).ceil().min(max_z);

    if z_start < z_end {
        let z0 = z_start as f32;
        let z1 = z_end as f32;
        let u0 = scroll;
        let u1 = scroll + ((z_end - z_start) as f32) * 0.5;

        if cam_x > max_x - rd {
            let wall_x = max_x as f32;
            push_border_quad(
                &mut mesh,
                [wall_x, 256.0, z0],
                [u0, v_top],
                [wall_x, 256.0, z1],
                [u1, v_top],
                [wall_x, 0.0, z1],
                [u1, v_bottom],
                [wall_x, 0.0, z0],
                [u0, v_bottom],
                color,
            );
        }

        if cam_x < min_x + rd {
            let wall_x = min_x as f32;
            push_border_quad(
                &mut mesh,
                [wall_x, 256.0, z0],
                [u0, v_top],
                [wall_x, 256.0, z1],
                [u1, v_top],
                [wall_x, 0.0, z1],
                [u1, v_bottom],
                [wall_x, 0.0, z0],
                [u0, v_bottom],
                color,
            );
        }
    }

    // South (+Z) and North (-Z) walls spanning X in [max(floor(cam_x - rd), min_x), min(ceil(cam_x + rd), max_x)]
    let x_start = (cam_x - rd).floor().max(min_x);
    let x_end = (cam_x + rd).ceil().min(max_x);

    if x_start < x_end {
        let x0 = x_start as f32;
        let x1 = x_end as f32;
        let u0 = scroll;
        let u1 = scroll + ((x_end - x_start) as f32) * 0.5;

        if cam_z > max_z - rd {
            let wall_z = max_z as f32;
            push_border_quad(
                &mut mesh,
                [x0, 256.0, wall_z],
                [u0, v_top],
                [x1, 256.0, wall_z],
                [u1, v_top],
                [x1, 0.0, wall_z],
                [u1, v_bottom],
                [x0, 0.0, wall_z],
                [u0, v_bottom],
                color,
            );
        }

        if cam_z < min_z + rd {
            let wall_z = min_z as f32;
            push_border_quad(
                &mut mesh,
                [x0, 256.0, wall_z],
                [u0, v_top],
                [x1, 256.0, wall_z],
                [u1, v_top],
                [x1, 0.0, wall_z],
                [u1, v_bottom],
                [x0, 0.0, wall_z],
                [u0, v_bottom],
                color,
            );
        }
    }

    mesh
}

// ============================================================================
// 4. Vanilla Client Toggles (`F1`, `F3`, `F3+B`, `F3+G`, `F11`) & Debug Lines
// ============================================================================

/// State tracker for vanilla client UI & debug toggles (`F1`, `F3`, `F3+B`, `F3+G`, `F11`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClientUiToggles {
    /// `F1`: hides the HUD, crosshair, hand, and debug text (`GameSettings.hideGUI`).
    pub hide_gui: bool,
    /// `F3`: displays the 1.8.9 debug overlay (`GameSettings.showDebugInfo`).
    pub debug_screen: bool,
    /// `F3+B`: renders entity bounding boxes, red eye-height rings, and blue look rays
    /// (`RenderManager.debugBoundingBox`).
    pub show_entity_hitboxes: bool,
    /// `F3+G`: renders 16x16x16 chunk & subchunk border wireframes.
    pub show_chunk_borders: bool,
    /// `F11`: borderless/exclusive fullscreen window toggle (`Minecraft.fullscreen`).
    pub fullscreen: bool,
    /// Internal tracker for whether an `F3+<key>` chord was triggered while `F3` was held.
    f3_held: bool,
    f3_chord_used: bool,
}

impl ClientUiToggles {
    #[inline]
    pub const fn new() -> Self {
        Self {
            hide_gui: false,
            debug_screen: false,
            show_entity_hitboxes: false,
            show_chunk_borders: false,
            fullscreen: false,
            f3_held: false,
            f3_chord_used: false,
        }
    }

    /// `F1` toggle (`GameSettings.hideGUI = !hideGUI`).
    #[inline]
    pub fn toggle_hide_gui(&mut self) -> bool {
        self.hide_gui = !self.hide_gui;
        self.hide_gui
    }

    /// Direct `F3` toggle (`GameSettings.showDebugInfo = !showDebugInfo`).
    #[inline]
    pub fn toggle_debug_screen(&mut self) -> bool {
        self.debug_screen = !self.debug_screen;
        self.debug_screen
    }

    /// `F3+B` toggle (`RenderManager.setDebugBoundingBox`).
    #[inline]
    pub fn toggle_entity_hitboxes(&mut self) -> bool {
        self.show_entity_hitboxes = !self.show_entity_hitboxes;
        self.show_entity_hitboxes
    }

    /// `F3+G` toggle (chunk borders).
    #[inline]
    pub fn toggle_chunk_borders(&mut self) -> bool {
        self.show_chunk_borders = !self.show_chunk_borders;
        self.show_chunk_borders
    }

    /// `F11` toggle (`Minecraft.toggleFullscreen`).
    #[inline]
    pub fn toggle_fullscreen(&mut self) -> bool {
        self.fullscreen = !self.fullscreen;
        self.fullscreen
    }

    /// Record `F3` press for chorded shortcuts (`F3+B`, `F3+G`).
    #[inline]
    pub fn on_f3_down(&mut self) {
        if !self.f3_held {
            self.f3_held = true;
            self.f3_chord_used = false;
        }
    }

    /// Record `F3` release: toggles `debug_screen` only if no `F3+<key>` chord fired.
    #[inline]
    pub fn on_f3_up(&mut self) -> bool {
        let toggled_debug = self.f3_held && !self.f3_chord_used;
        self.f3_held = false;
        self.f3_chord_used = false;
        if toggled_debug {
            self.debug_screen = !self.debug_screen;
        }
        toggled_debug
    }

    /// Handle `B` key press; toggles `show_entity_hitboxes` iff `F3` is currently held.
    #[inline]
    pub fn on_key_b_pressed(&mut self) -> bool {
        if self.f3_held {
            self.f3_chord_used = true;
            self.show_entity_hitboxes = !self.show_entity_hitboxes;
            true
        } else {
            false
        }
    }

    /// Handle `G` key press; toggles `show_chunk_borders` iff `F3` is currently held.
    #[inline]
    pub fn on_key_g_pressed(&mut self) -> bool {
        if self.f3_held {
            self.f3_chord_used = true;
            self.show_chunk_borders = !self.show_chunk_borders;
            true
        } else {
            false
        }
    }

    /// Returns `true` when the HUD and first-person hand should render (`Minecraft.isGuiEnabled`).
    #[inline]
    pub const fn should_render_hud(&self) -> bool {
        !self.hide_gui
    }

    /// Returns `true` when the F3 debug text overlay should render.
    #[inline]
    pub const fn should_render_debug_overlay(&self) -> bool {
        !self.hide_gui && self.debug_screen
    }

    /// Mirrors `Minecraft.displayGuiScreen`: opening `GuiMainMenu` hides the F3 overlay.
    #[inline]
    pub fn on_main_menu_opened(&mut self) {
        self.debug_screen = false;
    }
}

/// World-space debug wireframe vertex (`LineList`), identical `#[repr(C)]` layout
/// to `valkyria_render::LineVertex`.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct DebugLineVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

/// Exact vanilla `RenderManager.renderDebugBoundingBox` color constants.
pub const HITBOX_AABB_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0]; // White (255, 255, 255, 255)
pub const HITBOX_EYE_RING_COLOR: [f32; 4] = [1.0, 0.0, 0.0, 1.0]; // Red (255, 0, 0, 255)
pub const HITBOX_LOOK_RAY_COLOR: [f32; 4] = [0.0, 0.0, 1.0, 1.0]; // Blue (0, 0, 255, 255)

/// Half-thickness of the red eye-height box in `RenderManager.renderDebugBoundingBox` (`0.01F`).
pub const HITBOX_EYE_RING_HALF_Y: f32 = 0.01;
/// Length of the blue entity look-vector ray in `RenderManager.renderDebugBoundingBox` (`2.0`).
pub const HITBOX_LOOK_RAY_LENGTH: f32 = 2.0;

/// Per-entity state required by [`build_entity_hitbox_lines`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntityHitboxInput {
    /// Interpolated world-space entity feet position `[x, y, z]`.
    pub pos: [f64; 3],
    /// Entity world-space AABB `[min_x, min_y, min_z, max_x, max_y, max_z]`.
    pub aabb: [f64; 6],
    /// Entity bounding width (`entity.width`, e.g. `0.6` for players/zombies).
    pub width: f32,
    /// Entity eye height above feet (`entity.getEyeHeight()`, e.g. `1.62` for standing player).
    pub eye_height: f32,
    /// Minecraft 1.8.9 head/body yaw in degrees (`0° = +Z`, `90° = -X`).
    pub yaw_deg: f32,
    /// Minecraft 1.8.9 pitch in degrees (`+90° = down`, `-90° = up`).
    pub pitch_deg: f32,
    /// `true` for `EntityLivingBase` subclasses (draws the red eye-height box).
    pub is_living: bool,
}

/// Compute the exact vanilla 1.8.9 unit look vector (`Entity.getVectorForRotation`).
///
/// Convention: `yaw = 0° -> (0, 0, +1)` (+Z South), `yaw = 90° -> (-1, 0, 0)` (-X West),
/// `pitch = +90° -> (0, -1, 0)` (down), `pitch = -90° -> (0, +1, 0)` (up).
#[inline]
pub fn entity_look_vector(yaw_deg: f32, pitch_deg: f32) -> [f32; 3] {
    let yaw_rad = -yaw_deg * (std::f32::consts::PI / 180.0) - std::f32::consts::PI;
    let pitch_rad = -pitch_deg * (std::f32::consts::PI / 180.0);
    let f = yaw_rad.cos();
    let f1 = yaw_rad.sin();
    let f2 = -pitch_rad.cos();
    let f3 = pitch_rad.sin();
    [f1 * f2, f3, f * f2]
}

/// Push the 12 edges (24 `LineList` vertices) of an axis-aligned bounding box.
fn push_aabb_lines(out: &mut Vec<DebugLineVertex>, bounds: [f32; 6], color: [f32; 4]) {
    let [x0, y0, z0, x1, y1, z1] = bounds;
    let v = |x: f32, y: f32, z: f32| DebugLineVertex {
        pos: [x, y, z],
        color,
    };
    out.extend_from_slice(&[
        // Bottom ring (y0)
        v(x0, y0, z0),
        v(x1, y0, z0),
        v(x1, y0, z0),
        v(x1, y0, z1),
        v(x1, y0, z1),
        v(x0, y0, z1),
        v(x0, y0, z1),
        v(x0, y0, z0),
        // Top ring (y1)
        v(x0, y1, z0),
        v(x1, y1, z0),
        v(x1, y1, z0),
        v(x1, y1, z1),
        v(x1, y1, z1),
        v(x0, y1, z1),
        v(x0, y1, z1),
        v(x0, y1, z0),
        // Vertical pillars
        v(x0, y0, z0),
        v(x0, y1, z0),
        v(x1, y0, z0),
        v(x1, y1, z0),
        v(x1, y0, z1),
        v(x1, y1, z1),
        v(x0, y0, z1),
        v(x0, y1, z1),
    ]);
}

/// Build the exact `F3+B` entity debug hitbox lines matching
/// `net.minecraft.client.renderer.entity.RenderManager.renderDebugBoundingBox`.
///
/// Emits into `out`:
/// 1. White outer entity AABB (`24` vertices, `rgba(1, 1, 1, 1)`)
/// 2. If `entity.is_living`: Red eye-height box (`24` vertices, `rgba(1, 0, 0, 1)`)
///    spanning `x ± width/2`, `y + eye_height ± 0.01`, `z ± width/2`
/// 3. Blue 2-block look-vector ray (`2` vertices, `rgba(0, 0, 1, 1)`) from
///    `(x, y + eye_height, z)` along `entity_look_vector(yaw_deg, pitch_deg) * 2.0`
pub fn build_entity_hitbox_lines(entity: &EntityHitboxInput) -> Vec<DebugLineVertex> {
    let mut out = Vec::with_capacity(if entity.is_living { 50 } else { 26 });

    // 1. White AABB (12 edges = 24 vertices)
    push_aabb_lines(
        &mut out,
        [
            entity.aabb[0] as f32,
            entity.aabb[1] as f32,
            entity.aabb[2] as f32,
            entity.aabb[3] as f32,
            entity.aabb[4] as f32,
            entity.aabb[5] as f32,
        ],
        HITBOX_AABB_COLOR,
    );

    let x = entity.pos[0] as f32;
    let eye_y = entity.pos[1] as f32 + entity.eye_height;
    let z = entity.pos[2] as f32;

    // 2. Red eye-height ring/box for EntityLivingBase (12 edges = 24 vertices)
    if entity.is_living {
        let half_w = entity.width * 0.5;
        push_aabb_lines(
            &mut out,
            [
                x - half_w,
                eye_y - HITBOX_EYE_RING_HALF_Y,
                z - half_w,
                x + half_w,
                eye_y + HITBOX_EYE_RING_HALF_Y,
                z + half_w,
            ],
            HITBOX_EYE_RING_COLOR,
        );
    }

    // 3. Blue 2-block look-vector ray (1 segment = 2 vertices)
    let look = entity_look_vector(entity.yaw_deg, entity.pitch_deg);
    out.push(DebugLineVertex {
        pos: [x, eye_y, z],
        color: HITBOX_LOOK_RAY_COLOR,
    });
    out.push(DebugLineVertex {
        pos: [
            x + look[0] * HITBOX_LOOK_RAY_LENGTH,
            eye_y + look[1] * HITBOX_LOOK_RAY_LENGTH,
            z + look[2] * HITBOX_LOOK_RAY_LENGTH,
        ],
        color: HITBOX_LOOK_RAY_COLOR,
    });

    out
}

/// Build `F3+G` chunk & 16x16x16 subchunk border wireframe lines around `cam_pos`.
///
/// Uses the classic Minecraft chunk-border color scheme:
/// - Red corner pillars on the surrounding 3x3 chunk corners
/// - Blue lines on the current chunk's 4 vertical corners and every 16-block subchunk ring
/// - Yellow grid lines every 2 blocks around the current chunk's walls
#[cfg(test)]
pub(crate) fn build_chunk_border_lines(cam_pos: [f64; 3]) -> Vec<DebugLineVertex> {
    let chunk_x = (cam_pos[0].floor() as i32).div_euclid(16);
    let chunk_z = (cam_pos[2].floor() as i32).div_euclid(16);
    let x0 = (chunk_x * 16) as f32;
    let z0 = (chunk_z * 16) as f32;
    let x1 = x0 + 16.0;
    let z1 = z0 + 16.0;

    let red = [1.0, 0.0, 0.0, 1.0];
    let blue = [0.25, 0.25, 1.0, 1.0];
    let yellow = [1.0, 1.0, 0.0, 1.0];

    let mut out = Vec::new();
    let mut push_seg = |a: [f32; 3], b: [f32; 3], color: [f32; 4]| {
        out.push(DebugLineVertex { pos: a, color });
        out.push(DebugLineVertex { pos: b, color });
    };

    // Surrounding 3x3 chunk corner pillars in red (excluding the 4 inner corners drawn in blue)
    for dx in -1..=2 {
        for dz in -1..=2 {
            let is_inner = (dx == 0 || dx == 1) && (dz == 0 || dz == 1);
            let px = x0 + (dx * 16) as f32;
            let pz = z0 + (dz * 16) as f32;
            push_seg([px, 0.0, pz], [px, 256.0, pz], if is_inner { blue } else { red });
        }
    }

    // Vertical yellow lines every 2 blocks along the 4 edges of the current chunk
    for step in (2..16).step_by(2) {
        let d = step as f32;
        push_seg([x0 + d, 0.0, z0], [x0 + d, 256.0, z0], yellow);
        push_seg([x0 + d, 0.0, z1], [x0 + d, 256.0, z1], yellow);
        push_seg([x0, 0.0, z0 + d], [x0, 256.0, z0 + d], yellow);
        push_seg([x1, 0.0, z0 + d], [x1, 256.0, z0 + d], yellow);
    }

    // Horizontal rings around the current chunk: blue every 16 blocks, yellow every 2 blocks
    for y_step in (0..=256).step_by(2) {
        let y = y_step as f32;
        let color = if y_step % 16 == 0 { blue } else { yellow };
        push_seg([x0, y, z0], [x1, y, z0], color);
        push_seg([x1, y, z0], [x1, y, z1], color);
        push_seg([x1, y, z1], [x0, y, z1], color);
        push_seg([x0, y, z1], [x0, y, z0], color);
    }

    out
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    const fn bs(id: u16, meta: u8) -> u16 {
        (id << 4) | (meta as u16 & 0x0F)
    }

    // ---- 1. Pick-Block tests ----

    #[test]
    fn pick_block_vanilla_block_to_item_mappings() {
        // Core blocks & special getItem mappings
        assert_eq!(
            block_state_to_pick_item(bs(2, 0)),
            Some(PickedItem::new(2, 0, false))
        ); // grass -> grass(2:0)
        assert_eq!(
            block_state_to_pick_item(bs(3, 2)),
            Some(PickedItem::new(3, 2, true))
        ); // podzol preserved!
        assert_eq!(
            block_state_to_pick_item(bs(60, 7)),
            Some(PickedItem::new(3, 0, true))
        ); // farmland -> dirt(3:0)
        assert_eq!(
            block_state_to_pick_item(bs(74, 0)),
            Some(PickedItem::new(73, 0, false))
        ); // lit_redstone_ore -> redstone_ore(73:0)
        assert_eq!(
            block_state_to_pick_item(bs(55, 15)),
            Some(PickedItem::new(331, 0, false))
        ); // redstone_wire -> redstone(331:0)
        assert_eq!(
            block_state_to_pick_item(bs(43, 13)),
            Some(PickedItem::new(44, 5, true))
        ); // double_stone_slab(meta=13) -> stone_slab(44:5)
        assert_eq!(
            block_state_to_pick_item(bs(44, 11)),
            Some(PickedItem::new(44, 3, true))
        ); // upper cobblestone slab(meta=11) -> stone_slab(44:3)
        assert_eq!(
            block_state_to_pick_item(bs(125, 10)),
            Some(PickedItem::new(126, 2, true))
        ); // double_wooden_slab(birch) -> wooden_slab(126:2)
        assert_eq!(
            block_state_to_pick_item(bs(64, 9)),
            Some(PickedItem::new(324, 0, false))
        ); // oak_door -> wooden_door(324:0)
        assert_eq!(
            block_state_to_pick_item(bs(71, 3)),
            Some(PickedItem::new(330, 0, false))
        ); // iron_door -> 330:0
        assert_eq!(
            block_state_to_pick_item(bs(193, 0)),
            Some(PickedItem::new(427, 0, false))
        ); // spruce_door -> 427:0
        assert_eq!(
            block_state_to_pick_item(bs(197, 8)),
            Some(PickedItem::new(431, 0, false))
        ); // dark_oak_door -> 431:0
        assert_eq!(
            block_state_to_pick_item(bs(63, 4)),
            Some(PickedItem::new(323, 0, false))
        ); // standing_sign -> sign(323:0)
        assert_eq!(
            block_state_to_pick_item(bs(68, 2)),
            Some(PickedItem::new(323, 0, false))
        ); // wall_sign -> sign(323:0)
        assert_eq!(
            block_state_to_pick_item(bs(26, 10)),
            Some(PickedItem::new(355, 0, false))
        ); // bed -> bed(355:0)
        assert_eq!(
            block_state_to_pick_item(bs(93, 4)),
            Some(PickedItem::new(356, 0, false))
        ); // unpowered_repeater -> repeater(356:0)
        assert_eq!(
            block_state_to_pick_item(bs(94, 12)),
            Some(PickedItem::new(356, 0, false))
        ); // powered_repeater -> repeater(356:0)
        assert_eq!(
            block_state_to_pick_item(bs(149, 1)),
            Some(PickedItem::new(404, 0, false))
        ); // unpowered_comparator -> comparator(404:0)
        assert_eq!(
            block_state_to_pick_item(bs(150, 5)),
            Some(PickedItem::new(404, 0, false))
        ); // powered_comparator -> comparator(404:0)
        assert_eq!(
            block_state_to_pick_item(bs(140, 0)),
            Some(PickedItem::new(390, 0, false))
        ); // flower_pot -> 390:0
        assert_eq!(
            block_state_to_pick_item(bs(117, 3)),
            Some(PickedItem::new(379, 0, false))
        ); // brewing_stand -> 379:0
        assert_eq!(
            block_state_to_pick_item(bs(118, 2)),
            Some(PickedItem::new(380, 0, false))
        ); // cauldron -> 380:0
        assert_eq!(
            block_state_to_pick_item(bs(92, 4)),
            Some(PickedItem::new(354, 0, false))
        ); // cake -> 354:0
        assert_eq!(
            block_state_to_pick_item(bs(127, 9)),
            Some(PickedItem::new(351, 3, true))
        ); // cocoa -> dye(351:3)
        assert_eq!(
            block_state_to_pick_item(bs(59, 7)),
            Some(PickedItem::new(295, 0, false))
        ); // wheat -> wheat_seeds(295:0)
        assert_eq!(
            block_state_to_pick_item(bs(141, 7)),
            Some(PickedItem::new(391, 0, false))
        ); // carrots -> carrot(391:0)
        assert_eq!(
            block_state_to_pick_item(bs(142, 7)),
            Some(PickedItem::new(392, 0, false))
        ); // potatoes -> potato(392:0)
        assert_eq!(
            block_state_to_pick_item(bs(104, 5)),
            Some(PickedItem::new(361, 0, false))
        ); // pumpkin_stem -> pumpkin_seeds(361:0)
        assert_eq!(
            block_state_to_pick_item(bs(105, 5)),
            Some(PickedItem::new(362, 0, false))
        ); // melon_stem -> melon_seeds(362:0)
        assert_eq!(
            block_state_to_pick_item(bs(115, 3)),
            Some(PickedItem::new(372, 0, false))
        ); // nether_wart -> 372:0
        assert_eq!(
            block_state_to_pick_item(bs(83, 5)),
            Some(PickedItem::new(338, 0, false))
        ); // reeds -> 338:0
        assert_eq!(
            block_state_to_pick_item(bs(132, 1)),
            Some(PickedItem::new(287, 0, false))
        ); // tripwire -> string(287:0)
        assert_eq!(
            block_state_to_pick_item(bs(34, 8)),
            Some(PickedItem::new(29, 0, false))
        ); // sticky piston_head -> sticky_piston(29:0)
        assert_eq!(
            block_state_to_pick_item(bs(34, 1)),
            Some(PickedItem::new(33, 0, false))
        ); // normal piston_head -> piston(33:0)
        assert_eq!(
            block_state_to_pick_item(bs(145, 9)),
            Some(PickedItem::new(145, 2, true))
        ); // very damaged anvil (bits 2..3 = 2)
        assert_eq!(
            block_state_to_pick_item(bs(155, 3)),
            Some(PickedItem::new(155, 2, true))
        ); // quartz pillar LINES_X -> LINES_Y(2)
        assert_eq!(
            block_state_to_pick_item(bs(178, 4)),
            Some(PickedItem::new(151, 0, false))
        ); // daylight_detector_inverted -> daylight_detector(151:0)
        assert_eq!(
            block_state_to_pick_item(bs(21, 0)),
            Some(PickedItem::new(21, 0, false))
        ); // lapis_ore -> 21:0 (NOT blue dye!)
        assert_eq!(
            block_state_to_pick_item(bs(17, 9)),
            Some(PickedItem::new(17, 1, true))
        ); // sideways spruce log -> 17:1

        // Dragon Egg (122) picks dragon_egg (122:0)
        assert_eq!(
            block_state_to_pick_item(bs(122, 0)),
            Some(PickedItem::new(122, 0, false))
        );
        // Upper half of double plant (175, meta=8) inspects lower half metadata (e.g. rose bush = 4)
        assert_eq!(
            block_state_to_pick_item_with_below(bs(175, 8), Some(bs(175, 4))),
            Some(PickedItem::new(175, 4, true))
        );
        assert_eq!(
            block_state_to_pick_item_with_below(bs(175, 8), Some(bs(175, 5))),
            Some(PickedItem::new(175, 5, true))
        );

        // Unpickable blocks return None
        for unpickable in [0u16, 8, 9, 10, 11, 36, 51, 52, 90, 119, 250] {
            assert_eq!(block_state_to_pick_item(bs(unpickable, 0)), None);
        }
    }

    #[test]
    fn pick_block_hotbar_survival_swap_and_creative_outcomes() {
        let mut slots: [Option<InventoryItem>; 36] = [None; 36];
        slots[0] = Some(InventoryItem::new(1, 0, 64)); // stone
        slots[3] = Some(InventoryItem::new(35, 14, 16)); // red wool
        slots[15] = Some(InventoryItem::new(331, 0, 32)); // redstone dust in bag
        slots[20] = Some(InventoryItem::new(44, 5, 10)); // stone brick slab in bag

        // Already in hotbar (Survival) -> SelectHotbar(3)
        assert_eq!(
            pick_block_action(bs(35, 14), GAMEMODE_SURVIVAL, &slots, 0),
            PickBlockOutcome::SelectHotbar(3)
        );
        // Different wool color NOT in hotbar (subtype check!) -> None in Survival
        assert_eq!(
            pick_block_action(bs(35, 11), GAMEMODE_SURVIVAL, &slots, 0),
            PickBlockOutcome::None
        );

        // In main inventory (Survival): picks first empty hotbar slot (slot 1)
        assert_eq!(
            pick_block_action(bs(55, 8), GAMEMODE_SURVIVAL, &slots, 0),
            PickBlockOutcome::SwapFromInventory {
                inv_slot: 15,
                target_hotbar: 1,
            }
        );

        // Creative mode: item already in hotbar selects it rather than duplicating
        assert_eq!(
            pick_block_action(bs(35, 14), GAMEMODE_CREATIVE, &slots, 2),
            PickBlockOutcome::SelectHotbar(3)
        );

        // Creative mode: item not in hotbar picks first empty hotbar slot (1)
        assert_eq!(
            pick_block_action(bs(127, 4), GAMEMODE_CREATIVE, &slots, 5),
            PickBlockOutcome::CreativeSetSlot {
                hotbar_slot: 1,
                item_id: 351,
                damage: 3,
            }
        );

        // Fill entire hotbar -> both Survival swap and Creative set target `selected_hotbar`
        for slot in &mut slots[0..9] {
            if slot.is_none() {
                *slot = Some(InventoryItem::new(4, 0, 64));
            }
        }
        assert_eq!(
            pick_block_action(bs(43, 5), GAMEMODE_SURVIVAL, &slots, 7),
            PickBlockOutcome::SwapFromInventory {
                inv_slot: 20,
                target_hotbar: 7,
            }
        );
        assert_eq!(
            pick_block_action(bs(94, 3), GAMEMODE_CREATIVE, &slots, 6),
            PickBlockOutcome::CreativeSetSlot {
                hotbar_slot: 6,
                item_id: 356,
                damage: 0,
            }
        );
        assert_eq!(creative_protocol_slot(6), 42);

        // Spectator mode always returns None
        assert_eq!(
            pick_block_action(bs(1, 0), GAMEMODE_SPECTATOR, &slots, 0),
            PickBlockOutcome::None
        );
    }

    #[test]
    fn pick_entity_item_matches_vanilla() {
        assert_eq!(
            pick_entity_item(PickableEntityKind::Painting, None),
            Some(PickedItem::new(321, 0, false))
        );
        assert_eq!(
            pick_entity_item(PickableEntityKind::ItemFrame, None),
            Some(PickedItem::new(389, 0, false))
        );
        assert_eq!(
            pick_entity_item(PickableEntityKind::ItemFrame, Some((276, 0))),
            Some(PickedItem::new(276, 0, true))
        );
        assert_eq!(
            pick_entity_item(PickableEntityKind::MobSpawnEgg(50), None),
            Some(PickedItem::new(383, 50, true))
        );
    }

    // ---- 2. Screenshot Saver & PNG Encoder tests ----

    #[test]
    fn screenshot_datetime_unix_conversion_and_format() {
        // 1970-01-01 00:00:00 UTC
        let epoch = ScreenshotDateTime::from_unix_timestamp(0);
        assert_eq!(epoch.format_vanilla_stem(), "1970-01-01_00.00.00");

        // 2000-02-29 23:59:59 UTC (leap year century divisible by 400)
        let leap = ScreenshotDateTime::from_unix_timestamp(951_868_799);
        assert_eq!(leap.format_vanilla_stem(), "2000-02-29_23.59.59");

        // 2026-12-06 17:32:45 UTC
        let dt = ScreenshotDateTime::new(2026, 12, 6, 17, 32, 45);
        assert_eq!(dt.format_vanilla_stem(), "2026-12-06_17.32.45");
    }

    #[test]
    fn png_encoder_produces_valid_signature_chunks_and_crcs() {
        let width = 3u32;
        let height = 2u32;
        let rgba: Vec<u8> = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, // row 0
            255, 255, 0, 128, 0, 255, 255, 64, 255, 255, 255, 255, // row 1
        ];
        let png = encode_rgba_png(width, height, &rgba).expect("encode PNG");

        // Verify 8-byte PNG signature
        assert_eq!(&png[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);

        // Walk all chunks and verify every CRC-32 and structure
        let mut cursor = 8usize;
        let mut chunk_names = Vec::new();
        let mut idat_payload = Vec::new();
        while cursor < png.len() {
            let len = u32::from_be_bytes(png[cursor..cursor + 4].try_into().unwrap()) as usize;
            let ctype: [u8; 4] = png[cursor + 4..cursor + 8].try_into().unwrap();
            let data = &png[cursor + 8..cursor + 8 + len];
            let stored_crc =
                u32::from_be_bytes(png[cursor + 8 + len..cursor + 12 + len].try_into().unwrap());
            assert_eq!(
                stored_crc,
                png_crc32(&ctype, data),
                "CRC mismatch for chunk {:?}",
                std::str::from_utf8(&ctype)
            );
            if &ctype == b"IHDR" {
                assert_eq!(len, 13);
                assert_eq!(u32::from_be_bytes(data[0..4].try_into().unwrap()), width);
                assert_eq!(u32::from_be_bytes(data[4..8].try_into().unwrap()), height);
                assert_eq!(data[8], 8); // 8-bit
                assert_eq!(data[9], 6); // RGBA
            } else if &ctype == b"IDAT" {
                idat_payload.extend_from_slice(data);
            }
            chunk_names.push(ctype);
            cursor += 12 + len;
        }
        assert_eq!(chunk_names, vec![*b"IHDR", *b"IDAT", *b"IEND"]);

        // Verify zlib header check: (CMF * 256 + FLG) % 31 == 0
        let cmf = u16::from(idat_payload[0]);
        let flg = u16::from(idat_payload[1]);
        assert_eq!((cmf * 256 + flg) % 31, 0);

        // Verify uncompressed DEFLATE stored block header & exact scanline round-trip
        assert_eq!(idat_payload[2], 0x01); // BFINAL=1, BTYPE=00
        let block_len = u16::from_le_bytes(idat_payload[3..5].try_into().unwrap()) as usize;
        let block_nlen = u16::from_le_bytes(idat_payload[5..7].try_into().unwrap());
        assert_eq!(block_len as u16, !block_nlen);
        let expected_raw_len = (width as usize * 4 + 1) * height as usize;
        assert_eq!(block_len, expected_raw_len);
        let raw_scanlines = &idat_payload[7..7 + block_len];
        assert_eq!(raw_scanlines[0], 0); // row 0 filter None
        assert_eq!(&raw_scanlines[1..13], &rgba[0..12]);
        assert_eq!(raw_scanlines[13], 0); // row 1 filter None
        assert_eq!(&raw_scanlines[14..26], &rgba[12..24]);
    }

    #[test]
    fn screenshot_saver_creates_directory_and_handles_collisions() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_root = std::env::temp_dir().join(format!("valkyria_ss_test_{nonce}"));
        let dt = ScreenshotDateTime::new(2026, 12, 6, 17, 32, 45);
        let rgba = [12u8, 34, 56, 255, 78, 90, 123, 255, 1, 2, 3, 255, 4, 5, 6, 255];

        let r1 = save_screenshot_png_with_datetime(&temp_root, 2, 2, &rgba, dt).unwrap();
        let r2 = save_screenshot_png_with_datetime(&temp_root, 2, 2, &rgba, dt).unwrap();
        let r3 = save_screenshot_png_with_datetime(&temp_root, 2, 2, &rgba, dt).unwrap();

        assert_eq!(r1.filename, "2026-12-06_17.32.45.png");
        assert_eq!(r1.chat_message, "Saved screenshot as 2026-12-06_17.32.45.png");
        assert_eq!(r2.filename, "2026-12-06_17.32.45_2.png");
        assert_eq!(
            r2.chat_message,
            "Saved screenshot as 2026-12-06_17.32.45_2.png"
        );
        assert_eq!(r3.filename, "2026-12-06_17.32.45_3.png");
        assert!(r1.path.exists() && r2.path.exists() && r3.path.exists());

        // Cleanup temporary directory
        let _ = fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn png_encoder_handles_multi_block_deflate_over_64k() {
        // 128x128 RGBA -> (128*4 + 1) * 128 = 65_664 raw bytes -> 2 DEFLATE stored blocks
        let width = 128u32;
        let height = 128u32;
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for (i, chunk) in rgba.chunks_exact_mut(4).enumerate() {
            chunk[0] = (i & 0xFF) as u8;
            chunk[1] = ((i >> 8) & 0xFF) as u8;
            chunk[2] = 0x5A;
            chunk[3] = 0xFF;
        }
        let png = encode_rgba_png(width, height, &rgba).expect("encode 128x128 PNG");
        // IHDR ends at byte 8 + 25 = 33; IDAT starts at 33
        let idat_len = u32::from_be_bytes(png[33..37].try_into().unwrap()) as usize;
        assert_eq!(&png[37..41], b"IDAT");
        let zlib = &png[41..41 + idat_len];
        // Block 1: BFINAL=0, len=65535
        assert_eq!(zlib[2], 0x00);
        assert_eq!(u16::from_le_bytes(zlib[3..5].try_into().unwrap()), 65_535);
        // Block 2 starts at 2 + 5 + 65535 = 65542: BFINAL=1, len=129
        let b2 = 2 + 5 + 65_535;
        assert_eq!(zlib[b2], 0x01);
        assert_eq!(
            u16::from_le_bytes(zlib[b2 + 1..b2 + 3].try_into().unwrap()),
            129
        );
        // Verify flip_rgba_vertical round-trip
        let flipped = flip_rgba_vertical(width, height, &rgba).unwrap();
        let restored = flip_rgba_vertical(width, height, &flipped).unwrap();
        assert_eq!(restored, rgba);
    }

    #[test]
    fn png_encoder_rejects_bad_dimensions_and_size_mismatch() {
        assert!(matches!(
            encode_rgba_png(0, 10, &[]),
            Err(ScreenshotError::InvalidDimensions { .. })
        ));
        assert!(matches!(
            encode_rgba_png(2, 2, &[0u8; 8]),
            Err(ScreenshotError::BufferSizeMismatch {
                expected: 16,
                actual: 8
            })
        ));
    }

    // ---- 3. WorldBorder 3D Forcefield Mesh tests ----

    #[test]
    fn world_border_status_colors_match_vanilla_enum() {
        assert_eq!(WorldBorderStatus::Stationary.color_hex(), 0x20_A0_FF);
        assert_eq!(WorldBorderStatus::Growing.color_hex(), 0x40_FF_80);
        assert_eq!(WorldBorderStatus::Shrinking.color_hex(), 0xFF_30_30);
    }

    #[test]
    fn world_border_mesh_early_outs_when_far_from_all_walls() {
        let border = WorldBorderParams::new(0.0, 0.0, 500.0, WorldBorderStatus::Stationary);
        // Render distance = 8 chunks = 128 blocks; camera at origin is 500 blocks from every wall.
        let mesh = build_world_border_mesh(&border, [0.0, 64.0, 0.0], 8, 1500);
        assert!(mesh.is_empty());
        assert_eq!(mesh.vertices.len(), 0);
        assert_eq!(mesh.indices.len(), 0);
    }

    #[test]
    fn world_border_mesh_alpha_ramps_and_scrolls_diagonally() {
        let border = WorldBorderParams::new(0.0, 0.0, 100.0, WorldBorderStatus::Shrinking);
        // Render distance = 4 chunks = 64 blocks.
        // Camera at x = 68 (32 blocks from +X wall -> linear = 0.5, alpha = 0.5^4 = 0.0625)
        let far_mesh = build_world_border_mesh(&border, [68.0, 64.0, 0.0], 4, 0);
        // Camera at x = 92 (8 blocks from +X wall -> linear = 0.875, alpha = 0.875^4 ≈ 0.58618)
        let near_mesh = build_world_border_mesh(&border, [92.0, 64.0, 0.0], 4, 1500);

        assert!(!far_mesh.is_empty());
        assert!(!near_mesh.is_empty());
        assert!((far_mesh.alpha - 0.0625).abs() < 1e-5);
        assert!(near_mesh.alpha > far_mesh.alpha);
        assert!((near_mesh.alpha - 0.875_f32.powi(4)).abs() < 1e-5);

        // Verify red shrinking color on vertices
        let v0 = near_mesh.vertices[0];
        assert!((v0.color[0] - 1.0).abs() < 1e-5);
        assert!((v0.color[1] - (0x30 as f32 / 255.0)).abs() < 1e-5);
        assert!((v0.color[2] - (0x30 as f32 / 255.0)).abs() < 1e-5);
        assert!((v0.color[3] - near_mesh.alpha).abs() < 1e-5);

        // Verify +X wall vertices lie strictly on x = 100.0 and scroll offset at 1500ms is 0.5
        for v in &near_mesh.vertices {
            assert!((v.pos[0] - 100.0).abs() < 1e-5);
            assert!(v.pos[1] == 0.0 || v.pos[1] == 256.0);
            assert!(v.pos[2] >= -64.0 && v.pos[2] <= 64.0);
        }
        assert!((v0.uv[0] - 0.5).abs() < 1e-5); // scroll = 1500 / 3000 = 0.5
        assert!((v0.uv[1] - 0.5).abs() < 1e-5); // v_top = 0.5
        assert!((near_mesh.vertices[3].uv[1] - 128.5).abs() < 1e-5); // v_bottom = 128.5
    }

    #[test]
    fn world_border_small_arena_emits_all_four_walls() {
        let border = WorldBorderParams::new(10.0, -20.0, 5.0, WorldBorderStatus::Growing);
        // 10x10 border box: x in [5, 15], z in [-25, -15]; rd = 32 -> all 4 walls visible!
        // Each visible wall emits 1 repeating quad -> 4 quads total = 16 verts, 24 indices.
        let mesh = build_world_border_mesh(&border, [10.0, 64.0, -20.0], 2, 0);
        assert_eq!(mesh.vertices.len(), 16);
        assert_eq!(mesh.indices.len(), 24);
        // Exact 10-block wall U span (0.5 repeats per block -> 5.0 repeats across 10 blocks)
        assert!((mesh.vertices[0].uv[0] - 0.0).abs() < 1e-5);
        assert!((mesh.vertices[1].uv[0] - 5.0).abs() < 1e-5);
        // Green growing tint
        assert!((mesh.vertices[0].color[1] - 1.0).abs() < 1e-5);
    }

    // ---- 4. Client UI Toggles & Entity Hitbox / Chunk Border tests ----

    #[test]
    fn client_ui_toggles_direct_and_f3_chord_semantics() {
        let mut t = ClientUiToggles::new();
        assert!(t.should_render_hud());
        assert!(!t.should_render_debug_overlay());

        // F1 hides HUD & debug overlay
        assert!(t.toggle_hide_gui());
        assert!(!t.should_render_hud());
        assert!(!t.toggle_hide_gui());

        // F3 solo press + release toggles debug_screen
        t.on_f3_down();
        assert!(t.on_f3_up());
        assert!(t.debug_screen);
        assert!(t.should_render_debug_overlay());

        // F3+B chord toggles hitboxes WITHOUT toggling debug_screen on release!
        t.on_f3_down();
        assert!(t.on_key_b_pressed());
        assert!(t.show_entity_hitboxes);
        assert!(!t.on_f3_up());
        assert!(t.debug_screen);

        // F3+G chord toggles chunk borders WITHOUT toggling debug_screen on release!
        t.on_f3_down();
        assert!(t.on_key_g_pressed());
        assert!(t.show_chunk_borders);
        assert!(!t.on_f3_up());
        assert!(t.debug_screen);

        // Pressing B or G without F3 held does nothing
        assert!(!t.on_key_b_pressed());
        assert!(!t.on_key_g_pressed());

        // F11 toggles fullscreen
        assert!(t.toggle_fullscreen());
        assert!(t.fullscreen);

        // Opening main menu turns off F3 debug_screen
        t.on_main_menu_opened();
        assert!(!t.debug_screen);
    }

    #[test]
    fn entity_hitbox_lines_match_render_manager_geometry() {
        let player = EntityHitboxInput {
            pos: [10.0, 64.0, -5.0],
            aabb: [9.7, 64.0, -5.3, 10.3, 65.8, -4.7],
            width: 0.6,
            eye_height: 1.62,
            yaw_deg: 0.0, // facing +Z South
            pitch_deg: 0.0,
            is_living: true,
        };
        let lines = build_entity_hitbox_lines(&player);
        // 24 white AABB + 24 red eye ring + 2 blue look ray = 50 vertices
        assert_eq!(lines.len(), 50);

        // First 24 vertices are white AABB
        assert!(lines[..24].iter().all(|v| v.color == HITBOX_AABB_COLOR));
        // Next 24 vertices are red eye-height box centered at y = 64.0 + 1.62 = 65.62 ± 0.01
        assert!(lines[24..48].iter().all(|v| v.color == HITBOX_EYE_RING_COLOR));
        for v in &lines[24..48] {
            assert!((v.pos[1] - 65.61).abs() < 1e-4 || (v.pos[1] - 65.63).abs() < 1e-4);
            assert!((v.pos[0] - 9.7).abs() < 1e-4 || (v.pos[0] - 10.3).abs() < 1e-4);
            assert!((v.pos[2] - (-5.3)).abs() < 1e-4 || (v.pos[2] - (-4.7)).abs() < 1e-4);
        }
        // Final 2 vertices are blue 2-block look ray towards +Z
        assert_eq!(lines[48].color, HITBOX_LOOK_RAY_COLOR);
        assert_eq!(lines[49].color, HITBOX_LOOK_RAY_COLOR);
        assert!((lines[48].pos[0] - 10.0).abs() < 1e-4);
        assert!((lines[48].pos[1] - 65.62).abs() < 1e-4);
        assert!((lines[48].pos[2] - (-5.0)).abs() < 1e-4);
        assert!((lines[49].pos[0] - 10.0).abs() < 1e-4);
        assert!((lines[49].pos[1] - 65.62).abs() < 1e-4);
        assert!((lines[49].pos[2] - (-3.0)).abs() < 1e-4); // -5.0 + 2.0

        // Non-living entity omits the red eye ring -> 24 + 2 = 26 vertices
        let arrow = EntityHitboxInput {
            is_living: false,
            ..player
        };
        assert_eq!(build_entity_hitbox_lines(&arrow).len(), 26);
    }

    #[test]
    fn entity_look_vector_matches_vanilla_cardinals() {
        let south = entity_look_vector(0.0, 0.0);
        assert!(south[0].abs() < 1e-5 && south[1].abs() < 1e-5 && (south[2] - 1.0).abs() < 1e-5);
        let west = entity_look_vector(90.0, 0.0);
        assert!((west[0] + 1.0).abs() < 1e-5 && west[1].abs() < 1e-5 && west[2].abs() < 1e-5);
        let down = entity_look_vector(0.0, 90.0);
        assert!(down[0].abs() < 1e-5 && (down[1] + 1.0).abs() < 1e-5 && down[2].abs() < 1e-5);
    }

    #[test]
    fn chunk_border_lines_align_to_negative_and_positive_chunks() {
        // (-1.5, 64.0, -17.2) -> chunk (-1, -2) -> x in [-16, 0], z in [-32, -16]
        let lines = build_chunk_border_lines([-1.5, 64.0, -17.2]);
        assert!(!lines.is_empty());
        assert_eq!(lines.len() % 2, 0);
        // Check that the inner blue corner pillar exists at (-16, 0..256, -32)
        let has_corner = lines.chunks_exact(2).any(|seg| {
            seg[0].pos == [-16.0, 0.0, -32.0]
                && seg[1].pos == [-16.0, 256.0, -32.0]
                && seg[0].color == [0.25, 0.25, 1.0, 1.0]
        });
        assert!(has_corner);
    }
}
