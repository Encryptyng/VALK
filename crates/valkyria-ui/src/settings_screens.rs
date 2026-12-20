//! Minecraft 1.8.9 Options sub-screens:
//! - **Video Settings** (`GuiVideoSettings.java` + `GuiOptionsRowList.java`):
//!   Adaptive 2-column grid of all 16 vanilla 1.8.9 video options (Graphics, Render Distance,
//!   Smooth Lighting, Max Framerate, 3D Anaglyph, View Bobbing, GUI Scale, Brightness, Clouds,
//!   Particles, Fullscreen, Use VSync, Mipmap Levels, Alternate Blocks, Use VBOs, Entity Shadows)
//!   plus FXAA, Done and Shaders.
//! - **Controls & Keybinds** (`GuiControls.java` + `GuiKeyBindingList.java`):
//!   Top controls (Invert Mouse, Sensitivity slider `*yawn*`..`HYPERSPEED!!!`, Touchscreen Mode),
//!   scrollable categorized list of all 33 vanilla 1.8.9 keybinds with interactive rebind
//!   (`> key <`), conflict highlighting (`§c`), per-row `"Reset"`, and bottom `"Done"` /
//!   `"Reset Keys"` buttons.
//! - **Music & Sounds** (`GuiScreenOptionsSounds.java`):
//!   Full-width 310px `Master Volume` slider (`OFF`..`100%`) + 2-column grid of all 8 vanilla
//!   sound categories (`Music`, `Jukebox/Noteblocks`, `Weather`, `Blocks`, `Hostile Creatures`,
//!   `Friendly Creatures`, `Players`, `Ambient/Environment`) + `"Done"`.
//! - **Chat Settings** (`ScreenChatOptions.java`):
//!   Exact 2-column grid of all 10 vanilla chat controls (Chat Visibility, Colors, Web Links,
//!   Opacity, Prompt on Links, Scale, Focused Height, Unfocused Height, Width, Reduced Debug Info)
//!   + `"Done"`.
//! - **Skin Customization** (`GuiCustomizeSkin.java`):
//!   All 7 vanilla `EnumPlayerModelParts` toggles (`Cape`, `Jacket`, `Left Sleeve`,
//!   `Right Sleeve`, `Left Pants Leg`, `Right Pants Leg`, `Hat`) + `"Done"`.
//!
//! Uses only authentic vanilla textures ([`ScreenTexture::OptionsBackground`],
//! [`ScreenTexture::GuiWidgets`], [`ScreenTexture::FontAscii`], and [`ScreenTexture::Solid`]
//! for `GuiSlot` scrollbars and 4px edge shadows) — zero procedural dirt fallbacks.

pub use crate::components::background::{OPTIONS_BG_RECESSED_TINT, OPTIONS_BG_TINT};
pub use crate::components::buttons::{UV_SLIDER_KNOB_LEFT, UV_SLIDER_KNOB_RIGHT, slider_ratio_at};
use crate::components::{push_scaled_gradient_rect, push_scaled_rect};
use crate::components::background::push_scrolled_background;
use crate::quad::{UiDrawList, measure_unicode_text, push_unicode_text};
use crate::screens::{ScreenDrawBatches, ScreenTexture};
#[cfg(test)]
use crate::vanilla_hud::ScaledResolution;

// ============================================================================
// Exact Vanilla 1.8.9 Constants & Colors
// ============================================================================

/// Vanilla `GuiOptionButton` / `GuiOptionSlider` column width (`150` scaled GUI px).
pub const OPTION_BUTTON_WIDTH: i32 = 150;
/// Vanilla `GuiScreenOptionsSounds` full-width Master Volume slider (`310` scaled GUI px).
pub const SOUND_MASTER_SLIDER_WIDTH: i32 = 310;

/// Vanilla render distance range (`2..=32` chunks on 64-bit JVM, `GameSettings.java:210`).
pub const RENDER_DISTANCE_MIN: u8 = 2;
pub const RENDER_DISTANCE_MAX: u8 = 32;
/// Vanilla max framerate range (`10..=260`, step `10`; `260` = Unlimited, `GameSettings.java:1089`).
pub const FRAMERATE_MIN: u16 = 10;
pub const FRAMERATE_MAX: u16 = 260;
pub const FRAMERATE_STEP: u16 = 10;
/// Vanilla mipmap levels range (`0..=4`, `GameSettings.java:1110`).
pub const MIPMAP_MIN: u8 = 0;
pub const MIPMAP_MAX: u8 = 4;

