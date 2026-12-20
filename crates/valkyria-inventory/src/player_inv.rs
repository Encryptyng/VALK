//! Minecraft 1.8.9 `ContainerPlayer` 45-slot inventory state, armor calculation,
//! and `S2F` (`SetSlot`) / `S30` (`WindowItems`) synchronization.
//!
//! Slot indices match `net.minecraft.inventory.ContainerPlayer` verbatim:
//! - `0`: 2x2 crafting output (`SLOT_CRAFT_RESULT`)
//! - `1..=4`: 2x2 crafting input grid (`SLOT_CRAFT_START..=SLOT_CRAFT_END`)
//! - `5..=8`: armor slots (`5` Helmet, `6` Chestplate, `7` Leggings, `8` Boots)
//! - `9..=35`: 3x9 main player inventory (`SLOT_MAIN_START..=SLOT_MAIN_END`)
//! - `36..=44`: 1x9 hotbar (`SLOT_HOTBAR_START..=SLOT_HOTBAR_END`)

use std::ops::RangeInclusive;

use valkyria_nbt::ItemStack;

use crate::recipes::crafting_manager;
use crate::window::{ClickMode, ClickRequest, QuickCraftState, click_slot, items_match};

/// Window ID for the player's own inventory (`ContainerPlayer`).
pub const PLAYER_WINDOW_ID: u8 = 0;

/// Total number of slots in `ContainerPlayer` (1.8.9).
pub const PLAYER_INV_SLOT_COUNT: usize = 45;

/// Crafting result slot index (`0`).
pub const SLOT_CRAFT_RESULT: usize = 0;

/// First 2x2 crafting grid slot index (`1`).
pub const SLOT_CRAFT_START: usize = 1;
/// Last 2x2 crafting grid slot index (`4`).
pub const SLOT_CRAFT_END: usize = 4;
/// Inclusive range of 2x2 crafting grid slots (`1..=4`).
pub const SLOT_CRAFT_RANGE: RangeInclusive<usize> = SLOT_CRAFT_START..=SLOT_CRAFT_END;

/// First armor slot index (`5`, helmet).
pub const SLOT_ARMOR_START: usize = 5;
/// Last armor slot index (`8`, boots).
pub const SLOT_ARMOR_END: usize = 8;
/// Helmet armor slot index (`5`).
pub const SLOT_ARMOR_HELMET: usize = 5;
/// Chestplate armor slot index (`6`).
pub const SLOT_ARMOR_CHESTPLATE: usize = 6;
/// Leggings armor slot index (`7`).
pub const SLOT_ARMOR_LEGGINGS: usize = 7;
/// Boots armor slot index (`8`).
pub const SLOT_ARMOR_BOOTS: usize = 8;
/// Inclusive range of armor slots (`5..=8`).
pub const SLOT_ARMOR_RANGE: RangeInclusive<usize> = SLOT_ARMOR_START..=SLOT_ARMOR_END;

/// First main inventory slot index (`9`, top-left of 3x9 storage).
pub const SLOT_MAIN_START: usize = 9;
/// Last main inventory slot index (`35`, bottom-right of 3x9 storage).
pub const SLOT_MAIN_END: usize = 35;
/// Number of main inventory storage slots (`27`).
pub const SLOT_MAIN_COUNT: usize = 27;
/// Inclusive range of main inventory slots (`9..=35`).
pub const SLOT_MAIN_RANGE: RangeInclusive<usize> = SLOT_MAIN_START..=SLOT_MAIN_END;

/// First hotbar slot index (`36`, hotbar key `1`).
pub const SLOT_HOTBAR_START: usize = 36;
/// Last hotbar slot index (`44`, hotbar key `9`).
pub const SLOT_HOTBAR_END: usize = 44;
/// Number of hotbar slots (`9`).
pub const SLOT_HOTBAR_COUNT: usize = 9;
/// Inclusive range of hotbar slots (`36..=44`).
pub const SLOT_HOTBAR_RANGE: RangeInclusive<usize> = SLOT_HOTBAR_START..=SLOT_HOTBAR_END;

