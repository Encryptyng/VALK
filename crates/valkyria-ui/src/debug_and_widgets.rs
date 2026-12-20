//! 1-to-1 port of vanilla Minecraft 1.8.9 F3 Debug Overlay and core reusable GUI widgets:
//! - [`DebugOverlayState`] & [`format_debug_left_lines`] / [`format_debug_right_lines`] (`GuiOverlayDebug`):
//!   Exact 1.8.9 left/right telemetry columns, `0x90505050` tightly fitted per-line backdrop
//!   bars, crisp `#E0E0E0` bitmap ASCII text (`FontAscii`), and 9px line height.
//! - [`GuiTextField`]:
//!   Exact 1.8.9 single-line editable text box with cursor & selection range, horizontal scroll
//!   offset, `max_string_length`, focus/enabled/can-lose-focus state, `#A0A0A0` 1px border over
//!   black fill, blinking `_` / `|` cursor, full keyboard editing (Left/Right/Home/End/Backspace/
//!   Delete/Ctrl+A/word navigation/text insertion), and mouse-click cursor placement.
//! - [`GuiSlot`]:
//!   Exact 1.8.9 recessed darkened dirt-tiled scrollable list viewport with top/bottom dirt caps
//!   and 4px edge shadows, `#000000` scrollbar track + `#808080`/`#C0C0C0` draggable thumb,
//!   mouse wheel scrolling, row selection, and 250ms double-click detection.

use crate::components::push_scaled_rect;
use crate::quad::{UiDrawList, measure_unicode_text};
#[cfg(test)]
use crate::quad::measure_text;
#[cfg(test)]
use crate::screens::{ScreenDrawBatches, ScreenTexture};

// ============================================================================
// Exact Vanilla 1.8.9 Constants & Colors
// ============================================================================

/// Vanilla `FontRenderer.FONT_HEIGHT` (9 scaled GUI pixels per line).
pub const DEBUG_LINE_HEIGHT: i32 = 9;

/// Exact vanilla 1.8.9 `GuiOverlayDebug` per-line backdrop (`0x90505050`, Java `-1873784752`).
pub const F3_LINE_BG_COLOR: [f32; 4] = [
    80.0 / 255.0,
    80.0 / 255.0,
    80.0 / 255.0,
    144.0 / 255.0,
];

/// Exact vanilla 1.8.9 `GuiOverlayDebug` text color (`#E0E0E0`, Java `14737632`).
pub const F3_TEXT_COLOR: [f32; 4] = [
    224.0 / 255.0,
    224.0 / 255.0,
    224.0 / 255.0,
    1.0,
];

/// Vanilla `GuiTextField` 1px outer border (`#A0A0A0`, Java `-6250336`).
pub const TEXT_FIELD_BORDER_COLOR: [f32; 4] = [
    160.0 / 255.0,
    160.0 / 255.0,
    160.0 / 255.0,
    1.0,
];

/// Vanilla `GuiTextField` interior fill (`#000000`, Java `-16777216`).
pub const TEXT_FIELD_BG_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Vanilla `GuiTextField` enabled text color (`#E0E0E0`, Java `14737632`).
pub const TEXT_FIELD_ENABLED_COLOR: [f32; 4] = [
    224.0 / 255.0,
    224.0 / 255.0,
    224.0 / 255.0,
    1.0,
];

/// Vanilla `GuiTextField` disabled text color (`#707070`, Java `7368816`).
pub const TEXT_FIELD_DISABLED_COLOR: [f32; 4] = [
    112.0 / 255.0,
    112.0 / 255.0,
    112.0 / 255.0,
    1.0,
];

/// Vanilla `GuiTextField` vertical bar cursor color (`#D0D0D0`, Java `-3092272`).
pub const TEXT_FIELD_CURSOR_COLOR: [f32; 4] = [
    208.0 / 255.0,
    208.0 / 255.0,
    208.0 / 255.0,
    1.0,
];

/// Translucent blue selection highlight matching vanilla `GuiTextField.drawCursorVertical`.
pub const TEXT_FIELD_SELECTION_COLOR: [f32; 4] = [0.15, 0.35, 1.0, 0.55];

/// Default maximum character length in vanilla 1.8.9 `GuiTextField` (`maxStringLength = 32`).
pub const TEXT_FIELD_DEFAULT_MAX_LEN: usize = 32;

/// Cursor blink half-period in seconds (6 ticks at 20 TPS = `0.3s`, matching `GuiTextField.java`).
pub const CURSOR_BLINK_PERIOD_SECS: f64 = 0.3;

/// Vanilla `GuiSlot` scrollbar width (`6` scaled GUI pixels).
pub const SLOT_SCROLLBAR_WIDTH: i32 = 6;

/// Vanilla `GuiSlot` minimum scrollbar thumb height (`32` scaled GUI pixels).
pub const SLOT_SCROLLBAR_MIN_THUMB_HEIGHT: i32 = 32;