/// Vanilla `GuiKeyBindingList` vertical layout constants (`GuiKeyBindingList.java:18, 55, 60`).
pub const CONTROLS_LIST_TOP: i32 = 63;
pub const CONTROLS_LIST_BOTTOM_MARGIN: i32 = 32;
pub const CONTROLS_ROW_HEIGHT: i32 = 20;
pub const CONTROLS_LIST_WIDTH: i32 = 252;
/// Vanilla `GuiKeyBindingList.getScrollBarX() = width / 2 + 124 + 15`.
pub const CONTROLS_SCROLLBAR_X_OFFSET: i32 = 139;
/// Vanilla `GuiKeyBindingList.KeyEntry` change-key button width (`75` px).
pub const KEYBIND_BUTTON_WIDTH: i32 = 75;
/// Vanilla `GuiKeyBindingList.KeyEntry` per-row reset button width (`50` px).
pub const KEYBIND_RESET_WIDTH: i32 = 50;
/// Total number of vanilla 1.8.9 keybindings in `GameSettings.keyBindings` (`24 + 9 = 33`).
pub const VANILLA_KEYBIND_COUNT: usize = 33;

/// Number of vanilla 1.8.9 sound categories (`SoundCategory.values().length = 9`).
pub const SOUND_CATEGORY_COUNT: usize = 9;
/// Number of vanilla 1.8.9 skin model parts (`EnumPlayerModelParts.values().length = 7`).
pub const SKIN_MODEL_PART_COUNT: usize = 7;
/// Bitmask with all 7 vanilla 1.8.9 skin model parts enabled (`0b0111_1111`).
pub const SKIN_ALL_PARTS_MASK: u8 = 0x7F;

/// Vanilla `GuiNewChat.calculateChatboxWidth` pixel bounds (`40..=320`).
pub const CHAT_WIDTH_MIN_PX: i32 = 40;
pub const CHAT_WIDTH_MAX_PX: i32 = 320;
/// Vanilla `GuiNewChat.calculateChatboxHeight` pixel bounds (`20..=180`).
pub const CHAT_HEIGHT_MIN_PX: i32 = 20;
pub const CHAT_HEIGHT_MAX_PX: i32 = 180;
/// Vanilla default `GameSettings.chatHeightUnfocused` (`0.44366196F`, yields `90px`).
pub const DEFAULT_CHAT_HEIGHT_UNFOCUSED: f32 = 0.443_661_96;

/// Vanilla `GuiSlot` scrollbar width (`6` px) and minimum thumb height (`32` px).
const SCROLLBAR_WIDTH: i32 = 6;
const SCROLLBAR_MIN_THUMB_HEIGHT: i32 = 32;

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const TRANSPARENT_BLACK: [f32; 4] = [0.0, 0.0, 0.0, 0.0];
const SCROLLBAR_THUMB_BASE: [f32; 4] = [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 1.0];
const SCROLLBAR_THUMB_HIGHLIGHT: [f32; 4] = [192.0 / 255.0, 192.0 / 255.0, 192.0 / 255.0, 1.0];

mod video;
pub use video::*;
mod controls;
pub use controls::*;
mod sound;
pub use sound::*;
mod chat;
pub use chat::*;
mod skin;
pub use skin::*;

// ============================================================================
// Internal Shared Geometry & Math Helpers
// ============================================================================

