//! 1-to-1 port of the 9 remaining vanilla Minecraft 1.8.9 GUI screens:
//! 1. **Skin Customization** (`GuiCustomizeSkin`): 7 bitmask toggles matching `C15 ClientSettings`
//!    `displayed_skin_parts: u8` (`0x01`..`0x40`) + `"Done"`.
//! 2. **Chat Settings** (`ScreenChatOptions`): 2-column grid of all 10 vanilla chat controls
//!    (Visibility, Colors, Web Links, Opacity, Prompt on Links, Scale, Focused Height,
//!    Unfocused Height, Width, Reduced Debug Info) + `"Done"`.
//! 3. **Superflat Customization & Presets** (`GuiCreateFlatWorld` + `GuiFlatPresets`):
//!    layer list with selection & removal plus all 9 vanilla 1.8.9 presets (`Classic Flat`,
//!    `Tunnelers' Dream`, `Water World`, `Overworld`, `Snowy Kingdom`, `Bottomless Pit`,
//!    `Desert`, `Redstone Ready`, `The Void`).
//! 4. **Rename World** (`GuiRenameWorld`): [`crate::debug_and_widgets::GuiTextField`] + `"Rename"` + `"Cancel"`.
//! 5. **Spectator Menu HUD** (`GuiSpectator`): 9-slot hotbar-style bottom-center wheel with
//!    fade alpha, category prompt, and slot selection (`Root`, `TeleportToPlayer`, `TeleportToTeam`).
//! 6. **End Poem & Credits** (`GuiWinGame`): scrolling `§`-colored End Poem & Credits over
//!    scrolling dark `options_background.png` with two-piece `title/minecraft.png` banner.
//! 7. **Confirm Open Link** (`GuiConfirmOpenLink`): URL confirmation with security warning and
//!    `"Yes"` / `"Copy to Clipboard"` / `"No"` buttons.
//! 8. **Downloading Terrain** (`GuiDownloadTerrain`): `"Downloading terrain"` centered over
//!    tiled `options_background.png`.
//! 9. **Customize World** (`GuiCustomizeWorldScreen`): sea level (`63`) slider, structure & lake
//!    toggles, `reset_defaults()`, and `"Defaults"` / `"Done"` / `"Cancel"` buttons.

pub use crate::components::background::{OPTIONS_BG_RECESSED_TINT, OPTIONS_BG_TINT};
pub use crate::components::buttons::{UV_SLIDER_KNOB_LEFT, UV_SLIDER_KNOB_RIGHT};
use crate::components::{push_scaled_gradient_rect, push_scaled_rect};
use crate::components::background::push_scrolled_background;
use crate::quad::UiDrawList;
#[cfg(test)]
use crate::quad::measure_text;
use crate::screens::{ScreenDrawBatches, ScreenTexture};
use crate::vanilla_hud::sprite_uv;
#[cfg(test)]
use crate::vanilla_hud::ScaledResolution;

// ============================================================================
// Shared Vanilla 1.8.9 Constants & Palette
// ============================================================================

/// Vanilla `GuiWinGame` dark scrolling `options_background.png` tint.
pub const WIN_GAME_BG_TINT: [f32; 4] = [44.0 / 255.0, 44.0 / 255.0, 44.0 / 255.0, 1.0];

/// Vanilla `GuiOptionButton` / `GuiOptionSlider` column width (`150` scaled GUI px).
pub const OPTION_BUTTON_WIDTH: i32 = 150;
/// Vanilla `title/minecraft.png` left-half UV `(0, 0, 155, 44)`.
pub const UV_TITLE_LEFT: [f32; 4] = sprite_uv(0, 0, 155, 44);
/// Vanilla `title/minecraft.png` right-half UV `(0, 45, 155, 44)`.
pub const UV_TITLE_RIGHT: [f32; 4] = sprite_uv(0, 45, 155, 44);

/// `C15PacketClientSettings` `displayed_skin_parts` bitmask flags (`EnumPlayerModelParts`).
pub const SKIN_PART_CAPE: u8 = 0x01;
pub const SKIN_PART_JACKET: u8 = 0x02;
pub const SKIN_PART_LEFT_SLEEVE: u8 = 0x04;
pub const SKIN_PART_RIGHT_SLEEVE: u8 = 0x08;
pub const SKIN_PART_LEFT_PANTS: u8 = 0x10;
pub const SKIN_PART_RIGHT_PANTS: u8 = 0x20;
pub const SKIN_PART_HAT: u8 = 0x40;
/// All 7 vanilla 1.8.9 skin customization parts enabled (`0x7F`).
pub const SKIN_PART_ALL: u8 = 0x7F;

/// Vanilla `GameSettings.chatHeightUnfocused` default (`0.44366196F`, yields `90px`).
pub const DEFAULT_CHAT_UNFOCUSED_HEIGHT: f32 = 0.443_661_96;
/// Vanilla `GuiNewChat.calculateChatboxWidth` pixel bounds (`40..=320`).
pub const CHAT_WIDTH_MIN_PX: i32 = 40;
pub const CHAT_WIDTH_MAX_PX: i32 = 320;
/// Vanilla `GuiNewChat.calculateChatboxHeight` pixel bounds (`20..=180`).
pub const CHAT_HEIGHT_MIN_PX: i32 = 20;
pub const CHAT_HEIGHT_MAX_PX: i32 = 180;

