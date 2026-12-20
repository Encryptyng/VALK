//! Minecraft 1.8.9 open container windows (`OpenContainer`), `C0EPacketClickWindow`
//! click modes (`ClickMode`), click request generation (`ClickRequest`), and exact
//! client-side `Container.slotClick` prediction.

use std::ops::RangeInclusive;

use valkyria_nbt::ItemStack;

use crate::player_inv::{
    PLAYER_INV_SLOT_COUNT, PLAYER_STORAGE_SLOT_COUNT, PLAYER_WINDOW_ID, PlayerInventory,
    SLOT_ARMOR_END, SLOT_ARMOR_START, SLOT_CRAFT_END, SLOT_CRAFT_RESULT, SLOT_CRAFT_START,
    SLOT_HOTBAR_COUNT, SLOT_HOTBAR_END, SLOT_HOTBAR_START, SLOT_MAIN_COUNT, SLOT_MAIN_END,
    SLOT_MAIN_START, add_item_stack_to_player_slots, armor_slot_for_item,
    is_valid_player_slot_item, normalize_stack, player_slot_stack_limit,
};
use crate::recipes::{
    ITEM_ID_BUCKET, crafting_manager, is_furnace_fuel, smelting_result,
};

/// Sentinel slot ID sent in `C0EPacketClickWindow` when clicking outside the container GUI.
pub const SLOT_OUTSIDE: i16 = -999;

/// Vanilla 1.8.9 container window type IDs (`S2DPacketOpenWindow.guiId`).
pub const WINDOW_TYPE_CONTAINER: &str = "minecraft:container";
pub const WINDOW_TYPE_CHEST: &str = "minecraft:chest";
pub const WINDOW_TYPE_CRAFTING_TABLE: &str = "minecraft:crafting_table";
pub const WINDOW_TYPE_FURNACE: &str = "minecraft:furnace";
pub const WINDOW_TYPE_ANVIL: &str = "minecraft:anvil";
pub const WINDOW_TYPE_DISPENSER: &str = "minecraft:dispenser";
pub const WINDOW_TYPE_DROPPER: &str = "minecraft:dropper";
pub const WINDOW_TYPE_HOPPER: &str = "minecraft:hopper";
pub const WINDOW_TYPE_ENCHANTING_TABLE: &str = "minecraft:enchanting_table";
pub const WINDOW_TYPE_BREWING_STAND: &str = "minecraft:brewing_stand";
pub const WINDOW_TYPE_BEACON: &str = "minecraft:beacon";
pub const WINDOW_TYPE_VILLAGER: &str = "minecraft:villager";
pub const WINDOW_TYPE_HORSE: &str = "EntityHorse";

/// Click mode matching `C0EPacketClickWindow.mode` / `Container.slotClick(..., mode, ...)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i8)]
pub enum ClickMode {
    /// Mode `0`: Normal left (`button = 0`) or right (`button = 1`) click pickup / place / split.
    Pickup = 0,
    /// Mode `1`: Shift-click quick move (`transferStackInSlot`).
    QuickMove = 1,
    /// Mode `2`: Hotbar number key `1`–`9` swap (`button = 0..=8`).
    SwapHotbar = 2,
    /// Mode `3`: Creative middle-click clone (`button = 2`).
    Clone = 3,
    /// Mode `4`: Drop one (`button = 0`, `Q`) or drop full stack (`button = 1`, `Ctrl+Q`).
    Throw = 4,
    /// Mode `5`: Drag-split / quick craft.
    QuickCraft = 5,
    /// Mode `6`: Double-click gather matching stacks into cursor (`PickupAll`).
    PickupAll = 6,
}

impl ClickMode {
    /// Convert this `ClickMode` to its wire `i8` value for `C0EPacketClickWindow`.
    #[inline]
    pub const fn as_i8(self) -> i8 {
        self as i8
    }

    /// Decode a wire `i8` mode value into a `ClickMode`.
    #[inline]
    pub const fn from_i8(value: i8) -> Option<Self> {
        match value {
            0 => Some(Self::Pickup),
            1 => Some(Self::QuickMove),
            2 => Some(Self::SwapHotbar),
            3 => Some(Self::Clone),
            4 => Some(Self::Throw),
            5 => Some(Self::QuickCraft),
            6 => Some(Self::PickupAll),
            _ => None,
        }
    }
}

impl From<ClickMode> for i8 {
    #[inline]
    fn from(mode: ClickMode) -> Self {
        mode.as_i8()
    }
}

impl TryFrom<i8> for ClickMode {
    type Error = i8;

    #[inline]
    fn try_from(value: i8) -> Result<Self, Self::Error> {
        Self::from_i8(value).ok_or(value)
    }
}

/// Outbound `C0EPacketClickWindow` payload produced by [`click_slot`].
#[derive(Debug, Clone, PartialEq)]
pub struct ClickRequest {
    /// Target window ID (`0` for player inventory, `> 0` for an open container).
    pub window_id: u8,
    /// Clicked slot index, or `-999` (`SLOT_OUTSIDE`) when clicking outside the window.
    pub slot: i16,
    /// Mouse button or hotbar index (`0..=8` for `SwapHotbar`).
    pub button: i8,
    /// Monotonic client transaction/action ID echoed by `S32PacketConfirmTransaction`.
    pub action_number: i16,
    /// Wire `ClickMode` (`0..=6`).
    pub mode: i8,
    /// Pre-click item stack returned by `Container.slotClick`, used by the server for verification.
    pub clicked_item: Option<ItemStack>,
}

/// Determine the effective upper-container slot count for a vanilla 1.8.9 `S2DPacketOpenWindow`.
///
/// Several vanilla containers (`crafting_table`, `anvil`, `enchanting_table`, `villager`) report
/// `slot_count = 0` on the wire even though their `Container` has fixed upper slots.
pub fn effective_container_slots(window_type: &str, reported_slot_count: usize) -> usize {
    match window_type {
        WINDOW_TYPE_CRAFTING_TABLE => 10,
        WINDOW_TYPE_FURNACE => 3,
        WINDOW_TYPE_ANVIL => 3,
        WINDOW_TYPE_ENCHANTING_TABLE => 2,
        WINDOW_TYPE_BREWING_STAND => 4,
        WINDOW_TYPE_BEACON => 1,
        WINDOW_TYPE_VILLAGER => 3,
        WINDOW_TYPE_DISPENSER | WINDOW_TYPE_DROPPER => {
            if reported_slot_count > 0 {
                reported_slot_count
            } else {
                9
            }
        }
        WINDOW_TYPE_HOPPER => {
            if reported_slot_count > 0 {
                reported_slot_count
            } else {
                5
            }
        }
        WINDOW_TYPE_HORSE => {
            if reported_slot_count > 0 {
                reported_slot_count
            } else {
                2
            }
        }
        _ => reported_slot_count,
    }
}

/// Vanilla 1.8.9 `Container` Mode 5 (`QuickCraft`) drag-split state
/// (`Container.dragMode`, `Container.dragEvent`, `Container.dragSlots`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickCraftState {
    /// Active drag distribution mode:
    /// - `0`: left-click even split (`floor(cursor / slots)`)
    /// - `1`: right-click single item per slot
    /// - `2`: middle-click creative full stack per slot
    /// - `-1`: inactive
    pub drag_mode: i8,
    /// Current drag phase: `0` = idle, `1` = collecting slots, `2` = committing.
    pub drag_event: u8,
    /// Unique slot indices collected during the active drag gesture.
    pub drag_slots: Vec<usize>,
}

impl Default for QuickCraftState {
    fn default() -> Self {
        Self {
            drag_mode: -1,
            drag_event: 0,
            drag_slots: Vec::new(),
        }
    }
}

impl QuickCraftState {
    /// Reset drag state back to idle (`Container.resetDrag`).
    #[inline]
    pub fn reset(&mut self) {
        self.drag_event = 0;
        self.drag_slots.clear();
    }

    /// Return `true` if a drag gesture is currently active (`dragEvent != 0`).
    #[inline]
    pub const fn is_active(&self) -> bool {
        self.drag_event != 0
    }
}

/// Extract the vanilla 1.8.9 `QuickCraft` drag mode (`0`, `1`, `2`) from `button`
/// (`Container.extractDragMode(button) = (button >> 2) & 3`).
#[inline]
pub const fn extract_drag_mode(button: i8) -> i8 {
    (((button as u8) >> 2) & 3) as i8
}

/// Extract the vanilla 1.8.9 `QuickCraft` drag event (`0` start, `1` add slot, `2` end) from `button`
/// (`Container.getDragEvent(button) = button & 3`).
#[inline]
pub const fn get_drag_event(button: i8) -> u8 {
    (button as u8) & 3
}

/// Encode a `(drag_event, drag_mode)` pair into a Mode 5 `button` byte
/// (`Container.func_94534_d(event, mode) = (event & 3) | ((mode & 3) << 2)`).
#[inline]
pub const fn encode_quick_craft_button(drag_event: u8, drag_mode: i8) -> i8 {
    ((drag_event & 3) | (((drag_mode as u8) & 3) << 2)) as i8
}

/// Return `true` if `drag_mode` is valid (`0` even split, `1` one per slot, `2` creative max stack).
///
/// Matches vanilla 1.8.9 `Container.isValidDragMode(int dragMode, EntityPlayer player)`:
/// mode `2` requires `player.capabilities.isCreativeMode`.
#[inline]
pub const fn is_valid_drag_mode(drag_mode: i8, is_creative: bool) -> bool {
    matches!(drag_mode, 0 | 1) || (drag_mode == 2 && is_creative)
}

/// Vanilla 1.8.9 `Container.canAddItemToSlot(slot, stack, stackSizeMatters)`.
#[inline]
pub fn can_add_item_to_slot(
    slot_stack: &Option<ItemStack>,
    cursor: &ItemStack,
    stack_size_matters: bool,
) -> bool {
    match slot_stack {
        None => true,
        Some(existing) => {
            if !items_match(existing, cursor) {
                return false;
            }
            let extra = if stack_size_matters {
                0u16
            } else {
                u16::from(cursor.count)
            };
            u16::from(existing.count) + extra <= u16::from(cursor.max_stack_size())
        }
    }
}

/// Vanilla 1.8.9 `Container.computeStackSize(dragSlots, dragMode, stack, existingSlotSize)`.
///
/// Computes the unclamped target stack size for a slot during Mode 5 (`QuickCraft`) commit:
/// - `drag_mode == 0`: `floor(cursor_count / drag_slot_count) + existing_count`
/// - `drag_mode == 1`: `1 + existing_count`
/// - `drag_mode == 2`: `max_stack_size + existing_count`
#[inline]
pub const fn compute_stack_size(
    drag_slot_count: usize,
    drag_mode: i8,
    cursor_count: u8,
    max_stack_size: u8,
    existing_count: u8,
) -> u16 {
    let added: u16 = match drag_mode {
        0 => {
            if drag_slot_count == 0 {
                0
            } else {
                (cursor_count as u16) / (drag_slot_count as u16)
            }
        }
        1 => 1,
        2 => max_stack_size as u16,
        _ => 0,
    };
    added + (existing_count as u16)
}

/// Return `true` if `stack` is a valid vanilla 1.8.9 brewing stand ingredient
/// (`Item.isPotionIngredient` / `ContainerBrewingStand.Ingredient.isItemValid`).
#[inline]
pub const fn is_potion_ingredient(stack: &ItemStack) -> bool {
    if stack.is_empty() {
        return false;
    }
    matches!(
        (stack.item_id, stack.damage),
        (289, _)         // gunpowder
            | (331, _)   // redstone
            | (348, _)   // glowstone_dust
            | (349 | 350, 3) // pufferfish (`ItemFishFood.getPotionEffect`)
            | (353, _)   // sugar
            | (370, _)   // ghast_tear
            | (372, _)   // nether_wart
            | (375, _)   // spider_eye
            | (376, _)   // fermented_spider_eye
            | (377, _)   // blaze_powder
            | (378, _)   // magma_cream
            | (382, _)   // speckled_melon (glistering melon)
            | (396, _)   // golden_carrot
            | (414, _)   // rabbit_foot
    )
}

/// An open non-player container window (chest, double chest, ender chest, crafting table,
/// furnace, anvil, etc.) created from `S2DPacketOpenWindow`.
///
/// `slots` holds the `slot_count` container-specific upper slots followed by the 36 mirrored
/// player inventory slots (`27` main inventory + `9` hotbar), matching vanilla `Container`
/// slot numbering and `S30PacketWindowItems`.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenContainer {
    /// Server-assigned window ID (`>= 1`).
    pub window_id: u8,
    /// Vanilla window type string (e.g. `"minecraft:chest"`, `"minecraft:crafting_table"`,
    /// `"minecraft:furnace"`, `"minecraft:anvil"`).
    pub window_type: String,
    /// Display title of the container window.
    pub title: String,
    /// Number of container-owned upper slots (e.g. `27` single/ender chest, `54` double chest,
    /// `10` crafting table, `3` furnace, `3` anvil).
    pub slot_count: usize,
    /// All slots in the open container window (`slot_count + 36` entries:
    /// `0..slot_count` container slots, `slot_count..slot_count+27` player main inventory,
    /// `slot_count+27..slot_count+36` player hotbar).
    pub slots: Vec<Option<ItemStack>>,
    /// Vanilla 1.8.9 `Container` Mode 5 (`QuickCraft`) drag-split state for this window.
    pub(crate) drag: QuickCraftState,
    /// For `minecraft:anvil`: mirrors `ContainerRepair.Slot(2).canTakeStack(player)`
    /// (`is_creative || (player_level >= maximum_cost && maximum_cost > 0)`). Defaults `true`.
    pub anvil_can_take: bool,
    /// For `EntityHorse`: mirrors `EntityHorse.canWearArmor()` (`horse_type == 0`, false for Donkey/Mule). Defaults `true`.
    pub horse_can_wear_armor: bool,
}

impl OpenContainer {
    /// Construct a new `OpenContainer` with all slots initialized to `None`.
    ///
    /// Automatically resolves fixed container slot counts for crafting tables (`10`),
    /// furnaces (`3`), anvils (`3`), etc. even if `reported_slot_count` is `0`.
    pub fn new(
        window_id: u8,
        window_type: impl Into<String>,
        title: impl Into<String>,
        reported_slot_count: usize,
    ) -> Self {
        let window_type = window_type.into();
        let slot_count = effective_container_slots(&window_type, reported_slot_count);
        Self {
            window_id,
            window_type,
            title: title.into(),
            slot_count,
            slots: vec![None; slot_count + PLAYER_STORAGE_SLOT_COUNT],
            drag: QuickCraftState::default(),
            anvil_can_take: true,
            horse_can_wear_armor: true,
        }
    }

    /// Reset any active Mode 5 (`QuickCraft`) drag-split state on this container.
    #[inline]
    pub fn reset_drag(&mut self) {
        self.drag.reset();
    }

    /// Return `true` if a Mode 5 (`QuickCraft`) drag gesture is currently active on this container.
    #[inline]
    pub fn is_dragging(&self) -> bool {
        self.drag.is_active()
    }

    /// Recompute the 3x3 crafting output slot (`0`) from slots `1..=9` for a crafting table
    /// (`ContainerWorkbench.onCraftMatrixChanged`). No-op for other container types.
    pub fn refresh_craft_result(&mut self) {
        if self.window_type == WINDOW_TYPE_CRAFTING_TABLE && self.slots.len() >= 10 {
            self.slots[0] = crafting_manager().match_grid(3, 3, &self.slots[1..=9]);
        }
    }

    /// Construct a new `OpenContainer` and populate its lower 36 player slots from `player_inv`.
    pub fn open_for_player(
        window_id: u8,
        window_type: impl Into<String>,
        title: impl Into<String>,
        reported_slot_count: usize,
        player_inv: &PlayerInventory,
    ) -> Self {
        let mut container = Self::new(window_id, window_type, title, reported_slot_count);
        container.sync_from_player(player_inv);
        container
    }

    /// Total number of slots in this container window (`slot_count + 36`).
    #[inline]
    pub fn total_slots(&self) -> usize {
        self.slots.len()
    }

    /// Slice of container-owned upper slots (`0..self.slot_count`).
    #[inline]
    pub fn container_slots(&self) -> &[Option<ItemStack>] {
        let end = self.slot_count.min(self.slots.len());
        &self.slots[..end]
    }

    /// Slice of mirrored player main inventory slots (`slot_count..slot_count + 27`).
    #[inline]
    pub fn player_main_slots(&self) -> &[Option<ItemStack>] {
        let start = self.slot_count.min(self.slots.len());
        let end = (self.slot_count + SLOT_MAIN_COUNT).min(self.slots.len());
        &self.slots[start..end]
    }

    /// Slice of mirrored player hotbar slots (`slot_count + 27..slot_count + 36`).
    #[inline]
    pub fn player_hotbar_slots(&self) -> &[Option<ItemStack>] {
        let start = (self.slot_count + SLOT_MAIN_COUNT).min(self.slots.len());
        let end = (self.slot_count + PLAYER_STORAGE_SLOT_COUNT).min(self.slots.len());
        &self.slots[start..end]
    }

    /// Copy the 36 storage slots (`9..=44`) from `player_inv` into this container's lower slots.
    pub fn sync_from_player(&mut self, player_inv: &PlayerInventory) {
        self.ensure_player_slots_allocated();
        for offset in 0..PLAYER_STORAGE_SLOT_COUNT {
            self.slots[self.slot_count + offset] = player_inv.slots[SLOT_MAIN_START + offset].clone();
        }
    }

    /// Copy this container's lower 36 player slots back into `player_inv.slots[9..=44]`.
    pub fn sync_to_player(&self, player_inv: &mut PlayerInventory) {
        for offset in 0..PLAYER_STORAGE_SLOT_COUNT {
            if let Some(stack) = self.slots.get(self.slot_count + offset) {
                player_inv.slots[SLOT_MAIN_START + offset] = stack.clone();
            }
        }
    }