/// Number of non-armor/non-crafting player inventory slots shared with open containers (`27 + 9 = 36`).
pub const PLAYER_STORAGE_SLOT_COUNT: usize = SLOT_MAIN_COUNT + SLOT_HOTBAR_COUNT;

/// Vanilla 1.8.9 block/item ID for pumpkin (`Blocks.pumpkin`), valid in the helmet slot.
const ITEM_ID_PUMPKIN: i16 = 86;
/// Vanilla 1.8.9 item ID for mob skull / player head (`Items.skull`), valid in the helmet slot.
const ITEM_ID_SKULL: i16 = 397;

/// Normalize an optional `ItemStack`, turning empty stacks (`item_id < 0 || count == 0`) into `None`.
#[inline]
pub(crate) fn normalize_stack(stack: Option<ItemStack>) -> Option<ItemStack> {
    stack.filter(|s| !s.is_empty())
}

/// Return the vanilla 1.8.9 armor defense points (`ItemArmor.damageReduceAmount`) for an item ID.
///
/// Exact values from `net.minecraft.item.ItemArmor.ArmorMaterial`:
/// - Leather (`298..=301`): `[1, 3, 2, 1]` (full set = `7`)
/// - Chainmail (`302..=305`): `[2, 5, 4, 1]` (full set = `12`)
/// - Iron (`306..=309`): `[2, 6, 5, 2]` (full set = `15`)
/// - Diamond (`310..=313`): `[3, 8, 6, 3]` (full set = `20`)
/// - Gold (`314..=317`): `[2, 5, 3, 1]` (full set = `11`)
#[inline]
pub const fn armor_item_points(item_id: i16) -> u8 {
    match item_id {
        // Leather: helmet, chestplate, leggings, boots
        298 => 1,
        299 => 3,
        300 => 2,
        301 => 1,
        // Chainmail: helmet, chestplate, leggings, boots
        302 => 2,
        303 => 5,
        304 => 4,
        305 => 1,
        // Iron: helmet, chestplate, leggings, boots
        306 => 2,
        307 => 6,
        308 => 5,
        309 => 2,
        // Diamond: helmet, chestplate, leggings, boots
        310 => 3,
        311 => 8,
        312 => 6,
        313 => 3,
        // Gold: helmet, chestplate, leggings, boots
        314 => 2,
        315 => 5,
        316 => 3,
        317 => 1,
        _ => 0,
    }
}

/// Return the `ContainerPlayer` armor slot index (`5..=8`) for a vanilla 1.8.9 `ItemArmor` item ID,
/// or `None` if `item_id` is not an armor piece.
#[inline]
pub const fn armor_slot_for_item(item_id: i16) -> Option<usize> {
    match item_id {
        298 | 302 | 306 | 310 | 314 => Some(SLOT_ARMOR_HELMET),
        299 | 303 | 307 | 311 | 315 => Some(SLOT_ARMOR_CHESTPLATE),
        300 | 304 | 308 | 312 | 316 => Some(SLOT_ARMOR_LEGGINGS),
        301 | 305 | 309 | 313 | 317 => Some(SLOT_ARMOR_BOOTS),
        _ => None,
    }
}

/// Return `true` if `item_id` can be placed into `ContainerPlayer` slot `slot_idx`.
///
/// Matches `ContainerPlayer` slot `isItemValid`:
/// - Slot `0` (crafting output): never accepts placement (`false`)
/// - Slot `5` (helmet): helmets, pumpkin (`86`), or skull (`397`)
/// - Slots `6..=8`: matching armor piece only
/// - Slots `1..=4`, `9..=44`: any item (`true`)
#[inline]
pub const fn is_valid_player_slot_item(slot_idx: usize, item_id: i16) -> bool {
    match slot_idx {
        SLOT_CRAFT_RESULT => false,
        SLOT_ARMOR_HELMET => {
            matches!(armor_slot_for_item(item_id), Some(SLOT_ARMOR_HELMET))
                || item_id == ITEM_ID_PUMPKIN
                || item_id == ITEM_ID_SKULL
        }
        SLOT_ARMOR_CHESTPLATE => {
            matches!(armor_slot_for_item(item_id), Some(SLOT_ARMOR_CHESTPLATE))
        }
        SLOT_ARMOR_LEGGINGS => matches!(armor_slot_for_item(item_id), Some(SLOT_ARMOR_LEGGINGS)),
        SLOT_ARMOR_BOOTS => matches!(armor_slot_for_item(item_id), Some(SLOT_ARMOR_BOOTS)),
        1..=4 | 9..=44 => true,
        _ => false,
    }
}