/// Vanilla `GuiCreateFlatWorld` list layout constants.
pub const FLAT_LIST_TOP: i32 = 43;
pub const FLAT_LIST_BOTTOM_MARGIN: i32 = 60;
pub const FLAT_ROW_HEIGHT: i32 = 24;
/// Vanilla `GuiFlatPresets` list layout constants.
pub const FLAT_PRESETS_LIST_TOP: i32 = 80;
pub const FLAT_PRESETS_LIST_BOTTOM_MARGIN: i32 = 37;
pub const FLAT_PRESETS_ROW_HEIGHT: i32 = 24;

/// Number of slots in the vanilla `GuiSpectator` hotbar wheel.
pub const SPECTATOR_SLOT_COUNT: usize = 9;

/// Vanilla `GuiWinGame` default scroll speed (`0.5` scaled GUI px per tick).
pub const WIN_GAME_DEFAULT_SPEED: f32 = 0.5;
/// Vanilla `GuiWinGame` line height (`12` scaled GUI px per line).
pub const WIN_GAME_LINE_HEIGHT: f32 = 12.0;

/// Vanilla `GuiCustomizeWorldScreen` sea level bounds (`1..=255`, default `63`).
pub const WORLD_SEA_LEVEL_MIN: i32 = 1;
pub const WORLD_SEA_LEVEL_MAX: i32 = 255;
pub const WORLD_SEA_LEVEL_DEFAULT: i32 = 63;

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const TRANSPARENT_BLACK: [f32; 4] = [0.0, 0.0, 0.0, 0.0];
const LABEL_GRAY: [f32; 4] = [160.0 / 255.0, 160.0 / 255.0, 160.0 / 255.0, 1.0];
// Exact GuiConfirmOpenLink.java:46 warning text color `16764108` (`0xFFCCCC`).
const LINK_WARNING_RED: [f32; 4] = [1.0, 204.0 / 255.0, 204.0 / 255.0, 1.0];
const SELECTION_BORDER_GRAY: [f32; 4] = [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0];
const UV_STATS_SLOT_BG: [f32; 4] = sprite_uv(0, 0, 18, 18);
const SCROLLBAR_WIDTH: i32 = 6;
const SCROLLBAR_MIN_THUMB_HEIGHT: i32 = 32;
const SCROLLBAR_THUMB_BASE: [f32; 4] = [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0];
const SCROLLBAR_THUMB_HIGHLIGHT: [f32; 4] = [192.0 / 255.0, 192.0 / 255.0, 192.0 / 255.0, 1.0];

mod skin;
pub use skin::*;
mod chat;
pub use chat::*;
pub use valkyria_core::biomes::{
    biome_id_by_name as vanilla_189_biome_id, biome_name as vanilla_189_biome_name,
};

mod flat_world;
pub use flat_world::*;
mod rename_world;
pub use rename_world::*;
mod spectator;
pub use spectator::*;
mod credits;
pub use credits::*;
mod dialogs;
pub use dialogs::*;
mod customize_world;
pub use customize_world::*;

// ============================================================================
// Internal Shared Geometry & Math Helpers
// ============================================================================


#[allow(clippy::too_many_arguments)]
fn push_slot_overlays_and_scrollbar(
    out: &mut ScreenDrawBatches,
    gui_width: i32,
    gui_height: i32,
    top: i32,
    bottom: i32,
    content_h: i32,
    scroll_px: i32,
    max_scroll: i32,
    scrollbar_x: i32,
    gui_scale: f32,
) {
    let mut caps = UiDrawList::new();
    push_scrolled_background(&mut caps, 0, 0, gui_width, top, gui_scale, false, 0);
    push_scrolled_background(&mut caps, 0, bottom, gui_width, (gui_height - bottom).max(0), gui_scale, false, 0);
    out.push(ScreenTexture::OptionsBackground, caps);

    let mut solid = UiDrawList::new();
    if bottom > top {
        push_scaled_gradient_rect(&mut solid, 0, top, gui_width, 4, BLACK, TRANSPARENT_BLACK, gui_scale);
        push_scaled_gradient_rect(&mut solid, 0, bottom - 4, gui_width, 4, TRANSPARENT_BLACK, BLACK, gui_scale);
    }

    if max_scroll > 0 && bottom > top {
        let track_h = bottom - top;
        let sb_x = scrollbar_x.clamp(0, (gui_width - SCROLLBAR_WIDTH).max(0));
        push_scaled_rect(&mut solid, sb_x, top, SCROLLBAR_WIDTH, track_h, BLACK, gui_scale);
        // Exact GuiSlot.java:194-199 scrollbar thumb clamping (safe even when track_h < 32)
        let max_thumb = (track_h - 8).max(1);
        let min_thumb = SCROLLBAR_MIN_THUMB_HEIGHT.min(max_thumb);
        let thumb_h = (((track_h as i64) * (track_h as i64) / (content_h.max(1) as i64)) as i32)
            .clamp(min_thumb, max_thumb);
        let thumb_travel = (track_h - thumb_h).max(0);
        let thumb_y = (top + ((scroll_px as i64) * (thumb_travel as i64) / (max_scroll.max(1) as i64)) as i32)
            .clamp(top, bottom - thumb_h);
        push_scaled_rect(
            &mut solid,
            sb_x,
            thumb_y,
            SCROLLBAR_WIDTH,
            thumb_h,
            SCROLLBAR_THUMB_BASE,
            gui_scale,
        );
        if thumb_h > 1 {
            push_scaled_rect(
                &mut solid,
                sb_x,
                thumb_y,
                SCROLLBAR_WIDTH - 1,
                thumb_h - 1,
                SCROLLBAR_THUMB_HIGHLIGHT,
                gui_scale,
            );
        }
    }

    out.push(ScreenTexture::Solid, solid);
}

#[cfg(test)]
mod tests;