    /// Apply an incoming `S2FPacketSetSlot` to this open container (and mirror to `player_inv`
    /// if the updated slot belongs to the player's lower 36 slots, or update `cursor` whenever
    /// `window_id == -1`, matching `NetHandlerPlayClient.handleSetSlot`).
    pub fn apply_set_slot(
        &mut self,
        window_id: i8,
        slot: i16,
        stack: Option<ItemStack>,
        player_inv: &mut PlayerInventory,
    ) {
        let normalized = normalize_stack(stack);
        // Exact vanilla `NetHandlerPlayClient.handleSetSlot` (`:871-872`):
        // `window_id == -1` updates cursor unconditionally regardless of `slot`.
        if window_id == -1 {
            player_inv.cursor = normalized;
            return;
        }
        if window_id == self.window_id as i8 && slot >= 0 {
            let idx = slot as usize;
            if idx < self.slots.len() {
                self.slots[idx] = normalized.clone();
                if idx >= self.slot_count {
                    let offset = idx - self.slot_count;
                    if offset < PLAYER_STORAGE_SLOT_COUNT {
                        player_inv.slots[SLOT_MAIN_START + offset] = normalized;
                    }
                }
            }
        }
    }

    /// Apply an incoming `S30PacketWindowItems` to this open container (and mirror the lower 36
    /// slots back into `player_inv`).
    pub fn apply_window_items(
        &mut self,
        window_id: u8,
        items: Vec<Option<ItemStack>>,
        player_inv: &mut PlayerInventory,
    ) {
        if window_id != self.window_id {
            return;
        }
        let max_len = self.slots.len();
        for (idx, stack) in items.into_iter().take(max_len).enumerate() {
            let normalized = normalize_stack(stack);
            self.slots[idx] = normalized.clone();
            if idx >= self.slot_count {
                let offset = idx - self.slot_count;
                if offset < PLAYER_STORAGE_SLOT_COUNT {
                    player_inv.slots[SLOT_MAIN_START + offset] = normalized;
                }
            }
        }
    }

    /// Perform a client-side predicted slot click on this open container and return the
    /// resulting `C0EPacketClickWindow` payload.
    pub fn click_slot(
        &mut self,
        player_inv: &mut PlayerInventory,
        slot: i16,
        button: i8,
        mode: ClickMode,
    ) -> ClickRequest {
        click_slot(player_inv, Some(self), slot, button, mode)
    }

    /// Return `true` if `slot_idx` is a crafting/anvil/merchant output slot whose
    /// `decrStackSize` always takes the full stack on click or throw
    /// (`ContainerWorkbench` slot `0`, `ContainerRepair` slot `2`, `ContainerMerchant` slot `2`).
    #[inline]
    fn is_craft_result_slot(&self, slot_idx: usize) -> bool {
        (self.window_type == WINDOW_TYPE_CRAFTING_TABLE && slot_idx == 0)
            || (matches!(
                self.window_type.as_str(),
                WINDOW_TYPE_ANVIL | WINDOW_TYPE_VILLAGER
            ) && slot_idx == 2)
    }

    /// Return `true` if `slot_idx`'s backing vanilla `IInventory::decrStackSize` always removes
    /// and returns the entire stack without splitting:
    /// - `InventoryCraftResult` (`ContainerWorkbench` slot `0`, `ContainerRepair` slot `2`)
    /// - `InventoryMerchant` slot `2` (`ContainerMerchant` slot `2`)
    /// - `TileEntityBrewingStand` slots `0..4` (`TileEntityBrewingStand.java:206-214`)
    #[inline]
    fn is_full_stack_decr_slot(&self, slot_idx: usize) -> bool {
        self.is_craft_result_slot(slot_idx)
            || (self.window_type == WINDOW_TYPE_BREWING_STAND && slot_idx < self.slot_count)
    }

    /// Return `true` if `slot_idx` is inside a crafting table 3x3 input grid (`1..=9`).
    #[inline]
    fn is_craft_grid_slot(&self, slot_idx: usize) -> bool {
        self.window_type == WINDOW_TYPE_CRAFTING_TABLE && (1..=9).contains(&slot_idx)
    }

    /// Return `true` if `stack` is allowed to be placed into `slot_idx` (`Slot.isItemValid`).
    fn is_item_valid(&self, slot_idx: usize, stack: &ItemStack) -> bool {
        let slot_occupied = self.slots.get(slot_idx).is_some_and(Option::is_some);
        container_slot_item_valid(
            &self.window_type,
            self.slot_count,
            slot_idx,
            slot_occupied,
            self.horse_can_wear_armor,
            stack,
        )
    }

    /// Return the vanilla 1.8.9 stack limit for `slot_idx` (`Slot.getItemStackLimit(stack)`).
    fn slot_stack_limit(&self, slot_idx: usize, stack: &ItemStack) -> u8 {
        container_slot_stack_limit(&self.window_type, self.slot_count, slot_idx, stack)
    }

    /// Return `true` if `slot_idx` belongs to the mirrored player inventory region.
    #[inline]
    fn is_player_slot(&self, slot_idx: usize) -> bool {
        slot_idx >= self.slot_count && slot_idx < self.slot_count + PLAYER_STORAGE_SLOT_COUNT
    }

    /// Return the container slot index corresponding to player hotbar index `0..9`.
    #[inline]
    fn hotbar_slot_index(&self, hotbar_idx: usize) -> usize {
        self.slot_count + SLOT_MAIN_COUNT + hotbar_idx
    }

    /// Ensure `slots` has space for both upper container slots and the 36 player slots.
    fn ensure_player_slots_allocated(&mut self) {
        let required = self.slot_count + PLAYER_STORAGE_SLOT_COUNT;
        if self.slots.len() < required {
            self.slots.resize(required, None);
        }
    }

    /// Find the first empty slot in the mirrored player inventory in `InventoryPlayer.getFirstEmptyStack`
    /// order: hotbar (`0..9`) first, then main inventory (`0..27`).
    fn first_empty_player_slot(&self) -> Option<usize> {
        let hotbar_start = self.slot_count + SLOT_MAIN_COUNT;
        let hotbar_end = (hotbar_start + SLOT_HOTBAR_COUNT).min(self.slots.len());
        for idx in hotbar_start..hotbar_end {
            if self.slots[idx].is_none() {
                return Some(idx);
            }
        }
        let main_start = self.slot_count;
        let main_end = (main_start + SLOT_MAIN_COUNT).min(self.slots.len());
        for idx in main_start..main_end {
            if self.slots[idx].is_none() {
                return Some(idx);
            }
        }
        None
    }

    /// Insert `stack` into this container's mirrored player storage in vanilla
    /// `InventoryPlayer.addItemStackToInventory` order (hotbar first, then main).
    fn add_item_stack_to_player_storage(&mut self, stack: ItemStack) -> bool {
        self.ensure_player_slots_allocated();
        let main_start = self.slot_count;
        let main_end = main_start + SLOT_MAIN_COUNT - 1;
        let hotbar_start = main_start + SLOT_MAIN_COUNT;
        let hotbar_end = hotbar_start + SLOT_HOTBAR_COUNT - 1;
        add_item_stack_to_player_slots(
            &mut self.slots,
            hotbar_start..=hotbar_end,
            main_start..=main_end,
            stack,
        )
    }
}

/// Return `true` if two item stacks have identical item ID, damage/metadata, and NBT compound.
#[inline]
pub fn items_match(a: &ItemStack, b: &ItemStack) -> bool {
    !a.is_empty()
        && !b.is_empty()
        && a.item_id == b.item_id
        && a.damage == b.damage
        && a.nbt == b.nbt
}

/// Execute a client-side predicted 1.8.9 `Container.slotClick` and return the corresponding
/// `C0EPacketClickWindow` request.
///
/// - Pass `open_container = None` to click inside the player's 45-slot `ContainerPlayer` (`window_id = 0`).
/// - Pass `open_container = Some(container)` to click inside an open container window (`container.window_id`),
///   automatically mirroring any changes to the lower 36 player slots back into `player_inv`.
pub fn click_slot(
    player_inv: &mut PlayerInventory,
    open_container: Option<&mut OpenContainer>,
    slot: i16,
    button: i8,
    mode: ClickMode,
) -> ClickRequest {
    let action_number = player_inv.allocate_action_number();

    match open_container {
        None => {
            let clicked_item = predict_player_click(player_inv, slot, button, mode);
            ClickRequest {
                window_id: PLAYER_WINDOW_ID,
                slot,
                button,
                action_number,
                mode: mode.as_i8(),
                clicked_item,
            }
        }
        Some(container) => {
            let window_id = container.window_id;
            let clicked_item = predict_container_click(player_inv, container, slot, button, mode);
            ClickRequest {
                window_id,
                slot,
                button,
                action_number,
                mode: mode.as_i8(),
                clicked_item,
            }
        }
    }
}

/// Client-side prediction for clicking inside `ContainerPlayer` (`window_id = 0`).
fn predict_player_click(
    player_inv: &mut PlayerInventory,
    slot: i16,
    button: i8,
    mode: ClickMode,
) -> Option<ItemStack> {
    // Container.java lines 99-163: Mode 5 (QuickCraft) is handled first; any other click
    // arriving while a drag gesture is active resets the drag and returns None.
    if mode == ClickMode::QuickCraft {
        let modified = apply_quick_craft(
            &mut player_inv.drag,
            &mut player_inv.slots,
            &mut player_inv.cursor,
            slot,
            button,
            player_inv.is_creative,
            |idx, _existing, stack| is_valid_player_slot_item(idx, stack.item_id),
            |idx, _| player_slot_stack_limit(idx),
        );
        if modified
            .iter()
            .any(|&idx| (SLOT_CRAFT_START..=SLOT_CRAFT_END).contains(&idx))
        {
            player_inv.refresh_craft_result();
        }
        return None;
    }
    if player_inv.drag.is_active() {
        player_inv.drag.reset();
        return None;
    }

    match mode {
        ClickMode::Pickup => {
            if button != 0 && button != 1 {
                return None;
            }
            if slot == SLOT_OUTSIDE {
                handle_outside_drop(&mut player_inv.cursor, button);
                return None;
            }
            if slot < 0 || (slot as usize) >= PLAYER_INV_SLOT_COUNT {
                return None;
            }
            let idx = slot as usize;
            let slot_limit = player_slot_stack_limit(idx);
            let valid_for_cursor = player_inv
                .cursor
                .as_ref()
                .is_some_and(|c| is_valid_player_slot_item(idx, c.item_id));
            let is_craft_result = idx == SLOT_CRAFT_RESULT;
            let before_grid_slot = if (SLOT_CRAFT_START..=SLOT_CRAFT_END).contains(&idx) {
                Some(player_inv.slots[idx].clone())
            } else {
                None
            };

            let (original, took_from_slot) = apply_pickup_on_slot(
                &mut player_inv.slots[idx],
                &mut player_inv.cursor,
                button,
                slot_limit,
                valid_for_cursor,
                is_craft_result,
            );

            if is_craft_result && took_from_slot {
                consume_player_crafting_grid(player_inv);
                player_inv.refresh_craft_result();
            } else if let Some(before) = before_grid_slot
                && player_inv.slots[idx] != before
            {
                player_inv.refresh_craft_result();
            }
            original
        }
        ClickMode::QuickMove => {
            if button != 0 && button != 1 {
                return None;
            }
            if slot == SLOT_OUTSIDE {
                handle_outside_drop(&mut player_inv.cursor, button);
                return None;
            }
            if slot < 0 || (slot as usize) >= PLAYER_INV_SLOT_COUNT {
                return None;
            }
            let idx = slot as usize;
            let first = transfer_player_slot(player_inv, idx)?;
            if idx == SLOT_CRAFT_RESULT {
                consume_player_crafting_grid(player_inv);
                player_inv.refresh_craft_result();
                // Container.java lines 190-192: retrySlotClick while slot 0 still holds
                // the same crafted item and player inventory can accept more.
                let crafted_item_id = first.item_id;
                while player_inv.slots[SLOT_CRAFT_RESULT]
                    .as_ref()
                    .is_some_and(|s| s.item_id == crafted_item_id)
                {
                    if transfer_player_slot(player_inv, SLOT_CRAFT_RESULT).is_none() {
                        break;
                    }
                    consume_player_crafting_grid(player_inv);
                    player_inv.refresh_craft_result();
                }
            } else if (SLOT_CRAFT_START..=SLOT_CRAFT_END).contains(&idx) {
                player_inv.refresh_craft_result();
            }
            Some(first)
        }
        ClickMode::SwapHotbar => {
            // Exact vanilla `Container.java:274-304`: Mode 2 works even when cursor is non-empty,
            // and checks `slot.isItemValid(hotbarStack)` without clamping by `getItemStackLimit()`.
            if !(0..SLOT_HOTBAR_COUNT as i8).contains(&button) {
                return None;
            }
            if slot < 0 || (slot as usize) >= PLAYER_INV_SLOT_COUNT {
                return None;
            }
            let target_idx = slot as usize;
            let hotbar_idx = SLOT_HOTBAR_START + (button as usize);
            if target_idx == hotbar_idx {
                return None;
            }

            let target_is_player_backed = target_idx >= SLOT_ARMOR_START;
            let hotbar_stack = player_inv.slots[hotbar_idx].clone();
            let hotbar_valid_in_target = hotbar_stack
                .as_ref()
                .is_none_or(|s| is_valid_player_slot_item(target_idx, s.item_id));

            let mut took_craft_result = false;
            let mut grid_changed = false;

            if let Some(target_stack) = player_inv.slots[target_idx].clone() {
                if hotbar_stack.is_none() || (target_is_player_backed && hotbar_valid_in_target) {
                    player_inv.slots[hotbar_idx] = Some(target_stack);
                    player_inv.slots[target_idx] = hotbar_stack;
                    took_craft_result = target_idx == SLOT_CRAFT_RESULT;
                    grid_changed = (SLOT_CRAFT_START..=SLOT_CRAFT_END).contains(&target_idx);
                } else if player_inv.first_empty_storage_slot().is_some() {
                    player_inv.slots[hotbar_idx] = Some(target_stack);
                    player_inv.slots[target_idx] = None;
                    if let Some(bumped) = hotbar_stack {
                        player_inv.add_item_stack_to_storage(bumped);
                    }
                    took_craft_result = target_idx == SLOT_CRAFT_RESULT;
                    grid_changed = (SLOT_CRAFT_START..=SLOT_CRAFT_END).contains(&target_idx);
                }
            } else if let Some(h) = hotbar_stack
                && is_valid_player_slot_item(target_idx, h.item_id)
            {
                player_inv.slots[hotbar_idx] = None;
                player_inv.slots[target_idx] = Some(h);
                grid_changed = (SLOT_CRAFT_START..=SLOT_CRAFT_END).contains(&target_idx);
            }

            if took_craft_result {
                consume_player_crafting_grid(player_inv);
                player_inv.refresh_craft_result();
            } else if grid_changed {
                player_inv.refresh_craft_result();
            }
            None
        }
        ClickMode::Clone => {
            // Container.java lines 305-311: middle-click clones clicked slot at full max stack
            // size onto an empty cursor without modifying the clicked slot (Creative mode only).
            if player_inv.is_creative
                && player_inv.cursor.is_none()
                && slot >= 0
                && (slot as usize) < PLAYER_INV_SLOT_COUNT
            {
                if let Some(s) = &player_inv.slots[slot as usize] {
                    let mut cloned = s.clone();
                    cloned.count = cloned.max_stack_size();
                    player_inv.cursor = Some(cloned);
                }
            }
            None
        }
        ClickMode::Throw => {
            if player_inv.cursor.is_some()
                || slot < 0
                || (slot as usize) >= PLAYER_INV_SLOT_COUNT
            {
                return None;
            }
            let idx = slot as usize;
            if idx == SLOT_CRAFT_RESULT {
                // InventoryCraftResult.decrStackSize always takes the entire crafted stack.
                if player_inv.slots[SLOT_CRAFT_RESULT].is_some() {
                    player_inv.slots[SLOT_CRAFT_RESULT] = None;
                    consume_player_crafting_grid(player_inv);
                    player_inv.refresh_craft_result();
                }
            } else {
                let changed = apply_throw_on_slot(&mut player_inv.slots[idx], button, false);
                if changed && (SLOT_CRAFT_START..=SLOT_CRAFT_END).contains(&idx) {
                    player_inv.refresh_craft_result();
                }
            }
            None
        }
        ClickMode::PickupAll => {
            if slot < 0 || (slot as usize) >= PLAYER_INV_SLOT_COUNT {
                return None;
            }
            let clicked_empty = player_inv.slots[slot as usize].is_none();
            if clicked_empty {
                let grid_before = [
                    player_inv.slots[1].clone(),
                    player_inv.slots[2].clone(),
                    player_inv.slots[3].clone(),
                    player_inv.slots[4].clone(),
                ];
                apply_pickup_all(
                    &mut player_inv.slots,
                    &mut player_inv.cursor,
                    button,
                    |idx| idx != SLOT_CRAFT_RESULT,
                    |_| false,
                );
                if player_inv.slots[SLOT_CRAFT_START..=SLOT_CRAFT_END] != grid_before {
                    player_inv.refresh_craft_result();
                }
            }
            None
        }
        ClickMode::QuickCraft => unreachable!("handled above"),
    }
}

