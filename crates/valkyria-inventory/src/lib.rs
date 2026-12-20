//! Minecraft 1.8.9 player inventory, container windows, and client-side slot-click prediction.

pub mod advanced_containers;
pub mod hopper;
pub mod player_inv;
pub mod recipes;
pub mod window;

pub use hopper::{
    HOPPER_SLOTS, HOPPER_TRANSFER_COOLDOWN, HopperFacing, HopperInventory, HopperState,
    SimpleInventory, hopper_can_combine, is_inventory_empty, is_inventory_full,
    put_stack_in_inventory_all_slots,
};

pub use player_inv::{
    PLAYER_INV_SLOT_COUNT, PLAYER_STORAGE_SLOT_COUNT, PLAYER_WINDOW_ID, PlayerInventory,
    SLOT_ARMOR_BOOTS, SLOT_ARMOR_CHESTPLATE, SLOT_ARMOR_END, SLOT_ARMOR_HELMET,
    SLOT_ARMOR_LEGGINGS, SLOT_ARMOR_RANGE, SLOT_ARMOR_START, SLOT_CRAFT_END, SLOT_CRAFT_RANGE,
    SLOT_CRAFT_RESULT, SLOT_CRAFT_START, SLOT_HOTBAR_COUNT, SLOT_HOTBAR_END, SLOT_HOTBAR_RANGE,
    SLOT_HOTBAR_START, SLOT_MAIN_COUNT, SLOT_MAIN_END, SLOT_MAIN_RANGE, SLOT_MAIN_START,
    armor_item_points, armor_slot_for_item, is_valid_player_slot_item, player_slot_stack_limit,
};
pub use window::{
    ClickMode, ClickRequest, OpenContainer, QuickCraftState, SLOT_OUTSIDE, WINDOW_TYPE_ANVIL,
    WINDOW_TYPE_BEACON, WINDOW_TYPE_BREWING_STAND, WINDOW_TYPE_CHEST, WINDOW_TYPE_CONTAINER,
    WINDOW_TYPE_CRAFTING_TABLE, WINDOW_TYPE_DISPENSER, WINDOW_TYPE_DROPPER,
    WINDOW_TYPE_ENCHANTING_TABLE, WINDOW_TYPE_FURNACE, WINDOW_TYPE_HOPPER, WINDOW_TYPE_HORSE,
    WINDOW_TYPE_VILLAGER, can_add_item_to_slot, click_slot, compute_stack_size,
    effective_container_slots, encode_quick_craft_button, extract_drag_mode, get_drag_event,
    is_potion_ingredient, is_valid_drag_mode, items_match,
};