/// Vanilla `GuiSlot` double-click time window (`250ms`, `GuiSlot.java:251`).
pub const DOUBLE_CLICK_WINDOW_SECS: f64 = 0.25;

/// Vanilla `GuiSlot` scrollbar track color (`#000000`).
pub const SCROLLBAR_TRACK_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Vanilla `GuiSlot` scrollbar thumb shadow/base color (`#808080`, `128, 128, 128`).
pub const SCROLLBAR_THUMB_BASE_COLOR: [f32; 4] = [
    128.0 / 255.0,
    128.0 / 255.0,
    128.0 / 255.0,
    1.0,
];

/// Vanilla `GuiSlot` scrollbar thumb face highlight color (`#C0C0C0`, `192, 192, 192`).
pub const SCROLLBAR_THUMB_HIGHLIGHT_COLOR: [f32; 4] = [
    192.0 / 255.0,
    192.0 / 255.0,
    192.0 / 255.0,
    1.0,
];

/// Vanilla `GuiSlot` selected-row outline color (`#808080`).
pub const SLOT_SELECTION_BORDER_COLOR: [f32; 4] = [
    128.0 / 255.0,
    128.0 / 255.0,
    128.0 / 255.0,
    1.0,
];

/// Vanilla `GuiSlot` selected-row fill color (`#000000`).
pub const SLOT_SELECTION_FILL_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const TRANSPARENT_BLACK: [f32; 4] = [0.0, 0.0, 0.0, 0.0];
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Vanilla `GuiSlot.overlayBackground` tint (`color(64, 64, 64, 255)` on `options_background.png`).
pub const SLOT_DIRT_CAP_TINT: [f32; 4] = [
    64.0 / 255.0,
    64.0 / 255.0,
    64.0 / 255.0,
    1.0,
];

/// Vanilla `GuiSlot.drawScreen` recessed viewport tint (`color(32, 32, 32, 255)` on `options_background.png`).
pub const SLOT_DIRT_VIEWPORT_TINT: [f32; 4] = [
    32.0 / 255.0,
    32.0 / 255.0,
    32.0 / 255.0,
    1.0,
];

mod debug;
pub use debug::*;
mod text_field;
pub use text_field::*;
mod scroll_list;
pub use scroll_list::*;

// ============================================================================
// Internal Shared Helpers
// ============================================================================

#[inline]
fn sanitize_f64(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

/// Exact vanilla 1.8.9 `ChatAllowedCharacters.isAllowedCharacter`:
/// printable non-control characters excluding `§` (`0xA7`) and DEL (`0x7F`).
#[inline]
pub const fn is_allowed_character(ch: char) -> bool {
    let code = ch as u32;
    code >= 32 && code != 127 && ch != '§'
}

/// Exact vanilla 1.8.9 `ChatAllowedCharacters.filterAllowedCharacters`.
pub fn filter_allowed_characters(input: &str) -> String {
    input.chars().filter(|&ch| is_allowed_character(ch)).collect()
}

#[inline]
const fn is_allowed_text_char(ch: char) -> bool {
    is_allowed_character(ch)
}

/// Returns the longest prefix of `s` whose unscaled rendered width is `<= max_width`
/// (`FontRenderer.trimStringToWidth(s, width, false)`).
fn trim_str_to_width(s: &str, max_width: f32) -> &str {
    if max_width <= 0.0 || s.is_empty() {
        return "";
    }
    let mut end_byte = 0usize;
    for (byte_idx, ch) in s.char_indices() {
        let next_end = byte_idx + ch.len_utf8();
        if measure_unicode_text(1.0, &s[..next_end]) > max_width {
            break;
        }
        end_byte = next_end;
    }
    &s[..end_byte]
}

/// Returns the longest suffix of `s` whose unscaled rendered width is `<= max_width`
/// (`FontRenderer.trimStringToWidth(s, width, true)`).
fn trim_str_to_width_reverse(s: &str, max_width: f32) -> &str {
    if max_width <= 0.0 || s.is_empty() {
        return "";
    }
    let mut start_byte = s.len();
    for (byte_idx, _) in s.char_indices().rev() {
        if measure_unicode_text(1.0, &s[byte_idx..]) > max_width {
            break;
        }
        start_byte = byte_idx;
    }
    &s[start_byte..]
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn push_clipped_scaled_rect(
    list: &mut UiDrawList,
    gx: i32,
    gy: i32,
    w: i32,
    h: i32,
    clip_x0: i32,
    clip_y0: i32,
    clip_x1: i32,
    clip_y1: i32,
    color: [f32; 4],
    gui_scale: f32,
) {
    let x0 = gx.max(clip_x0);
    let y0 = gy.max(clip_y0);
    let x1 = (gx + w).min(clip_x1);
    let y1 = (gy + h).min(clip_y1);
    if x1 > x0 && y1 > y0 {
        push_scaled_rect(list, x0, y0, x1 - x0, y1 - y0, color, gui_scale);
    }
}

#[cfg(test)]
mod tests;