/// Client-side prediction for clicking inside an `OpenContainer` (`window_id > 0`).
fn predict_container_click(
    player_inv: &mut PlayerInventory,
    container: &mut OpenContainer,
    slot: i16,
    button: i8,
    mode: ClickMode,
) -> Option<ItemStack> {
    container.ensure_player_slots_allocated();
    let total = container.slots.len();

    // Container.java lines 99-163: Mode 5 (QuickCraft) is handled first; any other click
    // arriving while a drag gesture is active resets the drag and returns None.
    if mode == ClickMode::QuickCraft {
        let window_type = container.window_type.clone();
        let slot_count = container.slot_count;
        let horse_can_wear_armor = container.horse_can_wear_armor;
        let modified = apply_quick_craft(
            &mut container.drag,
            &mut container.slots,
            &mut player_inv.cursor,
            slot,
            button,
            player_inv.is_creative,
            |idx, existing, stack| {
                container_slot_item_valid(
                    &window_type,
                    slot_count,
                    idx,
                    existing.is_some(),
                    horse_can_wear_armor,
                    stack,
                )
            },
            |idx, stack| container_slot_stack_limit(&window_type, slot_count, idx, stack),
        );
        if container.window_type == WINDOW_TYPE_CRAFTING_TABLE
            && modified.iter().any(|&idx| (1..=9).contains(&idx))
        {
            container.refresh_craft_result();
        }
        container.sync_to_player(player_inv);
        return None;
    }
    if container.drag.is_active() {
        container.drag.reset();
        return None;
    }

    let result = match mode {
        ClickMode::Pickup => {
            if button != 0 && button != 1 {
                return None;
            }
            if slot == SLOT_OUTSIDE {
                handle_outside_drop(&mut player_inv.cursor, button);
                return None;
            }
            if slot < 0 || (slot as usize) >= total {
                return None;
            }
            let idx = slot as usize;
            if container.window_type == WINDOW_TYPE_ANVIL
                && idx == 2
                && !container.anvil_can_take
            {
                return None;
            }
            let (valid_for_cursor, slot_limit) = match player_inv.cursor.as_ref() {
                Some(c) => (
                    container.is_item_valid(idx, c),
                    container.slot_stack_limit(idx, c),
                ),
                None => (true, 64),
            };
            let is_craft_result = container.is_craft_result_slot(idx);
            let full_stack_decr = container.is_full_stack_decr_slot(idx);
            let before_grid_slot = if container.is_craft_grid_slot(idx) {
                Some(container.slots[idx].clone())
            } else {
                None
            };

            let (original, took_from_slot) = apply_pickup_on_slot(
                &mut container.slots[idx],
                &mut player_inv.cursor,
                button,
                slot_limit,
                valid_for_cursor,
                full_stack_decr,
            );

            if is_craft_result && took_from_slot {
                consume_workbench_crafting_grid(container);
                container.refresh_craft_result();
            } else if let Some(before) = before_grid_slot
                && container.slots[idx] != before
            {
                container.refresh_craft_result();
            }
            original
        }
        ClickMode::QuickMove => {
            if button != 0 && button != 1 {
                return None;
            }
            if slot == SLOT_OUTSIDE {
                handle_outside_drop(&mut player_inv.cursor, button);
                return None;
            }
            if slot < 0 || (slot as usize) >= total {
                return None;
            }
            let idx = slot as usize;
            if container.window_type == WINDOW_TYPE_ANVIL
                && idx == 2
                && !container.anvil_can_take
            {
                return None;
            }
            let first = transfer_container_slot(container, idx);
            if let Some(first_stack) = first {
                if container.is_craft_result_slot(idx) {
                    consume_workbench_crafting_grid(container);
                    container.refresh_craft_result();
                    // Container.java lines 190-192: retrySlotClick while the output slot
                    // still produces the same item and player inventory has space.
                    let crafted_item_id = first_stack.item_id;
                    while container.slots[idx]
                        .as_ref()
                        .is_some_and(|s| s.item_id == crafted_item_id)
                    {
                        if transfer_container_slot(container, idx).is_none() {
                            break;
                        }
                        consume_workbench_crafting_grid(container);
                        container.refresh_craft_result();
                    }
                } else if container.is_craft_grid_slot(idx) {
                    container.refresh_craft_result();
                }
                Some(first_stack)
            } else {
                None
            }
        }
        ClickMode::SwapHotbar => {
            // Exact vanilla `Container.java:274-304`: Mode 2 works even when cursor is non-empty,
            // and checks `slot.isItemValid(hotbarStack)` without clamping by `getItemStackLimit()`.
            if !(0..SLOT_HOTBAR_COUNT as i8).contains(&button) {
                return None;
            }
            if slot < 0 || (slot as usize) >= total {
                return None;
            }
            let target_idx = slot as usize;
            if container.window_type == WINDOW_TYPE_ANVIL
                && target_idx == 2
                && !container.anvil_can_take
            {
                return None;
            }
            let hotbar_idx = container.hotbar_slot_index(button as usize);
            if target_idx == hotbar_idx || hotbar_idx >= total {
                return None;
            }

            let target_in_player_inv = container.is_player_slot(target_idx);
            let hotbar_stack = container.slots[hotbar_idx].clone();
            let hotbar_valid_in_target = hotbar_stack
                .as_ref()
                .is_none_or(|s| container.is_item_valid(target_idx, s));

            let mut took_craft_result = false;
            let mut grid_changed = false;

            if let Some(target_stack) = container.slots[target_idx].clone() {
                if hotbar_stack.is_none() || (target_in_player_inv && hotbar_valid_in_target) {
                    container.slots[hotbar_idx] = Some(target_stack);
                    container.slots[target_idx] = hotbar_stack;
                    took_craft_result = container.is_craft_result_slot(target_idx);
                    grid_changed = container.is_craft_grid_slot(target_idx);
                } else if container.first_empty_player_slot().is_some() {
                    // Matches Container.java lines 278-295: pressing 1-9 on an occupied
                    // container slot with an occupied hotbar slot bumps the hotbar
                    // item into the player inventory via addItemStackToInventory.
                    container.slots[hotbar_idx] = Some(target_stack);
                    container.slots[target_idx] = None;
                    if let Some(bumped) = hotbar_stack {
                        container.add_item_stack_to_player_storage(bumped);
                    }
                    took_craft_result = container.is_craft_result_slot(target_idx);
                    grid_changed = container.is_craft_grid_slot(target_idx);
                }
            } else if let Some(h) = hotbar_stack
                && hotbar_valid_in_target
            {
                container.slots[hotbar_idx] = None;
                container.slots[target_idx] = Some(h);
                grid_changed = container.is_craft_grid_slot(target_idx);
            }

            if took_craft_result {
                consume_workbench_crafting_grid(container);
                container.refresh_craft_result();
            } else if grid_changed {
                container.refresh_craft_result();
            }
            None
        }
        ClickMode::Clone => {
            // Container.java lines 305-311: middle-click clones clicked slot at full max stack
            // size onto an empty cursor without modifying the clicked slot (Creative mode only).
            if player_inv.is_creative
                && player_inv.cursor.is_none()
                && slot >= 0
                && (slot as usize) < total
            {
                if let Some(s) = &container.slots[slot as usize] {
                    let mut cloned = s.clone();
                    cloned.count = cloned.max_stack_size();
                    player_inv.cursor = Some(cloned);
                }
            }
            None
        }
        ClickMode::Throw => {
            if player_inv.cursor.is_some() || slot < 0 || (slot as usize) >= total {
                return None;
            }
            let idx = slot as usize;
            if container.window_type == WINDOW_TYPE_ANVIL
                && idx == 2
                && !container.anvil_can_take
            {
                return None;
            }
            if container.is_craft_result_slot(idx) {
                if container.slots[idx].is_some() {
                    container.slots[idx] = None;
                    consume_workbench_crafting_grid(container);
                    container.refresh_craft_result();
                }
            } else {
                let full_stack_decr = container.is_full_stack_decr_slot(idx);
                let changed =
                    apply_throw_on_slot(&mut container.slots[idx], button, full_stack_decr);
                if changed && container.is_craft_grid_slot(idx) {
                    container.refresh_craft_result();
                }
            }
            None
        }
        ClickMode::PickupAll => {
            if slot < 0 || (slot as usize) >= total {
                return None;
            }
            // Exact vanilla `Container.java:322`: `!slot.getHasStack() || !slot.canTakeStack(player)`
            let clicked_empty_or_untakeable = container.slots[slot as usize].is_none()
                || (container.window_type == WINDOW_TYPE_ANVIL
                    && slot == 2
                    && !container.anvil_can_take);
            if clicked_empty_or_untakeable {
                let is_workbench = container.window_type == WINDOW_TYPE_CRAFTING_TABLE;
                let is_anvil = container.window_type == WINDOW_TYPE_ANVIL;
                let is_villager = container.window_type == WINDOW_TYPE_VILLAGER;
                let is_brewing_stand = container.window_type == WINDOW_TYPE_BREWING_STAND;
                let slot_count = container.slot_count;
                let anvil_can_take = container.anvil_can_take;
                let grid_before = if is_workbench && container.slots.len() >= 10 {
                    Some(container.slots[1..=9].to_vec())
                } else {
                    None
                };
                // Exact vanilla `Container.java:332, 353` (server `:327, 348`):
                // Only `ContainerPlayer` and `ContainerWorkbench` override `canMergeSlot`
                // (excluding craft output slot 0). `ContainerRepair` and `ContainerMerchant`
                // inherit `canMergeSlot == true`; Anvil slot 2 is still gated by `canTakeStack`.
                apply_pickup_all(
                    &mut container.slots,
                    &mut player_inv.cursor,
                    button,
                    |idx| {
                        !(is_workbench && idx == 0)
                            && !(is_anvil && idx == 2 && !anvil_can_take)
                    },
                    |idx| {
                        ((is_anvil || is_villager) && idx == 2)
                            || (is_brewing_stand && idx < slot_count)
                    },
                );
                if let Some(before) = grid_before
                    && container.slots[1..=9] != before[..]
                {
                    container.refresh_craft_result();
                }
            }
            None
        }
        ClickMode::QuickCraft => unreachable!("handled above"),
    };

    container.sync_to_player(player_inv);
    result
}

/// Standalone `isItemValid` helper for open containers (avoids borrow conflicts with `container.slots`).
fn container_slot_item_valid(
    window_type: &str,
    slot_count: usize,
    slot_idx: usize,
    slot_occupied: bool,
    horse_can_wear_armor: bool,
    stack: &ItemStack,
) -> bool {
    if slot_idx >= slot_count {
        return true;
    }
    match window_type {
        WINDOW_TYPE_CRAFTING_TABLE => slot_idx != 0,
        WINDOW_TYPE_FURNACE => match slot_idx {
            0 => true,
            1 => is_furnace_fuel(stack) || stack.item_id == ITEM_ID_BUCKET,
            2 => false,
            _ => true,
        },
        WINDOW_TYPE_ANVIL | WINDOW_TYPE_VILLAGER => slot_idx != 2,
        WINDOW_TYPE_ENCHANTING_TABLE => match slot_idx {
            1 => stack.item_id == 351 && stack.damage == 4,
            _ => true,
        },
        WINDOW_TYPE_BEACON => slot_idx != 0 || matches!(stack.item_id, 388 | 264 | 266 | 265),
        WINDOW_TYPE_BREWING_STAND => match slot_idx {
            0..=2 => matches!(stack.item_id, 373 | 374),
            3 => is_potion_ingredient(stack),
            _ => true,
        },
        WINDOW_TYPE_HORSE => match slot_idx {
            // ContainerHorseInventory.java:21: saddle && !this.getHasStack()
            0 => stack.item_id == 329 && !slot_occupied,
            // ContainerHorseInventory.java:26-28: horse.canWearArmor() && EntityHorse.isArmorItem(item)
            1 => horse_can_wear_armor && matches!(stack.item_id, 417..=419),
            _ => true, // Chested donkey/mule slots 2..slot_count
        },
        _ => true,
    }
}

/// Standalone `getItemStackLimit` helper for open containers (avoids borrow conflicts with `container.slots`).
fn container_slot_stack_limit(
    window_type: &str,
    slot_count: usize,
    slot_idx: usize,
    stack: &ItemStack,
) -> u8 {
    if slot_idx >= slot_count {
        return 64;
    }
    match window_type {
        WINDOW_TYPE_FURNACE if slot_idx == 1 && stack.item_id == ITEM_ID_BUCKET => 1,
        WINDOW_TYPE_ENCHANTING_TABLE if slot_idx == 0 => 1,
        WINDOW_TYPE_BEACON if slot_idx == 0 => 1,
        WINDOW_TYPE_BREWING_STAND if (0..=2).contains(&slot_idx) => 1,
        WINDOW_TYPE_HORSE if (0..=1).contains(&slot_idx) => 1,
        _ => 64,
    }
}

/// Execute vanilla 1.8.9 `Container.slotClick` Mode 5 (`QuickCraft` drag-split).
///
/// Matches `Container.java` lines 99–161 verbatim:
/// - `button & 3 == 0` (`button = 0/4/8`): start drag (`drag_mode = (button >> 2) & 3`)
/// - `button & 3 == 1` (`button = 1/5/9`): add `slot` to `drag_slots`
/// - `button & 3 == 2` (`button = 2/6/10`): commit distribution (even split for mode `0`,
///   1-per-slot for mode `1`, full max stack for mode `2`) and reset drag state.
///
/// Returns the list of slot indices modified when a drag commits (`drag_event == 2`), or empty.
fn apply_quick_craft<V, L>(
    drag: &mut QuickCraftState,
    slots: &mut [Option<ItemStack>],
    cursor: &mut Option<ItemStack>,
    slot: i16,
    button: i8,
    is_creative: bool,
    is_item_valid: V,
    slot_limit_fn: L,
) -> Vec<usize>
where
    V: Fn(usize, &Option<ItemStack>, &ItemStack) -> bool,
    L: Fn(usize, &ItemStack) -> u8,
{
    let prev_event = drag.drag_event;
    drag.drag_event = get_drag_event(button);

    if (prev_event != 1 || drag.drag_event != 2) && prev_event != drag.drag_event {
        drag.reset();
        return Vec::new();
    }

    let Some(cursor_stack) = cursor.as_ref() else {
        drag.reset();
        return Vec::new();
    };

    if drag.drag_event == 0 {
        drag.drag_mode = extract_drag_mode(button);
        if is_valid_drag_mode(drag.drag_mode, is_creative) {
            drag.drag_event = 1;
            drag.drag_slots.clear();
        } else {
            drag.reset();
        }
        return Vec::new();
    }

    if drag.drag_event == 1 {
        if slot >= 0 && (slot as usize) < slots.len() {
            let idx = slot as usize;
            if can_add_item_to_slot(&slots[idx], cursor_stack, true)
                && is_item_valid(idx, &slots[idx], cursor_stack)
                && usize::from(cursor_stack.count) > drag.drag_slots.len()
                && !drag.drag_slots.contains(&idx)
            {
                drag.drag_slots.push(idx);
            }
        }
        return Vec::new();
    }

    if drag.drag_event == 2 {
        let mut modified = Vec::new();
        if !drag.drag_slots.is_empty() && is_valid_drag_mode(drag.drag_mode, is_creative) {
            let cursor_orig = cursor_stack.clone();
            let mut remaining = i32::from(cursor_orig.count);
            let num_slots = drag.drag_slots.len();
            let drag_mode = drag.drag_mode;

            for &idx in &drag.drag_slots {
                if idx < slots.len()
                    && can_add_item_to_slot(&slots[idx], &cursor_orig, true)
                    && is_item_valid(idx, &slots[idx], &cursor_orig)
                    && usize::from(cursor_orig.count) >= num_slots
                {
                    let existing_count = slots[idx].as_ref().map_or(0u8, |s| s.count);
                    let computed = compute_stack_size(
                        num_slots,
                        drag_mode,
                        cursor_orig.count,
                        cursor_orig.max_stack_size(),
                        existing_count,
                    );
                    let max_allowed = u16::from(
                        cursor_orig
                            .max_stack_size()
                            .min(slot_limit_fn(idx, &cursor_orig)),
                    );
                    let new_count = computed.min(max_allowed) as u8;
                    remaining -= i32::from(new_count) - i32::from(existing_count);

                    let mut placed = cursor_orig.clone();
                    placed.count = new_count;
                    slots[idx] = Some(placed);
                    modified.push(idx);
                }
            }

            if remaining <= 0 {
                *cursor = None;
            } else {
                let mut updated = cursor_orig;
                updated.count = remaining as u8;
                *cursor = Some(updated);
            }
        }

        drag.reset();
        return modified;
    }

    drag.reset();
    Vec::new()
}

/// Decrement every occupied slot in `grid_range` by 1 and leave remaining items
/// (e.g. empty buckets `325`, cloned written book `387`, duplicated patterned banner `425`),
/// matching `SlotCrafting.onPickupFromSlot` + `CraftingManager.func_180303_b` verbatim.
fn consume_crafting_grid(
    slots: &mut [Option<ItemStack>],
    grid_width: usize,
    grid_height: usize,
    grid_range: RangeInclusive<usize>,
    hotbar_range: RangeInclusive<usize>,
    main_range: RangeInclusive<usize>,
) {
    let start = *grid_range.start();
    let end = *grid_range.end();
    if end >= slots.len() {
        return;
    }
    let remainders = crafting_manager().remaining_items(
        grid_width,
        grid_height,
        &slots[start..=end],
    );

    for (offset, idx) in grid_range.enumerate() {
        if let Some(stack) = slots.get_mut(idx).and_then(|s| s.as_mut()) {
            stack.count = stack.count.saturating_sub(1);
            if stack.count == 0 {
                slots[idx] = None;
            }
        }
        if let Some(rem) = remainders.get(offset).and_then(Clone::clone) {
            if slots[idx].is_none() {
                slots[idx] = Some(rem);
            } else {
                // SlotCrafting.java line 112: if grid slot still has items, place container/remaining
                // item into player inventory.
                add_item_stack_to_player_slots(slots, hotbar_range.clone(), main_range.clone(), rem);
            }
        }
    }
}

/// Consume 1 item from each occupied 2x2 crafting grid slot (`1..=4`) in `ContainerPlayer`.
fn consume_player_crafting_grid(player_inv: &mut PlayerInventory) {
    consume_crafting_grid(
        &mut player_inv.slots,
        2,
        2,
        SLOT_CRAFT_START..=SLOT_CRAFT_END,
        SLOT_HOTBAR_START..=SLOT_HOTBAR_END,
        SLOT_MAIN_START..=SLOT_MAIN_END,
    );
}

/// Consume 1 item from each occupied 3x3 crafting grid slot (`1..=9`) in `ContainerWorkbench`.
fn consume_workbench_crafting_grid(container: &mut OpenContainer) {
    if container.window_type != WINDOW_TYPE_CRAFTING_TABLE || container.slots.len() < 10 {
        return;
    }
    let main_start = container.slot_count;
    let main_end = main_start + SLOT_MAIN_COUNT - 1;
    let hotbar_start = main_start + SLOT_MAIN_COUNT;
    let hotbar_end = hotbar_start + SLOT_HOTBAR_COUNT - 1;
    consume_crafting_grid(
        &mut container.slots,
        3,
        3,
        1..=9,
        hotbar_start..=hotbar_end,
        main_start..=main_end,
    );
}

