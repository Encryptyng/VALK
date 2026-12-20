//! 1-to-1 port of vanilla Minecraft 1.8.9 interactive container GUIs and the Creative Mode
//! Inventory (`GuiContainerCreative`, `GuiCrafting`, `GuiFurnace`, `GuiRepair`,
//! `GuiEnchantment`, `GuiBrewingStand`, `GuiDispenser`, `GuiHopper`).
//!
//! Every screen provides:
//! - Exact 1.8.9 pixel coordinates, panel dimensions, and 256×256 vanilla GUI texture UV constants.
//! - Non-overlapping slot / widget hit-testers matching `GuiContainer.isPointInRegion`.
//! - Self-contained [`crate::ScreenDrawBatches`] builders producing finite, GPU-ready `UiVertex` quads
//!   compatible with the existing [`crate::UI_SHADER_WGSL`] pipeline.

// The live and preview containers share geometry, colors and texture coordinates.
pub use crate::extra_containers_ui::{
    ANVIL_RENAME_MAX_LEN,
    ENCHANTING_OPTION_COUNT,
    BREWING_TOTAL_TICKS,
    UV_CONTAINER_176X166,
    UV_HOPPER_BG,
    UV_ANVIL_INPUT_ENABLED,
    UV_ANVIL_INPUT_DISABLED,
    UV_ANVIL_CROSS,
    UV_ENCHANT_BUTTON_NORMAL as UV_ENCHANT_ROW_NORMAL,
    UV_ENCHANT_BUTTON_DISABLED as UV_ENCHANT_ROW_DISABLED,
    UV_ENCHANT_BUTTON_HOVERED as UV_ENCHANT_ROW_HOVERED,
    UV_BREWING_ARROW_FULL as UV_BREWING_ARROW,
    UV_BREWING_BUBBLES_FULL as UV_BREWING_BUBBLES,
    ANVIL_COST_OK_COLOR as ENCHANT_COST_OK_COLOR,
    ANVIL_COST_ERR_COLOR,
    ENCHANT_LEVEL_DIM_COLOR,
};

pub use crate::components::slots::{
    ANVIL_SLOT_COUNT, ANVIL_SLOT_POSITIONS, BREWING_SLOT_COUNT, BREWING_SLOT_POSITIONS,
    DISPENSER_SLOT_COUNT, DISPENSER_SLOT_POSITIONS, ENCHANTING_SLOT_COUNT, ENCHANTING_SLOT_POSITIONS,
    HOPPER_HEIGHT, HOPPER_SLOT_COUNT, HOPPER_SLOT_POSITIONS, anvil_origin, anvil_slot_at, brewing_origin,
    brewing_slot_at, dispenser_origin, dispenser_slot_at, enchanting_origin, enchanting_slot_at,
    hopper_origin, hopper_slot_at,
};
#[cfg(test)]
use crate::{
    OUTSIDE_CONTAINER_SLOT, calc_gui_scale,
    components::slots::{anvil_slot_pos, brewing_slot_pos, dispenser_slot_pos, enchanting_slot_pos, hopper_slot_pos},
    quad::UiDrawList,
    screens::{CONTAINER_WIDTH, INVENTORY_HEIGHT, ItemIconAtlas, ScreenDrawBatches, ScreenTexture, SlotItem},
    vanilla_hud::ScaledResolution,
};

use crate::vanilla_hud::sprite_uv;

// ============================================================================
// Exact Vanilla 1.8.9 Container Dimensions & Sprite Sheet UVs (256x256)
// ============================================================================

/// Vanilla `GuiContainerCreative.xSize` (`195`).
pub const CREATIVE_WIDTH: i32 = 195;
/// Vanilla `GuiContainerCreative.ySize` (`136`).
pub const CREATIVE_HEIGHT: i32 = 136;
/// Number of visible catalog grid columns in Creative mode (`9`).
pub const CREATIVE_GRID_COLS: usize = 9;
/// Number of visible catalog grid rows in Creative mode (`5`).
pub const CREATIVE_GRID_ROWS: usize = 5;
/// Total visible catalog slots (`9 × 5 = 45`).
pub const CREATIVE_VISIBLE_SLOTS: usize = CREATIVE_GRID_COLS * CREATIVE_GRID_ROWS;
/// Creative tab width (`28` scaled GUI px, `tabs.png`).
pub const CREATIVE_TAB_WIDTH: i32 = 28;
/// Creative tab clickable height (`28` scaled GUI px outside panel; `32` drawn when selected).
pub const CREATIVE_TAB_HEIGHT: i32 = 28;
/// Creative scrollbar thumb width (`12` px).
pub const CREATIVE_SCROLL_THUMB_W: i32 = 12;
/// Creative scrollbar thumb height (`15` px).
pub const CREATIVE_SCROLL_THUMB_H: i32 = 15;
/// Maximum search box query length in Creative Search tab (`GuiContainerCreative.java:195`).
pub const CREATIVE_SEARCH_MAX_LEN: usize = 15;

/// Vanilla `GuiCrafting` slot count (`1` output + `9` grid + `27` inv + `9` hotbar = `46`).
pub const CRAFTING_SLOT_COUNT: usize = 46;
/// Vanilla `GuiFurnace` slot count (`3` furnace + `27` inv + `9` hotbar = `39`).
pub const FURNACE_SLOT_COUNT: usize = 39;
// Exact 1.8.9 container texture UVs (`textures/gui/container/*.png`, 256×256)
/// `creative_inventory/tab_items.png` main 195×136 panel UV `(0, 0, 195, 136)`.
pub const UV_CREATIVE_BG: [f32; 4] = sprite_uv(0, 0, 195, 136);
/// `creative_inventory/tabs.png` enabled scrollbar knob `(232, 0, 12, 15)`.
pub const UV_CREATIVE_SCROLL_ENABLED: [f32; 4] = sprite_uv(232, 0, 12, 15);
/// `creative_inventory/tabs.png` disabled scrollbar knob `(244, 0, 12, 15)`.
pub const UV_CREATIVE_SCROLL_DISABLED: [f32; 4] = sprite_uv(244, 0, 12, 15);
/// `furnace.png` lit fire flame icon `(176, 0, 14, 14)`.
pub const UV_FURNACE_FLAME: [f32; 4] = sprite_uv(176, 0, 14, 14);
/// `furnace.png` filled cook progress arrow `(176, 14, 24, 17)`.
pub const UV_FURNACE_ARROW: [f32; 4] = sprite_uv(176, 14, 24, 17);

// Vanilla 1.8.9 GUI Palette Colors

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

mod creative;
pub use creative::*;
mod crafting;
pub use crafting::*;
mod furnace;
pub use furnace::*;
mod anvil;
pub use anvil::*;
mod enchanting;
pub use enchanting::*;
mod brewing_and_storage;
pub use brewing_and_storage::*;

#[cfg(test)]
mod tests;
