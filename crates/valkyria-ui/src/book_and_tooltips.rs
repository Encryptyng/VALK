//! 1-to-1 port of vanilla Minecraft 1.8.9 Book & Quill / Written Book screen
//! (`GuiScreenBook`) and Advanced Item Tooltips (`ItemStack.getTooltip` / `F3+H`):
//!
//! - **Book & Quill / Written Book Screen (`GuiScreenBook`)**:
//!   - Exact `192×192` centered book sheet at `((sw - 192) / 2, 2)`, max `50` pages,
//!     vanilla `< 256` chars/page & `<= 128px` height insertion guard, `116px` line wrap,
//!     `"Page X of Y"` indicator, Next/Previous `23×13` arrow hitboxes, blinking `_` cursor
//!     (`(update_count / 6) % 2 == 0`), `"Sign"` confirmation mode (`"Enter Book Title:"`,
//!     max `16` chars, `"by <author>"`, `"Note! When you sign the book, it will no longer be
//!     editable."`, `"Sign and Close"`, `"Cancel"`), `"Done"` button, and exact
//!     `MC|BEdit` / `MC|BSign` custom payload channel names.
//! - **Exact `ItemStack.getTooltip(advanced_tooltips)` (`F3+H`)**:
//!   - All 25 vanilla 1.8.9 enchantments (`0..=62`) and `I`..`X` Roman numerals matching
//!     `en_US.lang`, all 23 vanilla potion effects (`1..=23`) with Roman amplifiers,
//!     `M:SS` duration, and `"When Applied:"` attribute modifiers, dyed leather armor
//!     (`"Color: #RRGGBB"` vs `"§oDyed"`), full `HideFlags` bitmask (`0x01`, `0x02`, `0x04`,
//!     `0x08`, `0x10`, `0x20`), rarity colors (`§f`/`§e`/`§b`/`§d`), italic custom names,
//!     Sharpness-adjusted `+Attack Damage`, `"Durability: X / Y"`, `(#0276/0)`,
//!     `"minecraft:..."`, and `"NBT: N tag(s)"`.

#[cfg(test)]
use crate::{
    quad::measure_unicode_text,
    screens::{ScreenDrawBatches, ScreenTexture, SlotItem},
};
use crate::vanilla_hud::sprite_uv;

// ============================================================================
// Exact Vanilla 1.8.9 Constants (`GuiScreenBook.java`, `ItemStack.java`)
// ============================================================================

/// Vanilla `GuiScreenBook.bookImageWidth` (`192`, `GuiScreenBook.java:38`).
pub const BOOK_IMAGE_WIDTH: i32 = 192;
/// Vanilla `GuiScreenBook.bookImageHeight` (`192`, `GuiScreenBook.java:39`).
pub const BOOK_IMAGE_HEIGHT: i32 = 192;
/// Vanilla `GuiScreenBook` top Y coordinate (`2`, `GuiScreenBook.java:97, 289`).
pub const BOOK_TOP_Y: i32 = 2;
/// Vanilla `GuiScreenBook` button row Y coordinate (`4 + 192 = 196`, `GuiScreenBook.java:87-93`).
pub const BOOK_BUTTON_Y: i32 = 4 + BOOK_IMAGE_HEIGHT;
/// Vanilla `GuiScreenBook` maximum page count (`50`, `GuiScreenBook.java:195`).
pub const BOOK_MAX_PAGES: usize = 50;
/// Vanilla `GuiScreenBook` page character bound (`var3.length() < 256`, `GuiScreenBook.java:279`).
pub const BOOK_MAX_PAGE_CHARS: usize = 256;
/// Vanilla `GuiScreenBook` book title maximum length (`16`, `GuiScreenBook.java:256`).
pub const BOOK_TITLE_MAX_LEN: usize = 16;
/// Vanilla `GuiScreenBook` rendered line-wrap width in scaled GUI pixels (`116`, `GuiScreenBook.java:310, 345`).
pub const BOOK_TEXT_WRAP_WIDTH: i32 = 116;
/// Vanilla `GuiScreenBook` insertion-check line-wrap width (`118`, `GuiScreenBook.java:278`).
pub const BOOK_INSERT_CHECK_WIDTH: i32 = 118;
/// Vanilla `GuiScreenBook` maximum page text height in scaled GUI pixels (`128`, `GuiScreenBook.java:279`).
pub const BOOK_MAX_PAGE_HEIGHT_PX: i32 = 128;
/// Vanilla `GuiScreenBook.NextPageButton` width (`23`, `GuiScreenBook.java:443`).
pub const BOOK_ARROW_WIDTH: i32 = 23;
/// Vanilla `GuiScreenBook.NextPageButton` height (`13`, `GuiScreenBook.java:443`).
pub const BOOK_ARROW_HEIGHT: i32 = 13;
/// Vanilla `GuiScreenBook` next-page button X offset from `book_left` (`120`, `GuiScreenBook.java:98`).
pub const BOOK_NEXT_ARROW_OFFSET_X: i32 = 120;
/// Vanilla `GuiScreenBook` previous-page button X offset from `book_left` (`38`, `GuiScreenBook.java:99`).
pub const BOOK_PREV_ARROW_OFFSET_X: i32 = 38;
/// Vanilla `GuiScreenBook` page-arrow Y offset from `book_top` (`154`, `GuiScreenBook.java:98-99`).
pub const BOOK_ARROW_OFFSET_Y: i32 = 154;

/// Exact vanilla `C17PacketCustomPayload` channel for saving edits to a Book & Quill (`GuiScreenBook.java:139`).
pub const BOOK_CHANNEL_EDIT: &str = "MC|BEdit";
/// Exact vanilla `C17PacketCustomPayload` channel for signing a Book & Quill (`GuiScreenBook.java:141`).
pub const BOOK_CHANNEL_SIGN: &str = "MC|BSign";