/// Handle `Pickup` / `QuickMove` click outside the window (`slot == -999`):
/// left (`button == 0`) drops all, right (`button == 1`) drops 1.
fn handle_outside_drop(cursor: &mut Option<ItemStack>, button: i8) {
    if let Some(c) = cursor.as_mut() {
        if button == 0 {
            *cursor = None;
        } else if button == 1 {
            c.count = c.count.saturating_sub(1);
            if c.count == 0 {
                *cursor = None;
            }
        }
    }
}

/// Apply vanilla `Container.slotClick` Mode 0 (`Pickup`) to a single slot and cursor.
///
/// Returns `(original_before_click, took_from_slot)`.
/// When `full_stack_decr` is `true`, taking with an empty cursor always removes the full stack
/// even on right-click (matching `InventoryCraftResult.decrStackSize`, `InventoryMerchant` slot 2,
/// and `TileEntityBrewingStand.decrStackSize` lines 206–214).
fn apply_pickup_on_slot(
    slot_stack: &mut Option<ItemStack>,
    cursor: &mut Option<ItemStack>,
    button: i8,
    slot_limit: u8,
    is_valid_for_cursor: bool,
    full_stack_decr: bool,
) -> (Option<ItemStack>, bool) {
    let original = slot_stack.clone();
    let mut took_from_slot = false;

    match (slot_stack.as_mut(), cursor.as_mut()) {
        // Slot empty, cursor has item -> place all (left) or 1 (right).
        (None, Some(c)) => {
            if is_valid_for_cursor {
                let place = if button == 0 { c.count } else { 1 }.min(slot_limit);
                if place > 0 && c.count >= place {
                    let mut placed = c.clone();
                    placed.count = place;
                    *slot_stack = Some(placed);
                    c.count -= place;
                    if c.count == 0 {
                        *cursor = None;
                    }
                }
            }
        }
        // Slot has item, cursor empty -> take all (left or full-stack decrStackSize) or ceil(count / 2) (right).
        (Some(s), None) => {
            let take = if button == 0 || full_stack_decr {
                s.count
            } else {
                s.count.div_ceil(2)
            };
            let mut picked = s.clone();
            picked.count = take;
            *cursor = Some(picked);
            s.count -= take;
            if s.count == 0 {
                *slot_stack = None;
            }
            took_from_slot = take > 0;
        }
        // Both slot and cursor have items.
        (Some(s), Some(c)) => {
            if is_valid_for_cursor {
                if items_match(s, c) {
                    let max_allowed = s.max_stack_size().min(slot_limit);
                    let space = max_allowed.saturating_sub(s.count);
                    let want = if button == 0 { c.count } else { 1 };
                    let moved = want.min(space);
                    s.count += moved;
                    c.count -= moved;
                    if c.count == 0 {
                        *cursor = None;
                    }
                } else if c.count <= slot_limit {
                    std::mem::swap(s, c);
                }
            } else if items_match(s, c)
                && c.max_stack_size() > 1
                && u16::from(s.count) + u16::from(c.count) <= u16::from(c.max_stack_size())
            {
                // Output slot (e.g. crafting/furnace result): pick up matching stack into cursor.
                c.count += s.count;
                *slot_stack = None;
                took_from_slot = true;
            }
        }
        (None, None) => {}
    }

    (original, took_from_slot)
}

/// Apply vanilla `Container.slotClick` Mode 4 (`Throw`): `button == 0` drops 1 (or the entire
/// stack when `full_stack_decr` is `true`, matching `TileEntityBrewingStand.java:206-214`),
/// and any non-zero button (e.g. `1` / `Ctrl+Q`) drops the full stack (`Container.java:315`).
/// Returns `true` if the slot was modified.
fn apply_throw_on_slot(
    slot_stack: &mut Option<ItemStack>,
    button: i8,
    full_stack_decr: bool,
) -> bool {
    if let Some(s) = slot_stack.as_mut() {
        if button == 0 && !full_stack_decr {
            s.count = s.count.saturating_sub(1);
            if s.count == 0 {
                *slot_stack = None;
            }
        } else {
            *slot_stack = None;
        }
        return true;
    }
    false
}

/// Apply vanilla `Container.slotClick` Mode 6 (`PickupAll`): gather matching items from slots into cursor.
fn apply_pickup_all<F, D>(
    slots: &mut [Option<ItemStack>],
    cursor: &mut Option<ItemStack>,
    button: i8,
    can_merge_slot: F,
    full_stack_decr: D,
) where
    F: Fn(usize) -> bool,
    D: Fn(usize) -> bool,
{
    let Some(c) = cursor.as_mut() else {
        return;
    };
    let max_stack = c.max_stack_size();
    if c.count >= max_stack {
        return;
    }

    let len = slots.len();
    for pass in 0..2 {
        let indices: Box<dyn Iterator<Item = usize>> = if button == 0 {
            Box::new(0..len)
        } else {
            Box::new((0..len).rev())
        };
        for idx in indices {
            if c.count >= max_stack {
                return;
            }
            if !can_merge_slot(idx) {
                continue;
            }
            if let Some(s) = slots[idx].as_mut()
                && items_match(s, c)
                && s.count <= max_stack
                && (pass != 0 || s.count != s.max_stack_size())
            {
                let take = (max_stack - c.count).min(s.count);
                c.count += take;
                if full_stack_decr(idx) {
                    slots[idx] = None;
                } else {
                    s.count -= take;
                    if s.count == 0 {
                        slots[idx] = None;
                    }
                }
            }
        }
    }
}

/// Vanilla `Container.mergeItemStack(stack, start, end, reverse)`:
/// Pass 1 merges into existing partial stacks of the same item; Pass 2 fills empty slots.
///
/// Returns `true` if at least one item was transferred.
fn merge_item_stack(
    slots: &mut [Option<ItemStack>],
    stack: &mut ItemStack,
    start: usize,
    end: usize,
    reverse: bool,
    slot_limit_fn: impl Fn(usize) -> u8,
) -> bool {
    if start >= end || end > slots.len() || stack.is_empty() {
        return false;
    }

    let mut moved_any = false;
    let max_stack = stack.max_stack_size();

    // Pass 1: merge into existing matching stacks (only for stackable items).
    if max_stack > 1 {
        let mut idx = if reverse { end - 1 } else { start };
        loop {
            if stack.count == 0 {
                break;
            }
            if let Some(existing) = slots[idx].as_mut()
                && items_match(existing, stack)
            {
                let limit = max_stack.min(slot_limit_fn(idx));
                let space = limit.saturating_sub(existing.count);
                if space > 0 {
                    let transfer = stack.count.min(space);
                    existing.count += transfer;
                    stack.count -= transfer;
                    moved_any = true;
                }
            }

            if reverse {
                if idx == start {
                    break;
                }
                idx -= 1;
            } else {
                idx += 1;
                if idx >= end {
                    break;
                }
            }
        }
    }

    // Pass 2: place remaining items into the first empty slot in range.
    if stack.count > 0 {
        let mut idx = if reverse { end - 1 } else { start };
        loop {
            if slots[idx].is_none() {
                let limit = max_stack.min(slot_limit_fn(idx));
                let transfer = stack.count.min(limit);
                if transfer > 0 {
                    let mut placed = stack.clone();
                    placed.count = transfer;
                    slots[idx] = Some(placed);
                    stack.count -= transfer;
                    moved_any = true;
                    // Container.java lines 452-458: Pass 2 breaks unconditionally after
                    // placing into the first empty slot (e.g. Brewing Stand limit=1 slots).
                    break;
                }
            }

            if reverse {
                if idx == start {
                    break;
                }
                idx -= 1;
            } else {
                idx += 1;
                if idx >= end {
                    break;
                }
            }
        }
    }

    moved_any
}

/// Vanilla `ContainerPlayer.transferStackInSlot(slot_idx)`.
fn transfer_player_slot(player_inv: &mut PlayerInventory, slot_idx: usize) -> Option<ItemStack> {
    let mut moving = player_inv.slots[slot_idx].clone()?;
    let original = moving.clone();

    let moved = if slot_idx == SLOT_CRAFT_RESULT {
        merge_item_stack(
            &mut player_inv.slots,
            &mut moving,
            SLOT_MAIN_START,
            PLAYER_INV_SLOT_COUNT,
            true,
            player_slot_stack_limit,
        )
    } else if (SLOT_CRAFT_START..=SLOT_CRAFT_END).contains(&slot_idx)
        || (SLOT_ARMOR_START..=SLOT_ARMOR_END).contains(&slot_idx)
    {
        merge_item_stack(
            &mut player_inv.slots,
            &mut moving,
            SLOT_MAIN_START,
            PLAYER_INV_SLOT_COUNT,
            false,
            player_slot_stack_limit,
        )
    } else if let Some(armor_slot) = armor_slot_for_item(original.item_id)
        && player_inv.slots[armor_slot].is_none()
    {
        merge_item_stack(
            &mut player_inv.slots,
            &mut moving,
            armor_slot,
            armor_slot + 1,
            false,
            player_slot_stack_limit,
        )
    } else if (SLOT_MAIN_START..=SLOT_MAIN_END).contains(&slot_idx) {
        merge_item_stack(
            &mut player_inv.slots,
            &mut moving,
            SLOT_HOTBAR_START,
            SLOT_HOTBAR_END + 1,
            false,
            player_slot_stack_limit,
        )
    } else if (SLOT_HOTBAR_START..=SLOT_HOTBAR_END).contains(&slot_idx) {
        merge_item_stack(
            &mut player_inv.slots,
            &mut moving,
            SLOT_MAIN_START,
            SLOT_MAIN_END + 1,
            false,
            player_slot_stack_limit,
        )
    } else {
        merge_item_stack(
            &mut player_inv.slots,
            &mut moving,
            SLOT_MAIN_START,
            PLAYER_INV_SLOT_COUNT,
            false,
            player_slot_stack_limit,
        )
    };

    if !moved || moving.count == original.count {
        return None;
    }

    if moving.count == 0 {
        player_inv.slots[slot_idx] = None;
    } else {
        player_inv.slots[slot_idx] = Some(moving);
    }

    Some(original)
}

/// Vanilla `transferStackInSlot` for open containers (chest, double chest, ender chest,
/// crafting table, furnace, anvil, etc.).
fn transfer_container_slot(container: &mut OpenContainer, slot_idx: usize) -> Option<ItemStack> {
    let mut moving = container.slots[slot_idx].clone()?;
    let original = moving.clone();
    let n = container.slot_count;
    let total = container.slots.len();
    let main_end = (n + SLOT_MAIN_COUNT).min(total);

    let moved = match container.window_type.as_str() {
        WINDOW_TYPE_CRAFTING_TABLE => {
            if slot_idx == 0 {
                merge_item_stack(&mut container.slots, &mut moving, n, total, true, |_| 64)
            } else if slot_idx < n {
                merge_item_stack(&mut container.slots, &mut moving, n, total, false, |_| 64)
            } else if slot_idx < main_end {
                merge_item_stack(
                    &mut container.slots,
                    &mut moving,
                    main_end,
                    total,
                    false,
                    |_| 64,
                )
            } else {
                merge_item_stack(&mut container.slots, &mut moving, n, main_end, false, |_| {
                    64
                })
            }
        }
        WINDOW_TYPE_FURNACE => {
            // ContainerFurnace.java lines 85-109:
            // - Output (2) -> player inv 3..39 reverse
            // - Input (0) / Fuel (1) -> player inv 3..39 forward
            // - Player inv (3..39): smeltable -> slot 0, else fuel -> slot 1, else main <-> hotbar
            if slot_idx == 2 {
                merge_item_stack(&mut container.slots, &mut moving, n, total, true, |_| 64)
            } else if slot_idx < n {
                merge_item_stack(&mut container.slots, &mut moving, n, total, false, |_| 64)
            } else if smelting_result(&moving).is_some() {
                merge_item_stack(&mut container.slots, &mut moving, 0, 1.min(n), false, |_| 64)
            } else if is_furnace_fuel(&moving) {
                merge_item_stack(&mut container.slots, &mut moving, 1, 2.min(n), false, |_| 64)
            } else if slot_idx < main_end {
                merge_item_stack(
                    &mut container.slots,
                    &mut moving,
                    main_end,
                    total,
                    false,
                    |_| 64,
                )
            } else {
                merge_item_stack(&mut container.slots, &mut moving, n, main_end, false, |_| {
                    64
                })
            }
        }
        WINDOW_TYPE_ANVIL => {
            // ContainerRepair.java lines 321-333
            if slot_idx == 2 {
                merge_item_stack(&mut container.slots, &mut moving, n, total, true, |_| 64)
            } else if slot_idx < n {
                merge_item_stack(&mut container.slots, &mut moving, n, total, false, |_| 64)
            } else {
                merge_item_stack(&mut container.slots, &mut moving, 0, 2.min(n), false, |_| {
                    64
                })
            }
        }
        WINDOW_TYPE_VILLAGER => {
            // ContainerMerchant.java lines 73-89
            if slot_idx == 2 {
                merge_item_stack(&mut container.slots, &mut moving, n, total, true, |_| 64)
            } else if slot_idx < n {
                merge_item_stack(&mut container.slots, &mut moving, n, total, false, |_| 64)
            } else if slot_idx < main_end {
                merge_item_stack(
                    &mut container.slots,
                    &mut moving,
                    main_end,
                    total,
                    false,
                    |_| 64,
                )
            } else {
                merge_item_stack(&mut container.slots, &mut moving, n, main_end, false, |_| {
                    64
                })
            }
        }
        WINDOW_TYPE_ENCHANTING_TABLE => {
            // ContainerEnchantment.java lines 278-302
            if slot_idx == 0 || slot_idx == 1 {
                merge_item_stack(&mut container.slots, &mut moving, n, total, true, |_| 64)
            } else if moving.item_id == 351 && moving.damage == 4 {
                merge_item_stack(&mut container.slots, &mut moving, 1, 2.min(n), true, |_| 64)
            } else if container.slots.first().is_some_and(Option::is_none) && moving.count >= 1 {
                // ContainerEnchantment.java lines 295-301:
                // stackSize == 1 with NBT copies full stack (preserving NBT); otherwise creates
                // fresh 1-count stack with same item & metadata and decrements stackSize.
                if moving.nbt.is_some() && moving.count == 1 {
                    container.slots[0] = Some(moving.clone());
                    moving.count = 0;
                } else {
                    container.slots[0] = Some(ItemStack::new(moving.item_id, 1, moving.damage));
                    moving.count -= 1;
                }
                true
            } else {
                false
            }
        }
        WINDOW_TYPE_BEACON => {
            // ContainerBeacon.java lines 66-86
            if slot_idx == 0 {
                merge_item_stack(&mut container.slots, &mut moving, n, total, true, |_| 64)
            } else if container.slots.first().is_some_and(Option::is_none)
                && matches!(moving.item_id, 388 | 264 | 266 | 265)
                && moving.count == 1
            {
                merge_item_stack(&mut container.slots, &mut moving, 0, 1.min(n), false, |_| 1)
            } else if slot_idx < main_end {
                merge_item_stack(
                    &mut container.slots,
                    &mut moving,
                    main_end,
                    total,
                    false,
                    |_| 64,
                )
            } else {
                merge_item_stack(&mut container.slots, &mut moving, n, main_end, false, |_| {
                    64
                })
            }
        }
        WINDOW_TYPE_BREWING_STAND => {
            // ContainerBrewingStand.java lines 69-95:
            // - Brewing slots (0..=3) -> player inv (4..40) reverse
            // - Player inv: if slot 3 is EMPTY and item is a valid potion ingredient -> slot 3
            // - Else if potion/glass bottle (373/374) -> bottle slots 0..3
            // - Else main <-> hotbar
            if slot_idx < n {
                merge_item_stack(&mut container.slots, &mut moving, n, total, true, |_| 64)
            } else if n >= 4
                && container.slots.get(3).is_some_and(Option::is_none)
                && is_potion_ingredient(&moving)
            {
                merge_item_stack(&mut container.slots, &mut moving, 3, 4, false, |_| 64)
            } else if matches!(original.item_id, 373 | 374) {
                // Vanilla `Container.mergeItemStack` uses `stack.getMaxStackSize()`, ignoring `slot.getSlotStackLimit()`!
                merge_item_stack(&mut container.slots, &mut moving, 0, 3.min(n), false, |_| 64)
            } else if slot_idx < main_end {
                merge_item_stack(
                    &mut container.slots,
                    &mut moving,
                    main_end,
                    total,
                    false,
                    |_| 64,
                )
            } else {
                merge_item_stack(&mut container.slots, &mut moving, n, main_end, false, |_| {
                    64
                })
            }
        }
        WINDOW_TYPE_HORSE => {
            // ContainerHorseInventory.java lines 66-80:
            // - Horse container slots (0..n) -> player inventory (n..total) reverse
            // - Horse armor (417..=419) -> slot 1 if empty
            // - Saddle (329) -> slot 0 if empty
            // - Chested horse slots (2..n) when n > 2
            if slot_idx < n {
                merge_item_stack(&mut container.slots, &mut moving, n, total, true, |_| 64)
            } else if n > 1
                && container.horse_can_wear_armor
                && matches!(moving.item_id, 417..=419)
                && container.slots.get(1).is_some_and(Option::is_none)
            {
                merge_item_stack(&mut container.slots, &mut moving, 1, 2, false, |_| 1)
            } else if n > 0
                && moving.item_id == 329
                && container.slots.first().is_some_and(Option::is_none)
            {
                merge_item_stack(&mut container.slots, &mut moving, 0, 1, false, |_| 1)
            } else if n > 2 {
                merge_item_stack(&mut container.slots, &mut moving, 2, n, false, |_| 64)
            } else {
                false
            }
        }
        // Chest, double chest, ender chest, dispenser, dropper, hopper, generic container:
        // ContainerChest.transferStackInSlot (lines 45-51)
        _ => {
            if slot_idx < n {
                merge_item_stack(&mut container.slots, &mut moving, n, total, true, |_| 64)
            } else {
                merge_item_stack(&mut container.slots, &mut moving, 0, n, false, |_| 64)
            }
        }
    };

    if !moved || moving.count == original.count {
        return None;
    }

    if moving.count == 0 {
        container.slots[slot_idx] = None;
    } else {
        container.slots[slot_idx] = Some(moving);
    }

    Some(original)
}