/// Return the slot stack limit for `ContainerPlayer` slot `slot_idx` (`1` for armor slots, `64` otherwise).
#[inline]
pub const fn player_slot_stack_limit(slot_idx: usize) -> u8 {
    if slot_idx >= SLOT_ARMOR_START && slot_idx <= SLOT_ARMOR_END {
        1
    } else {
        64
    }
}

/// Client-side state of the player's 45-slot `ContainerPlayer` inventory (1.8.9).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerInventory {
    /// All 45 `ContainerPlayer` slots (`0` craft output, `1..=4` craft grid,
    /// `5..=8` armor, `9..=35` main inventory, `36..=44` hotbar).
    pub slots: [Option<ItemStack>; PLAYER_INV_SLOT_COUNT],
    /// Currently carried cursor stack (`InventoryPlayer.itemStack`).
    pub cursor: Option<ItemStack>,
    /// Selected hotbar index (`0..=8`, corresponding to container slots `36..=44`).
    pub selected_hotbar: u8,
    /// Next transaction/action number for `C0EPacketClickWindow` (starts at `1`, wraps on overflow).
    pub next_action_number: i16,
    /// Whether the player is in Creative mode (`EntityPlayer.capabilities.isCreativeMode`),
    /// gating Mode 3 (`Clone`) and Mode 5 (`QuickCraft`, `drag_mode == 2`).
    pub is_creative: bool,
    /// Vanilla 1.8.9 `Container` Mode 5 (`QuickCraft`) drag-split state for `ContainerPlayer`.
    pub(crate) drag: QuickCraftState,
}

impl Default for PlayerInventory {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerInventory {
    /// Create an empty `PlayerInventory` with hotbar slot `0` selected and `next_action_number = 1`.
    pub fn new() -> Self {
        Self {
            slots: std::array::from_fn(|_| None),
            cursor: None,
            selected_hotbar: 0,
            next_action_number: 1,
            is_creative: false,
            drag: QuickCraftState::default(),
        }
    }

    /// Update whether the player is in Creative mode (`EntityPlayer.capabilities.isCreativeMode`).
    #[inline]
    pub fn set_creative(&mut self, is_creative: bool) {
        self.is_creative = is_creative;
    }

    /// Reset any active Mode 5 (`QuickCraft`) drag-split state on `ContainerPlayer`.
    #[inline]
    pub fn reset_drag(&mut self) {
        self.drag.reset();
    }

    /// Return `true` if a Mode 5 (`QuickCraft`) drag gesture is currently active.
    #[inline]
    pub fn is_dragging(&self) -> bool {
        self.drag.is_active()
    }

    /// Recompute the 2x2 crafting output slot (`0`) from crafting grid slots `1..=4`
    /// using the vanilla 1.8.9 `CraftingManager` (`ContainerPlayer.onCraftMatrixChanged`).
    pub fn refresh_craft_result(&mut self) {
        self.slots[SLOT_CRAFT_RESULT] =
            crafting_manager().match_grid(2, 2, &self.slots[SLOT_CRAFT_START..=SLOT_CRAFT_END]);
    }

    /// Return the container slot index (`36..=44`) of the currently selected hotbar slot.
    #[inline]
    pub const fn held_slot_index(&self) -> usize {
        SLOT_HOTBAR_START + (self.selected_hotbar as usize)
    }

    /// Return a reference to the currently held item stack in the selected hotbar slot.
    #[inline]
    pub fn held_item(&self) -> Option<&ItemStack> {
        let idx = self.held_slot_index();
        self.slots.get(idx).and_then(|s| s.as_ref())
    }

    /// Select a hotbar slot (`0..=8`). Out-of-range indices (`>= 9`) are ignored,
    /// matching `NetHandlerPlayClient.handleHeldItemChange`.
    #[inline]
    pub fn select_hotbar(&mut self, idx: u8) {
        if idx < SLOT_HOTBAR_COUNT as u8 {
            self.selected_hotbar = idx;
        }
    }