/// Exact `en_US.lang` strings for `GuiScreenBook`.
pub const BOOK_EDIT_TITLE_LABEL: &str = "Enter Book Title:";
pub const BOOK_FINALIZE_WARNING: &str =
    "Note! When you sign the book, it will no longer be editable.";
pub const BOOK_SIGN_BUTTON_LABEL: &str = "Sign";
pub const BOOK_FINALIZE_BUTTON_LABEL: &str = "Sign and Close";
pub const BOOK_DONE_BUTTON_LABEL: &str = "Done";
pub const BOOK_CANCEL_BUTTON_LABEL: &str = "Cancel";

/// Exact `textures/gui/book.png` (256×256) sprite UVs (`GuiScreenBook.java:290, 453-463`).
pub const UV_BOOK_PAGE: [f32; 4] = sprite_uv(0, 0, 192, 192);
pub const UV_BOOK_NEXT_NORMAL: [f32; 4] = sprite_uv(0, 192, 23, 13);
pub const UV_BOOK_NEXT_HOVER: [f32; 4] = sprite_uv(23, 192, 23, 13);
pub const UV_BOOK_PREV_NORMAL: [f32; 4] = sprite_uv(0, 205, 23, 13);
pub const UV_BOOK_PREV_HOVER: [f32; 4] = sprite_uv(23, 205, 23, 13);

/// Vanilla `HideFlags` bitmask flags (`ItemStack.java:474-575`).
pub const HIDE_ENCHANTMENTS: u8 = 0x01;
pub const HIDE_ATTRIBUTES: u8 = 0x02;
pub const HIDE_UNBREAKABLE: u8 = 0x04;
pub const HIDE_CAN_DESTROY: u8 = 0x08;
pub const HIDE_CAN_PLACE_ON: u8 = 0x10;
pub const HIDE_POTION_EFFECTS: u8 = 0x20;

const FONT_LINE_HEIGHT: i32 = 9;
const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const BOOK_INK_BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

mod book;
pub use book::*;
mod tooltip;
pub use tooltip::*;
mod book_json;

// ============================================================================
// Internal Helpers
// ============================================================================

#[cfg(test)]
fn format_attribute_modifier_line(attr_name: &str, amount: f64, op: u8) -> Option<String> {
    if !amount.is_finite() || amount == 0.0 {
        return None;
    }
    let display_val = if op == 1 || op == 2 {
        amount * 100.0
    } else {
        amount
    };
    let pct = if op == 1 || op == 2 { "%" } else { "" };
    if amount > 0.0 {
        Some(format!(
            "§9+{}{} {}",
            format_decimal_3(display_val),
            pct,
            attr_name
        ))
    } else {
        Some(format!(
            "§c-{}{} {}",
            format_decimal_3(-display_val),
            pct,
            attr_name
        ))
    }
}

/// Formats a floating-point number identically to Java's `new DecimalFormat("#.###")`.
#[cfg(test)]
fn format_decimal_3(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let rounded = (value * 1000.0).round() / 1000.0;
    let clean = if rounded == 0.0 { 0.0 } else { rounded };
    let mut s = format!("{clean:.3}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

#[inline]
const fn is_format_color(ch: char) -> bool {
    ch.is_ascii_digit() || matches!(ch, 'a'..='f' | 'A'..='F')
}

#[inline]
const fn is_format_special(ch: char) -> bool {
    matches!(ch, 'k'..='o' | 'K'..='O' | 'r' | 'R')
}

/// Exact port of `FontRenderer.getFormatFromString` (`FontRenderer.java:630-647`).
fn get_format_from_string(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '§'
            && let Some(code) = chars.next()
        {
            if is_format_color(code) {
                out.clear();
                out.push('§');
                out.push(code);
            } else if is_format_special(code) {
                out.push('§');
                out.push(code);
            }
        }
    }
    out
}

/// Exact port of `FontRenderer.sizeStringToWidth` (`FontRenderer.java:578-620`) operating safely
/// on UTF-8 byte indices.
fn size_string_to_width(s: &str, max_width: i32) -> usize {
    let mut width = 0i32;
    let mut last_space: Option<usize> = None;
    let mut bold = false;
    let mut saw_visible = false;
    let mut iter = s.char_indices().peekable();
    let mut break_byte = s.len();

    while let Some((byte_idx, ch)) = iter.next() {
        match ch {
            '\n' => {
                return byte_idx;
            }
            '§' => {
                if let Some((_, code)) = iter.next() {
                    if matches!(code, 'l' | 'L') {
                        bold = true;
                    } else if matches!(code, 'r' | 'R') || is_format_color(code) {
                        bold = false;
                    }
                }
                continue;
            }
            ' ' => {
                last_space = Some(byte_idx);
                width += 4 + i32::from(bold);
            }
            other => {
                let adv =
                    crate::quad::unicode_char_advance(other, crate::quad::force_unicode_font())
                        as i32;
                width += adv + if bold && adv > 0 { 1 } else { 0 };
            }
        }

        if width > max_width {
            if !saw_visible {
                // Consume at least one visible character (plus any leading § codes) to guarantee progress.
                return byte_idx + ch.len_utf8();
            }
            break_byte = byte_idx;
            break;
        }
        saw_visible = true;
    }

    if break_byte == s.len() {
        return s.len();
    }

    if let Some(space_idx) = last_space
        && space_idx < break_byte
    {
        return space_idx;
    }

    break_byte
}

#[cfg(test)]
mod tests;