#[cfg(test)]
mod tests {
    use valkyria_nbt::{NbtCompound, NbtTag};

    use super::*;
    use crate::player_inv::{
        SLOT_ARMOR_BOOTS, SLOT_ARMOR_CHESTPLATE, SLOT_ARMOR_HELMET, SLOT_ARMOR_LEGGINGS,
    };

    #[test]
    fn click_mode_wire_values_match_c0e() {
        let modes = [
            (ClickMode::Pickup, 0),
            (ClickMode::QuickMove, 1),
            (ClickMode::SwapHotbar, 2),
            (ClickMode::Clone, 3),
            (ClickMode::Throw, 4),
            (ClickMode::QuickCraft, 5),
            (ClickMode::PickupAll, 6),
        ];
        for (mode, wire) in modes {
            assert_eq!(mode.as_i8(), wire);
            assert_eq!(i8::from(mode), wire);
            assert_eq!(ClickMode::from_i8(wire), Some(mode));
            assert_eq!(ClickMode::try_from(wire), Ok(mode));
        }
        assert_eq!(ClickMode::from_i8(-1), None);
        assert_eq!(ClickMode::from_i8(7), None);
    }

    #[test]
    fn open_container_slot_layouts_for_all_vanilla_types() {
        // Single chest (27 + 36 = 63)
        let chest = OpenContainer::new(1, WINDOW_TYPE_CHEST, "Chest", 27);
        assert_eq!(chest.slot_count, 27);
        assert_eq!(chest.total_slots(), 63);
        assert_eq!(chest.container_slots().len(), 27);
        assert_eq!(chest.player_main_slots().len(), 27);
        assert_eq!(chest.player_hotbar_slots().len(), 9);

        // Double chest (54 + 36 = 90)
        let double_chest = OpenContainer::new(2, WINDOW_TYPE_CHEST, "Large Chest", 54);
        assert_eq!(double_chest.slot_count, 54);
        assert_eq!(double_chest.total_slots(), 90);

        // Ender chest (27 + 36 = 63)
        let ender_chest = OpenContainer::new(3, WINDOW_TYPE_CONTAINER, "Ender Chest", 27);
        assert_eq!(ender_chest.slot_count, 27);
        assert_eq!(ender_chest.total_slots(), 63);

        // Crafting table reports 0 on wire -> 10 container slots + 36 player = 46
        let workbench = OpenContainer::new(4, WINDOW_TYPE_CRAFTING_TABLE, "Crafting", 0);
        assert_eq!(workbench.slot_count, 10);
        assert_eq!(workbench.total_slots(), 46);

        // Furnace -> 3 container slots + 36 player = 39
        let furnace = OpenContainer::new(5, WINDOW_TYPE_FURNACE, "Furnace", 3);
        assert_eq!(furnace.slot_count, 3);
        assert_eq!(furnace.total_slots(), 39);

        // Anvil reports 0 on wire -> 3 container slots + 36 player = 39
        let anvil = OpenContainer::new(6, WINDOW_TYPE_ANVIL, "Repair & Name", 0);
        assert_eq!(anvil.slot_count, 3);
        assert_eq!(anvil.total_slots(), 39);
    }

    #[test]
    fn pickup_left_and_right_click_split_and_place() {
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_HOTBAR_START, Some(ItemStack::new(4, 5, 0))); // 5 cobblestone

        // Right-click on odd stack of 5: cursor takes ceil(5/2) = 3, slot keeps 2.
        let req1 = inv.click_slot(SLOT_HOTBAR_START as i16, 1, ClickMode::Pickup);
        assert_eq!(req1.window_id, 0);
        assert_eq!(req1.slot, 36);
        assert_eq!(req1.button, 1);
        assert_eq!(req1.mode, 0);
        assert_eq!(req1.action_number, 1);
        assert_eq!(req1.clicked_item, Some(ItemStack::new(4, 5, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 3, 0)));
        assert_eq!(inv.get_slot(36), Some(&ItemStack::new(4, 2, 0)));

        // Right-click onto empty slot 37 places 1 item.
        let req2 = inv.click_slot(37, 1, ClickMode::Pickup);
        assert_eq!(req2.action_number, 2);
        assert_eq!(req2.clicked_item, None);
        assert_eq!(inv.get_slot(37), Some(&ItemStack::new(4, 1, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 2, 0)));

        // Left-click onto slot 36 merges cursor (2) into slot (2) -> 4, cursor becomes None.
        let req3 = inv.click_slot(36, 0, ClickMode::Pickup);
        assert_eq!(req3.action_number, 3);
        assert_eq!(req3.clicked_item, Some(ItemStack::new(4, 2, 0)));
        assert_eq!(inv.get_slot(36), Some(&ItemStack::new(4, 4, 0)));
        assert_eq!(inv.cursor, None);