/// Renders vanilla `GuiSlot` top/bottom `options_background.png` caps (`64/255`),
/// 4px inner edge shadows, and the `#000000`/`#808080`/`#C0C0C0` vertical scrollbar.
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
    // Top & bottom dirt caps (`GuiSlot.overlayBackground`)
    let caps = out.batch_mut(ScreenTexture::OptionsBackground);
    push_scrolled_background(caps, 0, 0, gui_width, top, gui_scale, false, 0);
    push_scrolled_background(caps, 0, bottom, gui_width, gui_height - bottom, gui_scale, false, 0);

    // 4px top & bottom shadows + scrollbar (`GuiSlot.java:180-219`)
    let solid = out.batch_mut(ScreenTexture::Solid);
    if bottom > top {
        let shadow_h = 4.min(bottom - top);
        push_scaled_gradient_rect(solid, 0, top, gui_width, shadow_h, BLACK, TRANSPARENT_BLACK, gui_scale);
        push_scaled_gradient_rect(
            solid,
            0,
            bottom - shadow_h,
            gui_width,
            shadow_h,
            TRANSPARENT_BLACK,
            BLACK,
            gui_scale,
        );
    }

    if max_scroll > 0 && content_h > 0 && bottom > top {
        let view_h = bottom - top;
        let max_thumb = (view_h - 8).max(1);
        let min_thumb = SCROLLBAR_MIN_THUMB_HEIGHT.min(max_thumb);
        // Exact GuiSlot.java:194-199 integer scrollbar geometry (i64 prevents overflow on 4K+)
        let thumb_h = (((view_h as i64) * (view_h as i64) / (content_h as i64)) as i32)
            .clamp(min_thumb, max_thumb);
        let thumb_y = (top
            + ((scroll_px as i64) * ((view_h - thumb_h).max(0) as i64) / (max_scroll as i64))
                as i32)
            .clamp(top, bottom - thumb_h);
        let sb_x = scrollbar_x.clamp(0, (gui_width - SCROLLBAR_WIDTH).max(0));

        // Black track
        push_scaled_rect(solid, sb_x, top, SCROLLBAR_WIDTH, view_h, BLACK, gui_scale);
        // `#808080` thumb base/shadow
        push_scaled_rect(
            solid,
            sb_x,
            thumb_y,
            SCROLLBAR_WIDTH,
            thumb_h,
            SCROLLBAR_THUMB_BASE,
            gui_scale,
        );
        // `#C0C0C0` thumb highlight (inset 1px right & bottom)
        if thumb_h > 1 {
            push_scaled_rect(
                solid,
                sb_x,
                thumb_y,
                SCROLLBAR_WIDTH - 1,
                thumb_h - 1,
                SCROLLBAR_THUMB_HIGHLIGHT,
                gui_scale,
            );
        }
    }
}

#[derive(Default)]
struct SettingsTextLists {
    modern: UiDrawList,
    ascii: UiDrawList,
    unicode04: UiDrawList,
    solid: UiDrawList,
}

impl SettingsTextLists {
    fn push_text(&mut self, x: f32, y: f32, gui_scale: f32, text: &str, color: [f32; 4], shadow: bool) {
        push_unicode_text(
            &mut self.ascii,
            &mut self.unicode04,
            Some(&mut self.solid),
            x,
            y,
            gui_scale,
            text,
            color,
            shadow,
        );
    }

    fn push_centered_title(&mut self, gui_width: i32, y: i32, title: &str, gui_scale: f32) {
        if crate::options_view::modern_label(&mut self.modern, [0, y, gui_width, 8], gui_scale, title, WHITE) {
            return;
        }
        let w = measure_unicode_text(1.0, title);
        self.push_text(
            ((gui_width as f32) * 0.5 - w * 0.5) * gui_scale,
            (y as f32) * gui_scale,
            gui_scale,
            title,
            WHITE,
            true,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn push_centered_button_label(
        &mut self,
        bx: i32,
        by: i32,
        bw: i32,
        bh: i32,
        label: &str,
        color: [f32; 4],
        gui_scale: f32,
    ) {
        if crate::options_view::modern_label(&mut self.modern, [bx, by, bw, bh], gui_scale, label, color) {
            return;
        }
        let label_w = measure_unicode_text(1.0, label);
        let lx = ((bx as f32) + ((bw as f32) - label_w) * 0.5) * gui_scale;
        let ly = ((by + (bh - 8) / 2) as f32) * gui_scale;
        self.push_text(lx, ly, gui_scale, label, color, true);
    }

    fn flush_into(self, out: &mut ScreenDrawBatches) {
        out.push(ScreenTexture::DynamicUiIcon(crate::modern_font::PINNED_MODERN_FONT_ATLAS_KEY), self.modern);
        out.push(ScreenTexture::FontAscii, self.ascii);
        out.push(ScreenTexture::FontUnicode04, self.unicode04);
        out.push(ScreenTexture::Solid, self.solid);
    }
}

#[cfg(test)]
mod tests;