    /// Scroll the selected hotbar slot by `delta` steps, wrapping modulo 9.
    ///
    /// Positive `delta` advances right (`0 -> 1`, `8 -> 0`); negative `delta` moves left (`0 -> 8`).
    #[inline]
    pub fn scroll_hotbar(&mut self, delta: i32) {
        let next = (i32::from(self.selected_hotbar) + delta).rem_euclid(SLOT_HOTBAR_COUNT as i32);
        self.selected_hotbar = next as u8;
    }

    /// Calculate total vanilla 1.8.9 armor protection points (`InventoryPlayer.getTotalArmorValue`),
    /// summing `damageReduceAmount` across armor slots `5..=8` (capped naturally at 20 for full diamond).
    pub fn armor_points(&self) -> u8 {
        let mut total: u8 = 0;
        for slot in &self.slots[SLOT_ARMOR_START..=SLOT_ARMOR_END] {
            if let Some(stack) = slot
                && !stack.is_empty()
            {
                total = total.saturating_add(armor_item_points(stack.item_id));
            }
        }
        total
    }

    /// Allocate the next `C0EPacketClickWindow` action number and advance `next_action_number`.
    #[inline]
    pub fn allocate_action_number(&mut self) -> i16 {
        let action = self.next_action_number;
        self.next_action_number = self.next_action_number.wrapping_add(1);
        action
    }

    /// Apply an incoming `S2FPacketSetSlot` packet (`window_id`, `slot`, `stack`).
    ///
    /// - `window_id == -1 && slot == -1`: updates the carried `cursor` stack.
    /// - `window_id == 0` and `0 <= slot < 45`: updates `self.slots[slot]`.
    /// - Any other `window_id` or out-of-range slot is ignored.
    pub fn apply_set_slot(&mut self, window_id: i8, slot: i16, stack: Option<ItemStack>) {
        let normalized = normalize_stack(stack);
        // Exact vanilla `NetHandlerPlayClient.handleSetSlot` (`:871-872`):
        // `window_id == -1` updates cursor unconditionally regardless of `slot`.
        if window_id == -1 {
            self.cursor = normalized;
        } else if window_id == PLAYER_WINDOW_ID as i8
            && slot >= 0
            && (slot as usize) < PLAYER_INV_SLOT_COUNT
        {
            self.slots[slot as usize] = normalized;
        }
    }

    /// Apply an incoming `S30PacketWindowItems` packet (`window_id`, `items`).
    ///
    /// Only applies when `window_id == 0` (`ContainerPlayer`). Extra entries beyond 45 slots
    /// are ignored; empty stacks are normalized to `None`.
    pub fn apply_window_items(&mut self, window_id: u8, items: Vec<Option<ItemStack>>) {
        if window_id != PLAYER_WINDOW_ID {
            return;
        }
        for (idx, stack) in items.into_iter().take(PLAYER_INV_SLOT_COUNT).enumerate() {
            self.slots[idx] = normalize_stack(stack);
        }
    }

    /// Return a reference to the stack in container slot `slot` (`0..45`), if valid and non-empty.
    #[inline]
    pub fn get_slot(&self, slot: usize) -> Option<&ItemStack> {
        self.slots.get(slot).and_then(|s| s.as_ref())
    }

    /// Set container slot `slot` (`0..45`), normalizing empty stacks to `None`.
    #[inline]
    pub fn set_slot(&mut self, slot: usize, stack: Option<ItemStack>) {
        if slot < PLAYER_INV_SLOT_COUNT {
            self.slots[slot] = normalize_stack(stack);
        }
    }

    /// Return a slice of the 4 armor slots (`5..=8`: helmet, chestplate, leggings, boots).
    #[inline]
    pub fn armor_slots(&self) -> &[Option<ItemStack>] {
        &self.slots[SLOT_ARMOR_START..=SLOT_ARMOR_END]
    }

    /// Return a slice of the 27 main inventory slots (`9..=35`).
    #[inline]
    pub fn main_slots(&self) -> &[Option<ItemStack>] {
        &self.slots[SLOT_MAIN_START..=SLOT_MAIN_END]
    }