        // Left-click picks up entire stack of 4.
        let req4 = inv.click_slot(36, 0, ClickMode::Pickup);
        assert_eq!(req4.clicked_item, Some(ItemStack::new(4, 4, 0)));
        assert_eq!(inv.get_slot(36), None);
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 4, 0)));
    }

    #[test]
    fn pickup_stack_merging_overflow_and_item_swap() {
        let mut inv = PlayerInventory::new();
        inv.set_slot(9, Some(ItemStack::new(4, 50, 0))); // 50 cobble
        inv.cursor = Some(ItemStack::new(4, 30, 0)); // 30 cobble

        // Left-click merges 14 -> slot=64, cursor=16.
        inv.click_slot(9, 0, ClickMode::Pickup);
        assert_eq!(inv.get_slot(9), Some(&ItemStack::new(4, 64, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 16, 0)));

        // Ender pearls (max_stack = 16): 10 in slot + 10 in cursor -> 16 in slot, 4 in cursor.
        inv.set_slot(10, Some(ItemStack::new(368, 10, 0)));
        inv.cursor = Some(ItemStack::new(368, 10, 0));
        inv.click_slot(10, 0, ClickMode::Pickup);
        assert_eq!(inv.get_slot(10), Some(&ItemStack::new(368, 16, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(368, 4, 0)));

        // Different damage (wool white vs orange) swaps instead of merging.
        inv.set_slot(11, Some(ItemStack::new(35, 10, 0)));
        inv.cursor = Some(ItemStack::new(35, 5, 1));
        inv.click_slot(11, 0, ClickMode::Pickup);
        assert_eq!(inv.get_slot(11), Some(&ItemStack::new(35, 5, 1)));
        assert_eq!(inv.cursor, Some(ItemStack::new(35, 10, 0)));

        // Same item with different NBT swaps instead of merging.
        let mut tag = NbtCompound::new();
        tag.insert("Unbreakable", NbtTag::Byte(1));
        let named = ItemStack::with_nbt(4, 2, 0, tag);
        inv.set_slot(12, Some(ItemStack::new(4, 3, 0)));
        inv.cursor = Some(named.clone());
        inv.click_slot(12, 0, ClickMode::Pickup);
        assert_eq!(inv.get_slot(12), Some(&named));
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 3, 0)));
    }

    #[test]
    fn pickup_outside_drop_and_armor_slot_validation() {
        let mut inv = PlayerInventory::new();
        inv.cursor = Some(ItemStack::new(4, 5, 0));

        // Cannot place cobblestone into helmet slot 5.
        inv.click_slot(SLOT_ARMOR_HELMET as i16, 0, ClickMode::Pickup);
        assert_eq!(inv.get_slot(SLOT_ARMOR_HELMET), None);
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 5, 0)));

        // Right-click outside (-999) drops 1; left-click drops remainder.
        let r1 = inv.click_slot(SLOT_OUTSIDE, 1, ClickMode::Pickup);
        assert_eq!(r1.clicked_item, None);
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 4, 0)));

        inv.click_slot(SLOT_OUTSIDE, 0, ClickMode::Pickup);
        assert_eq!(inv.cursor, None);

        // Diamond helmet can be placed in slot 5.
        inv.cursor = Some(ItemStack::new(310, 1, 0));
        inv.click_slot(SLOT_ARMOR_HELMET as i16, 0, ClickMode::Pickup);
        assert_eq!(inv.get_slot(SLOT_ARMOR_HELMET), Some(&ItemStack::new(310, 1, 0)));
        assert_eq!(inv.cursor, None);
    }

    #[test]
    fn swap_hotbar_number_keys_player_and_chest() {
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(276, 1, 0))); // diamond sword in slot 9
        inv.set_slot(SLOT_HOTBAR_START, Some(ItemStack::new(4, 64, 0))); // cobble in hotbar 0 (slot 36)

        // Press '1' (button = 0) over main slot 9 -> swaps slot 9 and slot 36.
        let req = inv.click_slot(SLOT_MAIN_START as i16, 0, ClickMode::SwapHotbar);
        assert_eq!(req.mode, ClickMode::SwapHotbar.as_i8());
        assert_eq!(req.button, 0);
        assert_eq!(req.clicked_item, None);
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START), Some(&ItemStack::new(276, 1, 0)));
        assert_eq!(inv.get_slot(SLOT_MAIN_START), Some(&ItemStack::new(4, 64, 0)));

        // Press '2' (button = 1, empty hotbar slot 37) over slot 9 -> moves cobble to hotbar 1.
        inv.click_slot(SLOT_MAIN_START as i16, 1, ClickMode::SwapHotbar);
        assert_eq!(inv.get_slot(37), Some(&ItemStack::new(4, 64, 0)));
        assert_eq!(inv.get_slot(SLOT_MAIN_START), None);

        // Open a chest synced from player inventory.
        let mut chest = OpenContainer::open_for_player(1, WINDOW_TYPE_CHEST, "Chest", 27, &inv);
        chest.slots[0] = Some(ItemStack::new(264, 10, 0)); // 10 diamonds in chest slot 0

        // Press '3' (button = 2, empty hotbar slot 2 -> chest slot 56) over chest slot 0.
        let creq = chest.click_slot(&mut inv, 0, 2, ClickMode::SwapHotbar);
        assert_eq!(creq.window_id, 1);
        assert_eq!(creq.mode, 2);
        assert_eq!(creq.clicked_item, None);
        assert_eq!(chest.slots[0], None);
        assert_eq!(chest.slots[56], Some(ItemStack::new(264, 10, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START + 2), Some(&ItemStack::new(264, 10, 0)));

        // Press '1' (button = 0, occupied by diamond sword) over empty chest slot 0 -> moves sword into chest.
        chest.click_slot(&mut inv, 0, 0, ClickMode::SwapHotbar);
        assert_eq!(chest.slots[0], Some(ItemStack::new(276, 1, 0)));
        assert_eq!(chest.slots[54], None);
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START), None);

        // Press '2' (button = 1, occupied by 64 cobble) over occupied chest slot 0 (diamond sword):
        // Vanilla 1.8.9 Container.java bumps hotbar cobble to first empty player slot (hotbar 0 = slot 54)
        // and puts diamond sword into hotbar 1 (slot 55), clearing chest slot 0.
        chest.click_slot(&mut inv, 0, 1, ClickMode::SwapHotbar);
        assert_eq!(chest.slots[0], None);
        assert_eq!(chest.slots[55], Some(ItemStack::new(276, 1, 0)));
        assert_eq!(chest.slots[54], Some(ItemStack::new(4, 64, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START + 1), Some(&ItemStack::new(276, 1, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START), Some(&ItemStack::new(4, 64, 0)));
    }

    #[test]
    fn quick_move_player_hotbar_main_and_armor_equip() {
        let mut inv = PlayerInventory::new();

        // Main slot 9 has 40 cobble; hotbar slot 36 already has 50 cobble.
        inv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(4, 40, 0)));
        inv.set_slot(SLOT_HOTBAR_START, Some(ItemStack::new(4, 50, 0)));

        // Shift-click slot 9 -> merges 14 into slot 36 (64), places remaining 26 into slot 37.
        let req = inv.click_slot(SLOT_MAIN_START as i16, 0, ClickMode::QuickMove);
        assert_eq!(req.mode, ClickMode::QuickMove.as_i8());
        assert_eq!(req.clicked_item, Some(ItemStack::new(4, 40, 0)));
        assert_eq!(inv.get_slot(SLOT_MAIN_START), None);
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START), Some(&ItemStack::new(4, 64, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START + 1), Some(&ItemStack::new(4, 26, 0)));

        // Shift-click hotbar slot 37 -> moves back into main slot 9.
        let req2 = inv.click_slot((SLOT_HOTBAR_START + 1) as i16, 0, ClickMode::QuickMove);
        assert_eq!(req2.clicked_item, Some(ItemStack::new(4, 26, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START + 1), None);
        assert_eq!(inv.get_slot(SLOT_MAIN_START), Some(&ItemStack::new(4, 26, 0)));

        // Shift-click diamond armor pieces from hotbar equips them into armor slots 5..=8!
        inv.set_slot(38, Some(ItemStack::new(310, 1, 0))); // helmet
        inv.set_slot(39, Some(ItemStack::new(311, 1, 0))); // chestplate
        inv.set_slot(40, Some(ItemStack::new(312, 1, 0))); // leggings
        inv.set_slot(41, Some(ItemStack::new(313, 1, 0))); // boots
        inv.click_slot(38, 0, ClickMode::QuickMove);
        inv.click_slot(39, 0, ClickMode::QuickMove);
        inv.click_slot(40, 0, ClickMode::QuickMove);
        inv.click_slot(41, 0, ClickMode::QuickMove);
        assert_eq!(inv.get_slot(SLOT_ARMOR_HELMET), Some(&ItemStack::new(310, 1, 0)));
        assert_eq!(inv.get_slot(SLOT_ARMOR_CHESTPLATE), Some(&ItemStack::new(311, 1, 0)));
        assert_eq!(inv.get_slot(SLOT_ARMOR_LEGGINGS), Some(&ItemStack::new(312, 1, 0)));
        assert_eq!(inv.get_slot(SLOT_ARMOR_BOOTS), Some(&ItemStack::new(313, 1, 0)));
        assert_eq!(inv.armor_points(), 20);

        // Shift-click helmet from armor slot 5 unequips into first empty main slot (slot 10).
        inv.click_slot(SLOT_ARMOR_HELMET as i16, 0, ClickMode::QuickMove);
        assert_eq!(inv.get_slot(SLOT_ARMOR_HELMET), None);
        assert_eq!(inv.get_slot(10), Some(&ItemStack::new(310, 1, 0)));
        assert_eq!(inv.armor_points(), 17);
    }

    #[test]
    fn quick_move_chest_and_double_chest_transfers() {
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_HOTBAR_START, Some(ItemStack::new(264, 12, 0))); // 12 diamonds in hotbar 0

        let mut chest = OpenContainer::open_for_player(1, WINDOW_TYPE_CHEST, "Chest", 27, &inv);
        chest.slots[0] = Some(ItemStack::new(265, 16, 0)); // 16 iron ingots in chest slot 0

        // Shift-click iron from chest slot 0 -> vanilla ContainerChest fills player inventory
        // in REVERSE order (starts at last hotbar slot 62 = player slot 44).
        let req1 = chest.click_slot(&mut inv, 0, 0, ClickMode::QuickMove);
        assert_eq!(req1.window_id, 1);
        assert_eq!(req1.clicked_item, Some(ItemStack::new(265, 16, 0)));
        assert_eq!(chest.slots[0], None);
        assert_eq!(chest.slots[62], Some(ItemStack::new(265, 16, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_END), Some(&ItemStack::new(265, 16, 0)));

        // Shift-click diamonds from player hotbar (chest slot 54) -> fills chest forward at slot 0.
        let req2 = chest.click_slot(&mut inv, 54, 0, ClickMode::QuickMove);
        assert_eq!(req2.clicked_item, Some(ItemStack::new(264, 12, 0)));
        assert_eq!(chest.slots[54], None);
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START), None);
        assert_eq!(chest.slots[0], Some(ItemStack::new(264, 12, 0)));

        // Double chest (54 slots): player hotbar 8 is slot 89.
        let mut dchest =
            OpenContainer::open_for_player(2, WINDOW_TYPE_CHEST, "Large Chest", 54, &inv);
        dchest.slots[53] = Some(ItemStack::new(266, 8, 0)); // 8 gold ingots in last double-chest slot
        dchest.click_slot(&mut inv, 53, 0, ClickMode::QuickMove);
        assert_eq!(dchest.slots[53], None);
        // Slot 89 already has 16 iron ingots, so gold goes to slot 88 (player slot 43).
        assert_eq!(dchest.slots[88], Some(ItemStack::new(266, 8, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_END - 1), Some(&ItemStack::new(266, 8, 0)));
    }

    #[test]
    fn quick_move_anvil_crafting_table_and_furnace() {
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(276, 1, 50))); // damaged diamond sword

        // Anvil: shift-click from player slot 3 -> anvil input slot 0.
        let mut anvil = OpenContainer::open_for_player(3, WINDOW_TYPE_ANVIL, "Anvil", 0, &inv);
        anvil.click_slot(&mut inv, 3, 0, ClickMode::QuickMove);
        assert_eq!(anvil.slots[0], Some(ItemStack::new(276, 1, 50)));
        assert_eq!(inv.get_slot(SLOT_MAIN_START), None);

        // Crafting table: shift-click output slot 0 -> player inv in reverse (slot 45 = hotbar 8).
        let mut bench =
            OpenContainer::open_for_player(4, WINDOW_TYPE_CRAFTING_TABLE, "Crafting", 0, &inv);
        bench.slots[0] = Some(ItemStack::new(5, 4, 0)); // 4 planks output
        bench.click_slot(&mut inv, 0, 0, ClickMode::QuickMove);
        assert_eq!(bench.slots[0], None);
        assert_eq!(bench.slots[45], Some(ItemStack::new(5, 4, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_END), Some(&ItemStack::new(5, 4, 0)));

        // Furnace: shift-click output slot 2 -> player inv in reverse (slot 38 occupied -> slot 37).
        let mut furnace =
            OpenContainer::open_for_player(5, WINDOW_TYPE_FURNACE, "Furnace", 3, &inv);
        furnace.slots[2] = Some(ItemStack::new(265, 5, 0)); // 5 iron ingots
        furnace.click_slot(&mut inv, 2, 0, ClickMode::QuickMove);
        assert_eq!(furnace.slots[2], None);
        assert_eq!(furnace.slots[37], Some(ItemStack::new(265, 5, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_END - 1), Some(&ItemStack::new(265, 5, 0)));
    }

    #[test]
    fn throw_and_pickup_all_prediction() {
        let mut inv = PlayerInventory::new();
        inv.set_slot(36, Some(ItemStack::new(4, 10, 0)));

        // Throw 1 (Q, button = 0)
        inv.click_slot(36, 0, ClickMode::Throw);
        assert_eq!(inv.get_slot(36), Some(&ItemStack::new(4, 9, 0)));

        // Throw full stack (Ctrl+Q, button = 1)
        inv.click_slot(36, 1, ClickMode::Throw);
        assert_eq!(inv.get_slot(36), None);

        // PickupAll (double click): gathers partial stacks first, then full stacks up to 64.
        inv.cursor = Some(ItemStack::new(4, 10, 0));
        inv.set_slot(9, Some(ItemStack::new(4, 64, 0))); // full stack
        inv.set_slot(10, Some(ItemStack::new(4, 20, 0))); // partial stack
        inv.set_slot(11, Some(ItemStack::new(4, 15, 0))); // partial stack
        inv.click_slot(12, 0, ClickMode::PickupAll); // slot 12 is empty

        // Should take 20 + 15 = 35 from partials (cursor = 45), then 19 from full stack 9 (leaving 45).
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 64, 0)));
        assert_eq!(inv.get_slot(10), None);
        assert_eq!(inv.get_slot(11), None);
        assert_eq!(inv.get_slot(9), Some(&ItemStack::new(4, 45, 0)));
    }

    #[test]
    fn open_container_s2f_and_s30_sync_to_player() {
        let mut inv = PlayerInventory::new();
        let mut chest = OpenContainer::new(4, WINDOW_TYPE_CHEST, "Chest", 27);

        // S2F cursor update via open container
        chest.apply_set_slot(-1, -1, Some(ItemStack::new(264, 3, 0)), &mut inv);
        assert_eq!(inv.cursor, Some(ItemStack::new(264, 3, 0)));

        // S2F player hotbar slot update (chest slot 54 == player slot 36)
        chest.apply_set_slot(4, 54, Some(ItemStack::new(276, 1, 0)), &mut inv);
        assert_eq!(chest.slots[54], Some(ItemStack::new(276, 1, 0)));
        assert_eq!(inv.held_item(), Some(&ItemStack::new(276, 1, 0)));

        // S30 bulk window items syncs both container and lower 36 player slots
        let mut items = vec![None; 63];
        items[5] = Some(ItemStack::new(3, 64, 0)); // chest slot 5
        items[27] = Some(ItemStack::new(1, 16, 0)); // player main slot 9
        items[62] = Some(ItemStack::new(261, 1, 0)); // player hotbar slot 44
        chest.apply_window_items(4, items, &mut inv);
        assert_eq!(chest.slots[5], Some(ItemStack::new(3, 64, 0)));
        assert_eq!(inv.get_slot(SLOT_MAIN_START), Some(&ItemStack::new(1, 16, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_END), Some(&ItemStack::new(261, 1, 0)));
    }

    #[test]
    fn quick_move_partial_and_full_target_behavior() {
        let mut inv = PlayerInventory::new();
        // Fill all hotbar slots 36..=44 with full stacks of dirt (id 3), except slot 36 has 50 cobble.
        inv.set_slot(36, Some(ItemStack::new(4, 50, 0)));
        for slot in 37..=44 {
            inv.set_slot(slot, Some(ItemStack::new(3, 64, 0)));
        }

        // Main slot 9 has 30 cobble: only 14 can fit into slot 36 -> remainder 16 stays in slot 9.
        inv.set_slot(9, Some(ItemStack::new(4, 30, 0)));
        let partial = inv.click_slot(9, 0, ClickMode::QuickMove);
        assert_eq!(partial.clicked_item, Some(ItemStack::new(4, 30, 0)));
        assert_eq!(inv.get_slot(36), Some(&ItemStack::new(4, 64, 0)));
        assert_eq!(inv.get_slot(9), Some(&ItemStack::new(4, 16, 0)));

        // Shift-clicking slot 9 again when hotbar is completely full -> no-op, clicked_item == None.
        let full = inv.click_slot(9, 0, ClickMode::QuickMove);
        assert_eq!(full.clicked_item, None);
        assert_eq!(inv.get_slot(9), Some(&ItemStack::new(4, 16, 0)));
    }

    #[test]
    fn crafting_output_rejects_placement_and_merges_into_cursor() {
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_CRAFT_RESULT, Some(ItemStack::new(5, 4, 0))); // 4 planks output
        inv.cursor = Some(ItemStack::new(5, 8, 0)); // 8 planks on cursor

        // Clicking craft output with matching cursor pulls output into cursor (8 + 4 = 12).
        let req = inv.click_slot(SLOT_CRAFT_RESULT as i16, 0, ClickMode::Pickup);
        assert_eq!(req.clicked_item, Some(ItemStack::new(5, 4, 0)));
        assert_eq!(inv.get_slot(SLOT_CRAFT_RESULT), None);
        assert_eq!(inv.cursor, Some(ItemStack::new(5, 12, 0)));

        // Clicking empty craft output with items on cursor does NOT place items into slot 0.
        inv.click_slot(SLOT_CRAFT_RESULT as i16, 0, ClickMode::Pickup);
        assert_eq!(inv.get_slot(SLOT_CRAFT_RESULT), None);
        assert_eq!(inv.cursor, Some(ItemStack::new(5, 12, 0)));
    }

    #[test]
    fn clone_creative_mode_3_player_and_container() {
        let mut inv = PlayerInventory::new();
        inv.set_creative(true);
        inv.set_slot(9, Some(ItemStack::new(4, 3, 0))); // 3 cobble -> max 64
        inv.set_slot(10, Some(ItemStack::new(368, 2, 0))); // 2 ender pearls -> max 16
        let mut tag = NbtCompound::new();
        tag.insert("Unbreakable", NbtTag::Byte(1));
        let sword = ItemStack::with_nbt(276, 1, 12, tag.clone());
        inv.set_slot(11, Some(sword.clone())); // diamond sword -> max 1

        // Middle-click cobble -> clones full stack of 64 onto cursor, slot 9 untouched.
        let req = inv.click_slot(9, 2, ClickMode::Clone);
        assert_eq!(req.mode, 3);
        assert_eq!(req.clicked_item, None);
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 64, 0)));
        assert_eq!(inv.get_slot(9), Some(&ItemStack::new(4, 3, 0)));

        // Middle-click while cursor is occupied is a no-op (Container.java line 305).
        inv.click_slot(10, 2, ClickMode::Clone);
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 64, 0)));

        // Clear cursor -> middle-click ender pearls clones full stack of 16.
        inv.cursor = None;
        inv.click_slot(10, 2, ClickMode::Clone);
        assert_eq!(inv.cursor, Some(ItemStack::new(368, 16, 0)));

        // Middle-click sword preserves damage & NBT and clones count 1.
        inv.cursor = None;
        inv.click_slot(11, 2, ClickMode::Clone);
        assert_eq!(inv.cursor, Some(sword));

        // Middle-click inside an OpenContainer (chest slot 0) works identically.
        inv.cursor = None;
        let mut chest = OpenContainer::open_for_player(1, WINDOW_TYPE_CHEST, "Chest", 27, &inv);
        chest.slots[0] = Some(ItemStack::new(264, 5, 0));
        chest.click_slot(&mut inv, 0, 2, ClickMode::Clone);
        assert_eq!(inv.cursor, Some(ItemStack::new(264, 64, 0)));
        assert_eq!(chest.slots[0], Some(ItemStack::new(264, 5, 0)));
    }

    #[test]
    fn quick_craft_mode_5_even_split_one_per_slot_and_crafting_grid() {
        let mut inv = PlayerInventory::new();
        inv.cursor = Some(ItemStack::new(4, 10, 0)); // 10 cobblestone

        // Left-drag even split (button 0 start, 1 add, 2 end) across 3 empty slots (9, 10, 11).
        inv.click_slot(SLOT_OUTSIDE, 0, ClickMode::QuickCraft);
        assert!(inv.is_dragging());
        inv.click_slot(9, 1, ClickMode::QuickCraft);
        inv.click_slot(10, 1, ClickMode::QuickCraft);
        inv.click_slot(10, 1, ClickMode::QuickCraft); // duplicate ignored
        inv.click_slot(11, 1, ClickMode::QuickCraft);
        inv.click_slot(SLOT_OUTSIDE, 2, ClickMode::QuickCraft);
        assert!(!inv.is_dragging());

        // 10 / 3 = 3 per slot, 1 remainder on cursor.
        assert_eq!(inv.get_slot(9), Some(&ItemStack::new(4, 3, 0)));
        assert_eq!(inv.get_slot(10), Some(&ItemStack::new(4, 3, 0)));
        assert_eq!(inv.get_slot(11), Some(&ItemStack::new(4, 3, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 1, 0)));

        // Right-drag 1-per-slot (button 4 start, 5 add, 6 end) across slots 9 (3), 12 (empty),
        // 13 (full 64 cobble), and invalid helmet slot 5 (rejected).
        inv.cursor = Some(ItemStack::new(4, 10, 0));
        inv.set_slot(13, Some(ItemStack::new(4, 64, 0)));
        inv.click_slot(SLOT_OUTSIDE, 4, ClickMode::QuickCraft);
        inv.click_slot(9, 5, ClickMode::QuickCraft);
        inv.click_slot(12, 5, ClickMode::QuickCraft);
        inv.click_slot(13, 5, ClickMode::QuickCraft);
        inv.click_slot(SLOT_ARMOR_HELMET as i16, 5, ClickMode::QuickCraft); // invalid for cobble
        inv.click_slot(SLOT_OUTSIDE, 6, ClickMode::QuickCraft);

        assert_eq!(inv.get_slot(9), Some(&ItemStack::new(4, 4, 0)));
        assert_eq!(inv.get_slot(12), Some(&ItemStack::new(4, 1, 0)));
        assert_eq!(inv.get_slot(13), Some(&ItemStack::new(4, 64, 0)));
        assert_eq!(inv.get_slot(SLOT_ARMOR_HELMET), None);
        // Only 2 items actually placed (into 9 and 12; slot 13 was already full).
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 8, 0)));

        // Dragging 4 planks across 2x2 crafting grid (slots 1..=4) automatically crafts a table!
        inv.cursor = Some(ItemStack::new(5, 4, 0));
        inv.click_slot(SLOT_OUTSIDE, 0, ClickMode::QuickCraft);
        for s in 1..=4 {
            inv.click_slot(s, 1, ClickMode::QuickCraft);
        }
        inv.click_slot(SLOT_OUTSIDE, 2, ClickMode::QuickCraft);
        assert_eq!(inv.cursor, None);
        assert_eq!(inv.get_slot(SLOT_CRAFT_RESULT), Some(&ItemStack::new(58, 1, 0)));

        // Interrupting an active drag with a non-QuickCraft click resets drag without clicking.
        inv.cursor = Some(ItemStack::new(4, 5, 0));
        inv.click_slot(SLOT_OUTSIDE, 0, ClickMode::QuickCraft);
        inv.click_slot(14, 1, ClickMode::QuickCraft);
        assert!(inv.is_dragging());
        inv.click_slot(14, 0, ClickMode::Pickup);
        assert!(!inv.is_dragging());
        assert_eq!(inv.get_slot(14), None);
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 5, 0)));
    }

    #[test]
    fn quick_craft_mode_5_respects_slot_limit_and_cursor_count_limit() {
        let mut inv = PlayerInventory::new();

        // Dragging 4 pumpkins across helmet slot 5 (limit 1) and slot 9 (limit 64):
        // even split wants 2 each -> slot 5 gets 1, slot 9 gets 2, cursor retains 1.
        inv.cursor = Some(ItemStack::new(86, 4, 0));
        inv.click_slot(SLOT_OUTSIDE, 0, ClickMode::QuickCraft);
        inv.click_slot(SLOT_ARMOR_HELMET as i16, 1, ClickMode::QuickCraft);
        inv.click_slot(9, 1, ClickMode::QuickCraft);
        inv.click_slot(SLOT_OUTSIDE, 2, ClickMode::QuickCraft);
        assert_eq!(inv.get_slot(SLOT_ARMOR_HELMET), Some(&ItemStack::new(86, 1, 0)));
        assert_eq!(inv.get_slot(9), Some(&ItemStack::new(86, 2, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(86, 1, 0)));

        // Cursor with 2 items dragged across 3 empty slots only adds the first 2 slots.
        inv.cursor = Some(ItemStack::new(1, 2, 0));
        inv.click_slot(SLOT_OUTSIDE, 0, ClickMode::QuickCraft);
        inv.click_slot(10, 1, ClickMode::QuickCraft);
        inv.click_slot(11, 1, ClickMode::QuickCraft);
        inv.click_slot(12, 1, ClickMode::QuickCraft); // ignored: cursor.count (2) <= drag_slots.len() (2)
        inv.click_slot(SLOT_OUTSIDE, 2, ClickMode::QuickCraft);
        assert_eq!(inv.get_slot(10), Some(&ItemStack::new(1, 1, 0)));
        assert_eq!(inv.get_slot(11), Some(&ItemStack::new(1, 1, 0)));
        assert_eq!(inv.get_slot(12), None);
        assert_eq!(inv.cursor, None);
    }

    #[test]
    fn crafting_result_decrements_grid_and_leaves_empty_buckets_for_cake() {
        let mut inv = PlayerInventory::new();

        // 2x2 Player crafting: 3 oak logs in slot 1 -> craft planks via Pickup, right-click, Shift-click.
        inv.set_slot(1, Some(ItemStack::new(17, 3, 0)));
        inv.refresh_craft_result();
        assert_eq!(inv.get_slot(0), Some(&ItemStack::new(5, 4, 0)));

        // Right-click craft result 0 with empty cursor ALWAYS takes all 4 planks (not half!),
        // decrements slot 1 from 3 -> 2, and refreshes slot 0 to 4 planks.
        inv.click_slot(0, 1, ClickMode::Pickup);
        assert_eq!(inv.cursor, Some(ItemStack::new(5, 4, 0)));
        assert_eq!(inv.get_slot(1), Some(&ItemStack::new(17, 2, 0)));
        assert_eq!(inv.get_slot(0), Some(&ItemStack::new(5, 4, 0)));

        // Shift-click craft result 0 crafts all remaining 2 logs (8 planks) into slot 44 (reverse order)!
        inv.cursor = None;
        let shift_req = inv.click_slot(0, 0, ClickMode::QuickMove);
        assert_eq!(shift_req.clicked_item, Some(ItemStack::new(5, 4, 0)));
        assert_eq!(inv.get_slot(44), Some(&ItemStack::new(5, 8, 0)));
        assert_eq!(inv.get_slot(1), None);
        assert_eq!(inv.get_slot(0), None);

        // 3x3 Workbench Cake recipe: 3 milk buckets (335), 2 sugar (353), 1 egg (344), 3 wheat (296).
        let mut bench =
            OpenContainer::open_for_player(1, WINDOW_TYPE_CRAFTING_TABLE, "Crafting", 0, &inv);
        bench.slots[1] = Some(ItemStack::new(335, 1, 0));
        bench.slots[2] = Some(ItemStack::new(335, 1, 0));
        bench.slots[3] = Some(ItemStack::new(335, 1, 0));
        bench.slots[4] = Some(ItemStack::new(353, 2, 0));
        bench.slots[5] = Some(ItemStack::new(344, 1, 0));
        bench.slots[6] = Some(ItemStack::new(353, 2, 0));
        bench.slots[7] = Some(ItemStack::new(296, 2, 0));
        bench.slots[8] = Some(ItemStack::new(296, 2, 0));
        bench.slots[9] = Some(ItemStack::new(296, 2, 0));
        bench.refresh_craft_result();
        assert_eq!(bench.slots[0], Some(ItemStack::new(354, 1, 0))); // Cake!

        // Left-click slot 0 to take Cake -> leaves 3 empty buckets (325) in slots 1..=3
        // and decrements every other occupied crafting slot by 1!
        bench.click_slot(&mut inv, 0, 0, ClickMode::Pickup);
        assert_eq!(inv.cursor, Some(ItemStack::new(354, 1, 0)));
        assert_eq!(bench.slots[1], Some(ItemStack::new(325, 1, 0)));
        assert_eq!(bench.slots[2], Some(ItemStack::new(325, 1, 0)));
        assert_eq!(bench.slots[3], Some(ItemStack::new(325, 1, 0)));
        assert_eq!(bench.slots[4], Some(ItemStack::new(353, 1, 0)));
        assert_eq!(bench.slots[5], None);
        assert_eq!(bench.slots[6], Some(ItemStack::new(353, 1, 0)));
        assert_eq!(bench.slots[7], Some(ItemStack::new(296, 1, 0)));
        assert_eq!(bench.slots[8], Some(ItemStack::new(296, 1, 0)));
        assert_eq!(bench.slots[9], Some(ItemStack::new(296, 1, 0)));
        assert_eq!(bench.slots[0], None);
    }

    #[test]
    fn crafting_result_swap_hotbar_and_throw_decrement_grid() {
        let mut inv = PlayerInventory::new();
        inv.set_slot(1, Some(ItemStack::new(17, 2, 0))); // 2 oak logs
        inv.refresh_craft_result();

        // Press '1' (SwapHotbar button 0) on craft result 0 -> hotbar 0 gets 4 planks, grid decrements 2->1.
        inv.click_slot(0, 0, ClickMode::SwapHotbar);
        assert_eq!(inv.get_slot(36), Some(&ItemStack::new(5, 4, 0)));
        assert_eq!(inv.get_slot(1), Some(&ItemStack::new(17, 1, 0)));
        assert_eq!(inv.get_slot(0), Some(&ItemStack::new(5, 4, 0)));

        // Throw (Q, button 0) on craft result 0 drops entire output stack and consumes last log!
        inv.click_slot(0, 0, ClickMode::Throw);
        assert_eq!(inv.get_slot(1), None);
        assert_eq!(inv.get_slot(0), None);
    }

    #[test]
    fn pumpkin_and_skull_wearable_in_helmet_slot_via_pickup_and_hotbar_swap() {
        let mut inv = PlayerInventory::new();

        // Place pumpkin (86) from stack of 5 into helmet slot 5 -> slot limit 1!
        inv.cursor = Some(ItemStack::new(86, 5, 0));
        inv.click_slot(SLOT_ARMOR_HELMET as i16, 0, ClickMode::Pickup);
        assert_eq!(inv.get_slot(SLOT_ARMOR_HELMET), Some(&ItemStack::new(86, 1, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(86, 4, 0)));
        assert_eq!(inv.armor_points(), 0);

        // Swap helmet slot 5 with single skull (397:3 player head) on cursor.
        inv.cursor = Some(ItemStack::new(397, 1, 3));
        inv.click_slot(SLOT_ARMOR_HELMET as i16, 0, ClickMode::Pickup);
        assert_eq!(inv.get_slot(SLOT_ARMOR_HELMET), Some(&ItemStack::new(397, 1, 3)));
        assert_eq!(inv.cursor, Some(ItemStack::new(86, 1, 0)));

        // Cannot place skull (397) or pumpkin (86) into chestplate slot 6.
        inv.click_slot(SLOT_ARMOR_CHESTPLATE as i16, 0, ClickMode::Pickup);
        assert_eq!(inv.get_slot(SLOT_ARMOR_CHESTPLATE), None);

        // SwapHotbar with single pumpkin in hotbar 0 swaps into helmet slot 5.
        inv.cursor = None;
        inv.set_slot(SLOT_HOTBAR_START, Some(ItemStack::new(86, 1, 0)));
        inv.click_slot(SLOT_ARMOR_HELMET as i16, 0, ClickMode::SwapHotbar);
        assert_eq!(inv.get_slot(SLOT_ARMOR_HELMET), Some(&ItemStack::new(86, 1, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START), Some(&ItemStack::new(397, 1, 3)));
    }

    #[test]
    fn furnace_quick_move_smeltable_fuel_and_slot_validation() {
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(15, 8, 0))); // iron_ore (smeltable)
        inv.set_slot(SLOT_MAIN_START + 1, Some(ItemStack::new(263, 16, 0))); // coal (fuel)
        inv.set_slot(SLOT_MAIN_START + 2, Some(ItemStack::new(17, 4, 0))); // oak log (both -> smeltable wins!)
        inv.set_slot(SLOT_MAIN_START + 3, Some(ItemStack::new(3, 10, 0))); // dirt (neither -> hotbar)

        let mut furnace =
            OpenContainer::open_for_player(2, WINDOW_TYPE_FURNACE, "Furnace", 3, &inv);

        // Shift-click iron ore (slot 3) -> smelting input slot 0.
        furnace.click_slot(&mut inv, 3, 0, ClickMode::QuickMove);
        assert_eq!(furnace.slots[0], Some(ItemStack::new(15, 8, 0)));

        // Shift-click coal (slot 4) -> fuel slot 1.
        furnace.click_slot(&mut inv, 4, 0, ClickMode::QuickMove);
        assert_eq!(furnace.slots[1], Some(ItemStack::new(263, 16, 0)));

        // Shift-click dirt (slot 6) -> hotbar (slot 30 = player slot 36).
        furnace.click_slot(&mut inv, 6, 0, ClickMode::QuickMove);
        assert_eq!(furnace.slots[30], Some(ItemStack::new(3, 10, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START), Some(&ItemStack::new(3, 10, 0)));

        // Clear slot 0 and shift-click oak log (slot 5) -> smelting input slot 0 (NOT fuel slot 1!).
        furnace.slots[0] = None;
        furnace.click_slot(&mut inv, 5, 0, ClickMode::QuickMove);
        assert_eq!(furnace.slots[0], Some(ItemStack::new(17, 4, 0)));

        // Fuel slot 1 rejects cobblestone (non-fuel) on Pickup, but accepts empty bucket (limit 1).
        furnace.slots[1] = None;
        inv.cursor = Some(ItemStack::new(4, 5, 0));
        furnace.click_slot(&mut inv, 1, 0, ClickMode::Pickup);
        assert_eq!(furnace.slots[1], None);

        inv.cursor = Some(ItemStack::new(325, 4, 0)); // 4 empty buckets
        furnace.click_slot(&mut inv, 1, 0, ClickMode::Pickup);
        assert_eq!(furnace.slots[1], Some(ItemStack::new(325, 1, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(325, 3, 0)));
    }

    #[test]
    fn anvil_and_merchant_output_slots_take_full_stack_on_right_click_and_throw() {
        // [C-P1-8]: Anvil & Merchant slot 2 match vanilla ContainerRepair / ContainerMerchant
        // output slot click rules (right-click takes entire output stack, Q drops entire output stack).
        for (wid, wtype) in [(7u8, WINDOW_TYPE_ANVIL), (8u8, WINDOW_TYPE_VILLAGER)] {
            let mut inv = PlayerInventory::new();
            let mut container = OpenContainer::open_for_player(wid, wtype, "Test", 0, &inv);
            container.slots[0] = Some(ItemStack::new(264, 5, 0)); // input 0 must stay untouched!
            container.slots[2] = Some(ItemStack::new(388, 6, 0)); // 6 emeralds output

            // Right-click output slot 2 with empty cursor takes ALL 6, not half (3).
            container.click_slot(&mut inv, 2, 1, ClickMode::Pickup);
            assert_eq!(inv.cursor, Some(ItemStack::new(388, 6, 0)));
            assert_eq!(container.slots[2], None);
            assert_eq!(container.slots[0], Some(ItemStack::new(264, 5, 0)));

            // Throwing (Q, button=0) on output slot 2 clears slot 2 (not slot 0!).
            inv.cursor = None;
            container.slots[2] = Some(ItemStack::new(388, 4, 0));
            container.click_slot(&mut inv, 2, 0, ClickMode::Throw);
            assert_eq!(container.slots[2], None);
            assert_eq!(container.slots[0], Some(ItemStack::new(264, 5, 0)));
        }
    }

    #[test]
    fn merge_item_stack_pass2_breaks_after_first_empty_slot_brewing_stand() {
        // [C-P1-4]: Shifting a stack of 3 glass bottles into an empty Brewing Stand places 1
        // bottle into slot 0 and stops (Container.java:452-458), leaving 2 bottles in player inv.
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(374, 3, 0))); // 3 glass bottles
        let mut stand = OpenContainer::open_for_player(
            9,
            WINDOW_TYPE_BREWING_STAND,
            "Brewing Stand",
            4,
            &inv,
        );

        // Exact vanilla 1.8.9 Container.java:452-458 (MC-49405): `mergeItemStack` Pass 2 places the
        // stack into the first empty bottle slot using `ItemStack.getMaxStackSize()` (64 for glass bottle)
        // and breaks unconditionally without spilling into slots 1..2!
        stand.click_slot(&mut inv, 4, 0, ClickMode::QuickMove);
        assert_eq!(stand.slots[0], Some(ItemStack::new(374, 3, 0)));
        assert_eq!(stand.slots[1], None);
        assert_eq!(stand.slots[2], None);
        assert_eq!(stand.slots[4], None);
        assert_eq!(inv.get_slot(SLOT_MAIN_START), None);
    }

    #[test]
    fn entity_horse_validation_limits_and_quick_move() {
        // [C-P1-13]: "EntityHorse" slot 0=saddle(329), slot 1=horse armor(417..=419), 2..=chest.
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(329, 1, 0))); // saddle
        inv.set_slot(SLOT_MAIN_START + 1, Some(ItemStack::new(419, 1, 0))); // diamond horse armor
        inv.set_slot(SLOT_MAIN_START + 2, Some(ItemStack::new(4, 16, 0))); // cobblestone
        inv.set_slot(SLOT_MAIN_START + 3, Some(ItemStack::new(329, 1, 0))); // second saddle

        // Chested donkey/mule: 2 + 15 = 17 container slots.
        let mut horse = OpenContainer::open_for_player(10, WINDOW_TYPE_HORSE, "Donkey", 17, &inv);
        assert_eq!(horse.slot_count, 17);
        assert_eq!(horse.total_slots(), 53);

        // Slot 0 rejects cobblestone and horse armor, accepts saddle (limit 1).
        inv.cursor = Some(ItemStack::new(4, 10, 0));
        horse.click_slot(&mut inv, 0, 0, ClickMode::Pickup);
        assert_eq!(horse.slots[0], None);
        inv.cursor = Some(ItemStack::new(417, 1, 0));
        horse.click_slot(&mut inv, 0, 0, ClickMode::Pickup);
        assert_eq!(horse.slots[0], None);
        // Slot 1 accepts horse armor (417..=419), rejects saddle.
        horse.click_slot(&mut inv, 1, 0, ClickMode::Pickup);
        assert_eq!(horse.slots[1], Some(ItemStack::new(417, 1, 0)));
        assert_eq!(inv.cursor, None);
        // Clear slot 1 for QuickMove tests.
        horse.slots[1] = None;

        // Shift-click saddle (slot 17) -> slot 0.
        horse.click_slot(&mut inv, 17, 0, ClickMode::QuickMove);
        assert_eq!(horse.slots[0], Some(ItemStack::new(329, 1, 0)));
        assert_eq!(horse.slots[17], None);

        // Shift-click diamond horse armor (slot 18) -> slot 1.
        horse.click_slot(&mut inv, 18, 0, ClickMode::QuickMove);
        assert_eq!(horse.slots[1], Some(ItemStack::new(419, 1, 0)));
        assert_eq!(horse.slots[18], None);

        // Shift-click cobblestone (slot 19) -> chest slot 2.
        horse.click_slot(&mut inv, 19, 0, ClickMode::QuickMove);
        assert_eq!(horse.slots[2], Some(ItemStack::new(4, 16, 0)));
        assert_eq!(horse.slots[19], None);

        // Shift-click second saddle (slot 20) while slot 0 is occupied -> chest slot 3.
        horse.click_slot(&mut inv, 20, 0, ClickMode::QuickMove);
        assert_eq!(horse.slots[3], Some(ItemStack::new(329, 1, 0)));
        assert_eq!(horse.slots[20], None);

        // Shift-click saddle out of slot 0 -> player inventory (hotbar reverse, last empty slot).
        horse.click_slot(&mut inv, 0, 0, ClickMode::QuickMove);
        assert_eq!(horse.slots[0], None);
        assert_eq!(inv.get_slot(SLOT_HOTBAR_END), Some(&ItemStack::new(329, 1, 0)));

        // Non-chested horse (slot_count = 2): cobblestone in player inv cannot quick-move in.
        let mut plain_inv = PlayerInventory::new();
        plain_inv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(4, 8, 0)));
        let mut plain_horse =
            OpenContainer::open_for_player(11, WINDOW_TYPE_HORSE, "Horse", 2, &plain_inv);
        plain_horse.click_slot(&mut plain_inv, 2, 0, ClickMode::QuickMove);
        assert_eq!(plain_horse.slots[0], None);
        assert_eq!(plain_horse.slots[1], None);
        assert_eq!(plain_horse.slots[2], Some(ItemStack::new(4, 8, 0)));
    }

    #[test]
    fn creative_only_clone_and_drag_mode_2_are_blocked_in_survival() {
        // [C-P2-10]: Mode 3 (Clone) and Mode 5 (drag_mode == 2) require is_creative == true.
        let mut inv = PlayerInventory::new();
        assert!(!inv.is_creative);
        inv.set_slot(9, Some(ItemStack::new(4, 3, 0)));

        // Survival Mode 3 (Clone) on player inventory is a no-op.
        inv.click_slot(9, 2, ClickMode::Clone);
        assert_eq!(inv.cursor, None);

        // Survival Mode 3 (Clone) on open container is a no-op.
        let mut chest = OpenContainer::open_for_player(12, WINDOW_TYPE_CHEST, "Chest", 27, &inv);
        chest.slots[0] = Some(ItemStack::new(264, 5, 0));
        chest.click_slot(&mut inv, 0, 2, ClickMode::Clone);
        assert_eq!(inv.cursor, None);

        // Survival Mode 5 drag_mode == 2 (middle-drag full stacks: buttons 8, 9, 10) is rejected.
        inv.cursor = Some(ItemStack::new(4, 2, 0));
        inv.click_slot(SLOT_OUTSIDE, encode_quick_craft_button(0, 2), ClickMode::QuickCraft);
        assert!(!inv.is_dragging());
        inv.click_slot(10, encode_quick_craft_button(1, 2), ClickMode::QuickCraft);
        inv.click_slot(11, encode_quick_craft_button(1, 2), ClickMode::QuickCraft);
        inv.click_slot(SLOT_OUTSIDE, encode_quick_craft_button(2, 2), ClickMode::QuickCraft);
        assert_eq!(inv.get_slot(10), None);
        assert_eq!(inv.get_slot(11), None);
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 2, 0)));

        // Creative Mode 5 drag_mode == 2 succeeds and places full max stacks!
        inv.set_creative(true);
        inv.click_slot(SLOT_OUTSIDE, encode_quick_craft_button(0, 2), ClickMode::QuickCraft);
        assert!(inv.is_dragging());
        inv.click_slot(10, encode_quick_craft_button(1, 2), ClickMode::QuickCraft);
        inv.click_slot(11, encode_quick_craft_button(1, 2), ClickMode::QuickCraft);
        inv.click_slot(SLOT_OUTSIDE, encode_quick_craft_button(2, 2), ClickMode::QuickCraft);
        assert!(!inv.is_dragging());
        assert_eq!(inv.get_slot(10), Some(&ItemStack::new(4, 64, 0)));
        assert_eq!(inv.get_slot(11), Some(&ItemStack::new(4, 64, 0)));
    }

    #[test]
    fn brewing_stand_ingredient_validation_and_occupied_slot_quick_move() {
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(372, 4, 0))); // nether wart
        inv.set_slot(SLOT_MAIN_START + 1, Some(ItemStack::new(349, 2, 3))); // pufferfish
        inv.set_slot(SLOT_MAIN_START + 2, Some(ItemStack::new(349, 2, 0))); // raw cod (NOT ingredient!)

        let mut stand = OpenContainer::open_for_player(
            13,
            WINDOW_TYPE_BREWING_STAND,
            "Brewing Stand",
            4,
            &inv,
        );

        // Slot 3 rejects cobblestone and raw cod (349:0), accepts nether wart (372) and pufferfish (349:3).
        inv.cursor = Some(ItemStack::new(4, 5, 0));
        stand.click_slot(&mut inv, 3, 0, ClickMode::Pickup);
        assert_eq!(stand.slots[3], None);
        inv.cursor = Some(ItemStack::new(349, 2, 0));
        stand.click_slot(&mut inv, 3, 0, ClickMode::Pickup);
        assert_eq!(stand.slots[3], None);
        inv.cursor = None;

        // Shift-click nether wart (slot 4) into empty slot 3 -> moves into slot 3.
        stand.click_slot(&mut inv, 4, 0, ClickMode::QuickMove);
        assert_eq!(stand.slots[3], Some(ItemStack::new(372, 4, 0)));
        assert_eq!(stand.slots[4], None);

        // ContainerBrewingStand.java:70: when slot 3 ALREADY has an item, shift-clicking another
        // ingredient (pufferfish in slot 5) does NOT enter slot 3 — it falls through to hotbar (slot 31)!
        stand.click_slot(&mut inv, 5, 0, ClickMode::QuickMove);
        assert_eq!(stand.slots[3], Some(ItemStack::new(372, 4, 0)));
        assert_eq!(stand.slots[31], Some(ItemStack::new(349, 2, 3)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START), Some(&ItemStack::new(349, 2, 3)));
    }

    #[test]
    fn enchanting_beacon_merchant_dispenser_hopper_validation_and_quick_move() {
        // 1. Enchanting Table: slot 0 limit 1, slot 1 lapis-only (351:4)
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(351, 8, 4))); // lapis
        inv.set_slot(SLOT_MAIN_START + 1, Some(ItemStack::new(340, 3, 0))); // 3 books
        let mut ench = OpenContainer::open_for_player(
            14,
            WINDOW_TYPE_ENCHANTING_TABLE,
            "Enchant",
            0,
            &inv,
        );
        assert_eq!(ench.slot_count, 2);
        // Slot 1 rejects non-lapis dye (351:1 red dye)
        inv.cursor = Some(ItemStack::new(351, 5, 1));
        ench.click_slot(&mut inv, 1, 0, ClickMode::Pickup);
        assert_eq!(ench.slots[1], None);
        // Slot 0 caps placement at 1
        inv.cursor = Some(ItemStack::new(340, 5, 0));
        ench.click_slot(&mut inv, 0, 0, ClickMode::Pickup);
        assert_eq!(ench.slots[0], Some(ItemStack::new(340, 1, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(340, 4, 0)));
        ench.slots[0] = None;
        inv.cursor = None;
        // Shift-click lapis -> slot 1; shift-click 3 books -> puts 1 in slot 0, leaves 2 in player inv
        ench.click_slot(&mut inv, 2, 0, ClickMode::QuickMove);
        assert_eq!(ench.slots[1], Some(ItemStack::new(351, 8, 4)));
        ench.click_slot(&mut inv, 3, 0, ClickMode::QuickMove);
        assert_eq!(ench.slots[0], Some(ItemStack::new(340, 1, 0)));
        assert_eq!(ench.slots[3], Some(ItemStack::new(340, 2, 0)));

        // 2. Beacon: slot 0 accepts 264/265/266/388 (limit 1); QuickMove only moves count == 1
        let mut binv = PlayerInventory::new();
        binv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(264, 2, 0))); // 2 diamonds -> hotbar!
        binv.set_slot(SLOT_MAIN_START + 1, Some(ItemStack::new(388, 1, 0))); // 1 emerald -> slot 0!
        let mut beacon = OpenContainer::open_for_player(15, WINDOW_TYPE_BEACON, "Beacon", 1, &binv);
        binv.cursor = Some(ItemStack::new(4, 1, 0));
        beacon.click_slot(&mut binv, 0, 0, ClickMode::Pickup);
        assert_eq!(beacon.slots[0], None); // rejects cobble
        binv.cursor = None;
        beacon.click_slot(&mut binv, 1, 0, ClickMode::QuickMove);
        assert_eq!(beacon.slots[0], None); // count == 2 does NOT enter beacon slot 0
        assert_eq!(binv.get_slot(SLOT_HOTBAR_START), Some(&ItemStack::new(264, 2, 0)));
        beacon.click_slot(&mut binv, 2, 0, ClickMode::QuickMove);
        assert_eq!(beacon.slots[0], Some(ItemStack::new(388, 1, 0)));

        // 3. Dispenser (9 slots) & Hopper (5 slots): forward into container, reverse into player
        let mut dinv = PlayerInventory::new();
        dinv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(262, 16, 0)));
        let mut disp =
            OpenContainer::open_for_player(16, WINDOW_TYPE_DISPENSER, "Dispenser", 0, &dinv);
        assert_eq!(disp.slot_count, 9);
        disp.click_slot(&mut dinv, 9, 0, ClickMode::QuickMove);
        assert_eq!(disp.slots[0], Some(ItemStack::new(262, 16, 0)));
        disp.click_slot(&mut dinv, 0, 0, ClickMode::QuickMove);
        assert_eq!(dinv.get_slot(SLOT_HOTBAR_END), Some(&ItemStack::new(262, 16, 0)));

        let mut hop = OpenContainer::open_for_player(17, WINDOW_TYPE_HOPPER, "Hopper", 0, &dinv);
        assert_eq!(hop.slot_count, 5);
        hop.click_slot(&mut dinv, 40, 0, ClickMode::QuickMove); // hotbar 8 -> slot 0
        assert_eq!(hop.slots[0], Some(ItemStack::new(262, 16, 0)));
    }

    #[test]
    fn swap_hotbar_and_pickup_all_respect_virtual_output_slots_and_remaining_items() {
        // 1. Mode 2 SwapHotbar NEVER places hotbar items into empty output slots (craft/anvil/villager)
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_HOTBAR_START, Some(ItemStack::new(264, 5, 0)));
        inv.click_slot(SLOT_CRAFT_RESULT as i16, 0, ClickMode::SwapHotbar);
        assert_eq!(inv.get_slot(SLOT_CRAFT_RESULT), None);
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START), Some(&ItemStack::new(264, 5, 0)));

        for (wid, wtype) in [(18u8, WINDOW_TYPE_ANVIL), (19u8, WINDOW_TYPE_VILLAGER)] {
            let mut c = OpenContainer::open_for_player(wid, wtype, "Out", 0, &inv);
            c.click_slot(&mut inv, 2, 0, ClickMode::SwapHotbar);
            assert_eq!(c.slots[2], None);
            assert_eq!(inv.get_slot(SLOT_HOTBAR_START), Some(&ItemStack::new(264, 5, 0)));

            // Exact vanilla 1.8.9 `Container.java:332, 353`: neither `ContainerRepair` nor
            // `ContainerMerchant` overrides `canMergeSlot`, so Mode 6 `PickupAll` gathers from
            // takeable slot 2 as well as the player inventory!
            c.slots[2] = Some(ItemStack::new(264, 3, 0));
            inv.cursor = Some(ItemStack::new(264, 2, 0));
            c.click_slot(&mut inv, 0, 0, ClickMode::PickupAll); // slot 0 is empty
            assert_eq!(c.slots[2], None);
            assert_eq!(inv.cursor, Some(ItemStack::new(264, 10, 0))); // 2 + 3 (slot 2) + 5 (hotbar)
            // Restore hotbar for next iteration
            inv.cursor = None;
            inv.set_slot(SLOT_HOTBAR_START, Some(ItemStack::new(264, 5, 0)));
        }

        // 2. Book cloning in 2x2 crafting leaves original Written Book (387) in crafting grid!
        let mut book_inv = PlayerInventory::new();
        let mut book_nbt = NbtCompound::new();
        book_nbt.set_string("title", "Original");
        book_nbt.set_string("author", "Steve");
        book_nbt.set_int("generation", 0);
        let written = ItemStack::with_nbt(387, 1, 0, book_nbt);
        book_inv.set_slot(1, Some(written.clone()));
        book_inv.set_slot(2, Some(ItemStack::new(386, 1, 0))); // Book and Quill
        book_inv.refresh_craft_result();
        assert_eq!(book_inv.get_slot(0).map(|s| s.item_id), Some(387));

        book_inv.click_slot(0, 0, ClickMode::Pickup);
        assert_eq!(book_inv.cursor.as_ref().map(|s| s.item_id), Some(387));
        assert_eq!(
            book_inv
                .cursor
                .as_ref()
                .and_then(|s| s.nbt.as_ref())
                .and_then(|n| n.get_int("generation")),
            Some(1)
        );
        // Original written book MUST remain in slot 1 (RecipeBookCloning.getRemainingItems)!
        assert_eq!(book_inv.get_slot(1), Some(&written));
        assert_eq!(book_inv.get_slot(2), None);
    }

    #[test]
    fn swap_hotbar_allows_non_empty_cursor_and_ignores_slot_stack_limit_189() {
        // Exact vanilla Container.java:274-304:
        // 1) Mode 2 works while cursor holds an item (no cursor == null guard).
        // 2) Mode 2 places stacked valid items (e.g. 16 pumpkins) into helmet slot 5
        //    without checking `stackSize <= getItemStackLimit()`.
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(1, 12, 0))); // 12 stone in slot 9
        inv.set_slot(SLOT_HOTBAR_START, Some(ItemStack::new(4, 8, 0))); // 8 cobble in hotbar 0
        inv.set_slot(SLOT_HOTBAR_START + 1, Some(ItemStack::new(86, 16, 0))); // 16 pumpkins in hotbar 1
        inv.cursor = Some(ItemStack::new(5, 4, 0)); // non-empty cursor!

        inv.click_slot(SLOT_MAIN_START as i16, 0, ClickMode::SwapHotbar);
        assert_eq!(inv.get_slot(SLOT_MAIN_START), Some(&ItemStack::new(4, 8, 0)));
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START), Some(&ItemStack::new(1, 12, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(5, 4, 0)));

        inv.click_slot(SLOT_ARMOR_HELMET as i16, 1, ClickMode::SwapHotbar);
        assert_eq!(
            inv.get_slot(SLOT_ARMOR_HELMET),
            Some(&ItemStack::new(86, 16, 0))
        );
        assert_eq!(inv.get_slot(SLOT_HOTBAR_START + 1), None);
    }

    #[test]
    fn wave12a_horse_drag_split_respects_horse_can_wear_armor() {
        // Donkey/Mule (`horse_can_wear_armor = false`, 17 slots): Mode 5 QuickCraft MUST reject
        // dragging Horse Armor onto slot 1 (ContainerHorseInventory.java:26-28).
        let mut inv = PlayerInventory::new();
        let mut donkey = OpenContainer::open_for_player(20, WINDOW_TYPE_HORSE, "Donkey", 17, &inv);
        donkey.horse_can_wear_armor = false;

        // Right-drag (mode 1) 2 Diamond Horse Armor across slot 1 (rejected) and chest slot 2 (accepted).
        inv.cursor = Some(ItemStack::new(419, 2, 0));
        donkey.click_slot(&mut inv, SLOT_OUTSIDE, encode_quick_craft_button(0, 1), ClickMode::QuickCraft);
        donkey.click_slot(&mut inv, 1, encode_quick_craft_button(1, 1), ClickMode::QuickCraft);
        donkey.click_slot(&mut inv, 2, encode_quick_craft_button(1, 1), ClickMode::QuickCraft);
        donkey.click_slot(&mut inv, SLOT_OUTSIDE, encode_quick_craft_button(2, 1), ClickMode::QuickCraft);
        assert_eq!(donkey.slots[1], None, "donkey/mule must reject horse armor in slot 1 on drag");
        assert_eq!(donkey.slots[2], Some(ItemStack::new(419, 1, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(419, 1, 0)));

        // Left-drag (mode 0) onto donkey slot 1 alone also leaves slot 1 empty.
        donkey.click_slot(&mut inv, SLOT_OUTSIDE, encode_quick_craft_button(0, 0), ClickMode::QuickCraft);
        donkey.click_slot(&mut inv, 1, encode_quick_craft_button(1, 0), ClickMode::QuickCraft);
        donkey.click_slot(&mut inv, SLOT_OUTSIDE, encode_quick_craft_button(2, 0), ClickMode::QuickCraft);
        assert_eq!(donkey.slots[1], None);
        assert_eq!(inv.cursor, Some(ItemStack::new(419, 1, 0)));

        // Regular horse (`horse_can_wear_armor = true`): dragging horse armor onto slot 1 succeeds!
        let mut horse = OpenContainer::open_for_player(21, WINDOW_TYPE_HORSE, "Horse", 2, &inv);
        assert!(horse.horse_can_wear_armor);
        inv.cursor = Some(ItemStack::new(419, 1, 0));
        horse.click_slot(&mut inv, SLOT_OUTSIDE, encode_quick_craft_button(0, 1), ClickMode::QuickCraft);
        horse.click_slot(&mut inv, 1, encode_quick_craft_button(1, 1), ClickMode::QuickCraft);
        horse.click_slot(&mut inv, SLOT_OUTSIDE, encode_quick_craft_button(2, 1), ClickMode::QuickCraft);
        assert_eq!(horse.slots[1], Some(ItemStack::new(419, 1, 0)));
        assert_eq!(inv.cursor, None);
    }

    #[test]
    fn wave12a_open_container_apply_set_slot_updates_cursor_for_any_slot_on_window_minus_one() {
        // NetHandlerPlayClient.handleSetSlot (:871-872) & player_inv.rs:295:
        // `window_id == -1` updates cursor unconditionally regardless of `slot`.
        let mut inv = PlayerInventory::new();
        let mut chest = OpenContainer::new(5, WINDOW_TYPE_CHEST, "Chest", 27);
        chest.slots[0] = Some(ItemStack::new(1, 4, 0));

        chest.apply_set_slot(-1, 0, Some(ItemStack::new(264, 7, 0)), &mut inv);
        assert_eq!(inv.cursor, Some(ItemStack::new(264, 7, 0)));
        assert_eq!(chest.slots[0], Some(ItemStack::new(1, 4, 0)));

        chest.apply_set_slot(-1, 42, Some(ItemStack::new(4, 16, 0)), &mut inv);
        assert_eq!(inv.cursor, Some(ItemStack::new(4, 16, 0)));

        chest.apply_set_slot(-1, -1, None, &mut inv);
        assert_eq!(inv.cursor, None);
    }

    #[test]
    fn wave12a_brewing_stand_full_stack_decr_on_right_click_and_throw() {
        // TileEntityBrewingStand.java:206-214: `decrStackSize` removes and returns the ENTIRE
        // stack without splitting for all 4 brewing stand slots (0..=3), while mirrored player
        // inventory slots (4..40) still split normally.
        let mut inv = PlayerInventory::new();
        inv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(372, 10, 0))); // 10 nether wart in player slot 4
        let mut stand = OpenContainer::open_for_player(
            22,
            WINDOW_TYPE_BREWING_STAND,
            "Brewing Stand",
            4,
            &inv,
        );

        // 1. Ingredient slot 3: right-click takes ALL 10 (no splitting).
        stand.slots[3] = Some(ItemStack::new(372, 10, 0));
        stand.click_slot(&mut inv, 3, 1, ClickMode::Pickup);
        assert_eq!(inv.cursor, Some(ItemStack::new(372, 10, 0)));
        assert_eq!(stand.slots[3], None);

        // Right-click placing onto empty slot 3 still places 1 (uses putStack, not decrStackSize).
        stand.click_slot(&mut inv, 3, 1, ClickMode::Pickup);
        assert_eq!(stand.slots[3], Some(ItemStack::new(372, 1, 0)));
        assert_eq!(inv.cursor, Some(ItemStack::new(372, 9, 0)));
        inv.cursor = None;

        // 2. Ingredient slot 3: Q drop (button 0) drops ALL 10 (no splitting).
        stand.slots[3] = Some(ItemStack::new(372, 10, 0));
        stand.click_slot(&mut inv, 3, 0, ClickMode::Throw);
        assert_eq!(stand.slots[3], None);

        // 3. Bottle slot 0 (with stacked glass bottles from shift-click): right-click & Q take ALL.
        stand.slots[0] = Some(ItemStack::new(374, 3, 0));
        stand.click_slot(&mut inv, 0, 1, ClickMode::Pickup);
        assert_eq!(inv.cursor, Some(ItemStack::new(374, 3, 0)));
        assert_eq!(stand.slots[0], None);
        inv.cursor = None;

        stand.slots[0] = Some(ItemStack::new(374, 3, 0));
        stand.click_slot(&mut inv, 0, 0, ClickMode::Throw);
        assert_eq!(stand.slots[0], None);

        // 4. Mirrored player slot 4 (10 nether wart): right-click splits 5/5, Q drops 1 (5 -> 4).
        stand.click_slot(&mut inv, 4, 1, ClickMode::Pickup);
        assert_eq!(inv.cursor, Some(ItemStack::new(372, 5, 0)));
        assert_eq!(stand.slots[4], Some(ItemStack::new(372, 5, 0)));
        assert_eq!(inv.get_slot(SLOT_MAIN_START), Some(&ItemStack::new(372, 5, 0)));
        inv.cursor = None;

        stand.click_slot(&mut inv, 4, 0, ClickMode::Throw);
        assert_eq!(stand.slots[4], Some(ItemStack::new(372, 4, 0)));
        assert_eq!(inv.get_slot(SLOT_MAIN_START), Some(&ItemStack::new(372, 4, 0)));
    }

    #[test]
    fn wave12a_pickup_all_can_merge_slot_only_excludes_player_and_workbench_craft_result() {
        // Container.java:332, 353 (server 327, 348): only `ContainerPlayer` and
        // `ContainerWorkbench` override `canMergeSlot` to exclude slot 0.
        // 1. Player 2x2 craft result (slot 0) is excluded.
        let mut pinv = PlayerInventory::new();
        pinv.set_slot(SLOT_CRAFT_RESULT, Some(ItemStack::new(5, 4, 0)));
        pinv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(5, 6, 0)));
        pinv.cursor = Some(ItemStack::new(5, 2, 0));
        pinv.click_slot(10, 0, ClickMode::PickupAll); // slot 10 is empty
        assert_eq!(pinv.get_slot(SLOT_CRAFT_RESULT), Some(&ItemStack::new(5, 4, 0)));
        assert_eq!(pinv.cursor, Some(ItemStack::new(5, 8, 0)));

        // 2. Workbench 3x3 craft result (slot 0) is excluded.
        let mut winv = PlayerInventory::new();
        winv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(5, 6, 0)));
        let mut bench = OpenContainer::open_for_player(23, WINDOW_TYPE_CRAFTING_TABLE, "Crafting", 0, &winv);
        bench.slots[0] = Some(ItemStack::new(5, 4, 0));
        winv.cursor = Some(ItemStack::new(5, 2, 0));
        bench.click_slot(&mut winv, 1, 0, ClickMode::PickupAll); // grid slot 1 is empty
        assert_eq!(bench.slots[0], Some(ItemStack::new(5, 4, 0)));
        assert_eq!(winv.cursor, Some(ItemStack::new(5, 8, 0)));

        // 3. Anvil (`anvil_can_take == true`) gathers from slot 2; when `!anvil_can_take`,
        // `Slot.canTakeStack` blocks gathering from slot 2 even when double-clicking slot 2.
        let mut ainv = PlayerInventory::new();
        ainv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(264, 5, 0)));
        let mut anvil = OpenContainer::open_for_player(24, WINDOW_TYPE_ANVIL, "Repair", 0, &ainv);
        anvil.slots[2] = Some(ItemStack::new(264, 3, 0));
        anvil.anvil_can_take = false;
        ainv.cursor = Some(ItemStack::new(264, 2, 0));
        anvil.click_slot(&mut ainv, 2, 0, ClickMode::PickupAll); // untakeable slot 2 triggers gather
        assert_eq!(anvil.slots[2], Some(ItemStack::new(264, 3, 0))); // skipped by canTakeStack
        assert_eq!(ainv.cursor, Some(ItemStack::new(264, 7, 0))); // gathered 5 from player inv

        anvil.anvil_can_take = true;
        anvil.click_slot(&mut ainv, 0, 0, ClickMode::PickupAll); // slot 0 is empty
        assert_eq!(anvil.slots[2], None); // gathered!
        assert_eq!(ainv.cursor, Some(ItemStack::new(264, 10, 0)));

        // 4. Villager output slot 2 IS gathered by Mode 6 PickupAll.
        let mut vinv = PlayerInventory::new();
        vinv.set_slot(SLOT_MAIN_START, Some(ItemStack::new(388, 4, 0)));
        let mut villager = OpenContainer::open_for_player(25, WINDOW_TYPE_VILLAGER, "Villager", 0, &vinv);
        villager.slots[2] = Some(ItemStack::new(388, 3, 0));
        vinv.cursor = Some(ItemStack::new(388, 1, 0));
        villager.click_slot(&mut vinv, 0, 0, ClickMode::PickupAll);
        assert_eq!(villager.slots[2], None);
        assert_eq!(vinv.cursor, Some(ItemStack::new(388, 8, 0)));
    }
}