    /// Return a slice of the 9 hotbar slots (`36..=44`).
    #[inline]
    pub fn hotbar_slots(&self) -> &[Option<ItemStack>] {
        &self.slots[SLOT_HOTBAR_START..=SLOT_HOTBAR_END]
    }

    /// Perform a client-side predicted slot click on `ContainerPlayer` (`window_id = 0`)
    /// and return the resulting `C0EPacketClickWindow` payload.
    pub fn click_slot(&mut self, slot: i16, button: i8, mode: ClickMode) -> ClickRequest {
        click_slot(self, None, slot, button, mode)
    }

    /// Find the first empty slot in vanilla `InventoryPlayer.getFirstEmptyStack()` order:
    /// hotbar (`36..=44`) first, then main inventory (`9..=35`).
    pub(crate) fn first_empty_storage_slot(&self) -> Option<usize> {
        for idx in SLOT_HOTBAR_START..=SLOT_HOTBAR_END {
            if self.slots[idx].is_none() {
                return Some(idx);
            }
        }
        for idx in SLOT_MAIN_START..=SLOT_MAIN_END {
            if self.slots[idx].is_none() {
                return Some(idx);
            }
        }
        None
    }

    /// Insert `stack` into player storage (`36..=44` hotbar first, then `9..=35` main inventory),
    /// matching `InventoryPlayer.addItemStackToInventory`: merges into partial matching stacks
    /// first (for stackable items), then fills empty slots. Returns `true` if any item was stored.
    pub(crate) fn add_item_stack_to_storage(&mut self, stack: ItemStack) -> bool {
        add_item_stack_to_player_slots(
            &mut self.slots,
            SLOT_HOTBAR_START..=SLOT_HOTBAR_END,
            SLOT_MAIN_START..=SLOT_MAIN_END,
            stack,
        )
    }
}

/// Shared vanilla `InventoryPlayer.addItemStackToInventory` helper over arbitrary hotbar and main
/// slot index ranges (`hotbar` searched first, then `main`).
pub(crate) fn add_item_stack_to_player_slots(
    slots: &mut [Option<ItemStack>],
    hotbar_range: RangeInclusive<usize>,
    main_range: RangeInclusive<usize>,
    mut stack: ItemStack,
) -> bool {
    if stack.is_empty() {
        return false;
    }
    let original_count = stack.count;
    let max_stack = stack.max_stack_size();

    if max_stack > 1 {
        for idx in hotbar_range.clone().chain(main_range.clone()) {
            if stack.count == 0 {
                break;
            }
            if let Some(existing) = slots.get_mut(idx).and_then(|s| s.as_mut())
                && items_match(existing, &stack)
                && existing.count < max_stack
            {
                let transfer = (max_stack - existing.count).min(stack.count);
                existing.count += transfer;
                stack.count -= transfer;
            }
        }
    }

    while stack.count > 0 {
        let empty_idx = hotbar_range
            .clone()
            .chain(main_range.clone())
            .find(|&idx| slots.get(idx).is_some_and(Option::is_none));
        let Some(idx) = empty_idx else {
            break;
        };
        let transfer = stack.count.min(max_stack);
        let mut placed = stack.clone();
        placed.count = transfer;
        slots[idx] = Some(placed);
        stack.count -= transfer;
    }

    stack.count < original_count
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_player_45_slot_layout_constants() {
        assert_eq!(SLOT_CRAFT_RESULT, 0);
        assert_eq!(SLOT_CRAFT_START, 1);
        assert_eq!(SLOT_CRAFT_END, 4);
        assert_eq!(SLOT_CRAFT_RANGE, 1..=4);

        assert_eq!(SLOT_ARMOR_START, 5);
        assert_eq!(SLOT_ARMOR_HELMET, 5);
        assert_eq!(SLOT_ARMOR_CHESTPLATE, 6);
        assert_eq!(SLOT_ARMOR_LEGGINGS, 7);
        assert_eq!(SLOT_ARMOR_BOOTS, 8);
        assert_eq!(SLOT_ARMOR_END, 8);
        assert_eq!(SLOT_ARMOR_RANGE, 5..=8);

        assert_eq!(SLOT_MAIN_START, 9);
        assert_eq!(SLOT_MAIN_END, 35);
        assert_eq!(SLOT_MAIN_COUNT, 27);
        assert_eq!(SLOT_MAIN_RANGE, 9..=35);

        assert_eq!(SLOT_HOTBAR_START, 36);
        assert_eq!(SLOT_HOTBAR_END, 44);
        assert_eq!(SLOT_HOTBAR_COUNT, 9);
        assert_eq!(SLOT_HOTBAR_RANGE, 36..=44);

        assert_eq!(PLAYER_INV_SLOT_COUNT, 45);
        assert_eq!(
            1 + SLOT_CRAFT_RANGE.count()
                + SLOT_ARMOR_RANGE.count()
                + SLOT_MAIN_RANGE.count()
                + SLOT_HOTBAR_RANGE.count(),
            PLAYER_INV_SLOT_COUNT
        );
    }

    #[test]
    fn hotbar_selection_and_scrolling() {
        let mut inv = PlayerInventory::new();
        assert_eq!(inv.selected_hotbar, 0);
        assert_eq!(inv.held_slot_index(), 36);
        assert!(inv.held_item().is_none());

        inv.set_slot(SLOT_HOTBAR_START, Some(ItemStack::new(276, 1, 0))); // diamond_sword
        inv.set_slot(SLOT_HOTBAR_END, Some(ItemStack::new(261, 1, 0))); // bow
        assert_eq!(inv.held_item().unwrap().item_id, 276);

        inv.select_hotbar(8);
        assert_eq!(inv.selected_hotbar, 8);
        assert_eq!(inv.held_slot_index(), 44);
        assert_eq!(inv.held_item().unwrap().item_id, 261);

        // Out-of-range select_hotbar is ignored.
        inv.select_hotbar(9);
        assert_eq!(inv.selected_hotbar, 8);
        inv.select_hotbar(255);
        assert_eq!(inv.selected_hotbar, 8);

        // Scroll forward wraps 8 -> 0.
        inv.scroll_hotbar(1);
        assert_eq!(inv.selected_hotbar, 0);
        assert_eq!(inv.held_item().unwrap().item_id, 276);

        // Scroll backward wraps 0 -> 8.
        inv.scroll_hotbar(-1);
        assert_eq!(inv.selected_hotbar, 8);

        // Multi-step positive and negative scrolling.
        inv.scroll_hotbar(11); // (8 + 11) % 9 = 1
        assert_eq!(inv.selected_hotbar, 1);
        inv.scroll_hotbar(-20); // (1 - 20).rem_euclid(9) = 8
        assert_eq!(inv.selected_hotbar, 8);
    }

    #[test]
    fn armor_points_all_vanilla_1_8_9_materials() {
        let mut inv = PlayerInventory::new();
        assert_eq!(inv.armor_points(), 0);

        // Full Leather: 1 + 3 + 2 + 1 = 7
        inv.set_slot(SLOT_ARMOR_HELMET, Some(ItemStack::new(298, 1, 0)));
        inv.set_slot(SLOT_ARMOR_CHESTPLATE, Some(ItemStack::new(299, 1, 0)));
        inv.set_slot(SLOT_ARMOR_LEGGINGS, Some(ItemStack::new(300, 1, 0)));
        inv.set_slot(SLOT_ARMOR_BOOTS, Some(ItemStack::new(301, 1, 0)));
        assert_eq!(inv.armor_points(), 7);

        // Full Chainmail: 2 + 5 + 4 + 1 = 12
        inv.set_slot(SLOT_ARMOR_HELMET, Some(ItemStack::new(302, 1, 0)));
        inv.set_slot(SLOT_ARMOR_CHESTPLATE, Some(ItemStack::new(303, 1, 0)));
        inv.set_slot(SLOT_ARMOR_LEGGINGS, Some(ItemStack::new(304, 1, 0)));
        inv.set_slot(SLOT_ARMOR_BOOTS, Some(ItemStack::new(305, 1, 0)));
        assert_eq!(inv.armor_points(), 12);

        // Full Iron: 2 + 6 + 5 + 2 = 15
        inv.set_slot(SLOT_ARMOR_HELMET, Some(ItemStack::new(306, 1, 0)));
        inv.set_slot(SLOT_ARMOR_CHESTPLATE, Some(ItemStack::new(307, 1, 0)));
        inv.set_slot(SLOT_ARMOR_LEGGINGS, Some(ItemStack::new(308, 1, 0)));
        inv.set_slot(SLOT_ARMOR_BOOTS, Some(ItemStack::new(309, 1, 0)));
        assert_eq!(inv.armor_points(), 15);

        // Full Gold: 2 + 5 + 3 + 1 = 11
        inv.set_slot(SLOT_ARMOR_HELMET, Some(ItemStack::new(314, 1, 0)));
        inv.set_slot(SLOT_ARMOR_CHESTPLATE, Some(ItemStack::new(315, 1, 0)));
        inv.set_slot(SLOT_ARMOR_LEGGINGS, Some(ItemStack::new(316, 1, 0)));
        inv.set_slot(SLOT_ARMOR_BOOTS, Some(ItemStack::new(317, 1, 0)));
        assert_eq!(inv.armor_points(), 11);

        // Full Diamond: 3 + 8 + 6 + 3 = 20
        inv.set_slot(SLOT_ARMOR_HELMET, Some(ItemStack::new(310, 1, 0)));
        inv.set_slot(SLOT_ARMOR_CHESTPLATE, Some(ItemStack::new(311, 1, 0)));
        inv.set_slot(SLOT_ARMOR_LEGGINGS, Some(ItemStack::new(312, 1, 0)));
        inv.set_slot(SLOT_ARMOR_BOOTS, Some(ItemStack::new(313, 1, 0)));
        assert_eq!(inv.armor_points(), 20);

        // Mixed set + pumpkin on head (0 points): 0 + 8 + 5 + 1 = 14
        inv.set_slot(SLOT_ARMOR_HELMET, Some(ItemStack::new(86, 1, 0))); // pumpkin
        inv.set_slot(SLOT_ARMOR_CHESTPLATE, Some(ItemStack::new(311, 1, 0))); // diamond chest (8)
        inv.set_slot(SLOT_ARMOR_LEGGINGS, Some(ItemStack::new(308, 1, 0))); // iron legs (5)
        inv.set_slot(SLOT_ARMOR_BOOTS, Some(ItemStack::new(301, 1, 0))); // leather boots (1)
        assert_eq!(inv.armor_points(), 14);
    }

    #[test]
    fn apply_s2f_set_slot_and_cursor_update() {
        let mut inv = PlayerInventory::new();

        // Cursor update: window_id == -1 && slot == -1
        inv.apply_set_slot(-1, -1, Some(ItemStack::new(264, 12, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(264, 12, 0)));

        // Clearing cursor with None
        inv.apply_set_slot(-1, -1, None);
        assert!(inv.cursor.is_none());

        // Normal player slot update (window_id == 0)
        inv.apply_set_slot(0, 36, Some(ItemStack::new(4, 64, 0)));
        assert_eq!(inv.held_item(), Some(&ItemStack::new(4, 64, 0)));

        // Empty stack normalizes to None
        inv.apply_set_slot(0, 36, Some(ItemStack::new(4, 0, 0)));
        assert!(inv.held_item().is_none());

        // Non-zero window_id and out-of-range slots are ignored
        inv.apply_set_slot(1, 36, Some(ItemStack::new(1, 1, 0)));
        inv.apply_set_slot(0, -1, Some(ItemStack::new(1, 1, 0)));
        inv.apply_set_slot(0, 45, Some(ItemStack::new(1, 1, 0)));
        assert!(inv.held_item().is_none());
    }

    #[test]
    fn apply_s30_window_items() {
        let mut inv = PlayerInventory::new();

        let mut items = vec![None; 45];
        items[SLOT_ARMOR_HELMET] = Some(ItemStack::new(310, 1, 0));
        items[SLOT_MAIN_START] = Some(ItemStack::new(1, 32, 0));
        items[SLOT_HOTBAR_START] = Some(ItemStack::new(276, 1, 0));
        items[SLOT_HOTBAR_END] = Some(ItemStack::new(262, 64, 0));

        // Ignored when window_id != 0
        inv.apply_window_items(2, items.clone());
        assert!(inv.held_item().is_none());

        // Applied when window_id == 0
        inv.apply_window_items(0, items);
        assert_eq!(inv.armor_points(), 3);
        assert_eq!(inv.get_slot(SLOT_MAIN_START), Some(&ItemStack::new(1, 32, 0)));
        assert_eq!(inv.held_item(), Some(&ItemStack::new(276, 1, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_END), Some(&ItemStack::new(262, 64, 0)));

        // Overlong packet truncates cleanly without panicking
        let mut extra = vec![None; 60];
        extra[0] = Some(ItemStack::new(5, 4, 0));
        inv.apply_window_items(0, extra);
        assert_eq!(inv.get_slot(0), Some(&ItemStack::new(5, 4, 0)));
        assert!(inv.held_item().is_none());
    }

    #[test]
    fn action_number_increments_and_wraps() {
        let mut inv = PlayerInventory::new();
        assert_eq!(inv.allocate_action_number(), 1);
        assert_eq!(inv.allocate_action_number(), 2);
        inv.next_action_number = i16::MAX;
        assert_eq!(inv.allocate_action_number(), i16::MAX);
        assert_eq!(inv.allocate_action_number(), i16::MIN);
    }

    #[test]
    fn armor_slot_validation_matches_vanilla_1_8_9_including_pumpkin_and_skulls() {
        // Helmet slot 5: all 5 helmets + pumpkin (86) + skull (397)
        for id in [298, 302, 306, 310, 314, 86, 397] {
            assert!(
                is_valid_player_slot_item(SLOT_ARMOR_HELMET, id),
                "item {id} must be allowed in helmet slot 5"
            );
            assert!(
                !is_valid_player_slot_item(SLOT_ARMOR_CHESTPLATE, id),
                "helmet/head item {id} must be rejected in chestplate slot 6"
            );
            assert!(
                !is_valid_player_slot_item(SLOT_ARMOR_LEGGINGS, id),
                "helmet/head item {id} must be rejected in leggings slot 7"
            );
            assert!(
                !is_valid_player_slot_item(SLOT_ARMOR_BOOTS, id),
                "helmet/head item {id} must be rejected in boots slot 8"
            );
        }

        // Chestplate slot 6, Leggings slot 7, Boots slot 8
        for id in [299, 303, 307, 311, 315] {
            assert!(is_valid_player_slot_item(SLOT_ARMOR_CHESTPLATE, id));
            assert!(!is_valid_player_slot_item(SLOT_ARMOR_HELMET, id));
        }
        for id in [300, 304, 308, 312, 316] {
            assert!(is_valid_player_slot_item(SLOT_ARMOR_LEGGINGS, id));
            assert!(!is_valid_player_slot_item(SLOT_ARMOR_BOOTS, id));
        }
        for id in [301, 305, 309, 313, 317] {
            assert!(is_valid_player_slot_item(SLOT_ARMOR_BOOTS, id));
            assert!(!is_valid_player_slot_item(SLOT_ARMOR_LEGGINGS, id));
        }

        // Non-armor blocks/items rejected from all armor slots and craft output slot 0
        for id in [1, 4, 276, 91] {
            // stone, cobble, sword, jack o'lantern (91 is NOT wearable in 1.8.9!)
            for slot in SLOT_ARMOR_RANGE {
                assert!(!is_valid_player_slot_item(slot, id));
            }
            assert!(!is_valid_player_slot_item(SLOT_CRAFT_RESULT, id));
        }

        // Armor slots all have stack limit 1; all other valid slots have limit 64
        for slot in SLOT_ARMOR_RANGE {
            assert_eq!(player_slot_stack_limit(slot), 1);
        }
        assert_eq!(player_slot_stack_limit(SLOT_CRAFT_START), 64);
        assert_eq!(player_slot_stack_limit(SLOT_MAIN_START), 64);
        assert_eq!(player_slot_stack_limit(SLOT_HOTBAR_START), 64);
    }
}

