//! Shared labels and word wrapping for bitmap and Unicode screen text.
use super::WHITE;
use crate::quad::measure_unicode_text;
use crate::screens::{ScreenDrawBatches, ScreenTexture, push_screen_text};

pub(crate) fn char_to_byte_idx(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map_or(s.len(), |(byte_idx, _)| byte_idx)
}

#[inline]
pub(crate) fn push_centered_title_screen(
    out: &mut ScreenDrawBatches,
    gui_width: i32,
    gui_y: i32,
    text: &str,
    gui_scale: f32,
) {
    if crate::options_view::push_modern_label(out, [0, gui_y, gui_width, 8], gui_scale, text, WHITE) {
        return;
    }
    let text_width = measure_unicode_text(1.0, text);
    push_screen_text(
        out,
        (((gui_width as f32) - text_width) * 0.5) * gui_scale,
        (gui_y as f32) * gui_scale,
        gui_scale,
        text,
        WHITE,
        true,
    );
}

#[allow(clippy::too_many_arguments)]
#[inline]
pub(crate) fn push_centered_button_label(
    out: &mut ScreenDrawBatches,
    button_x: i32,
    button_y: i32,
    button_width: i32,
    button_height: i32,
    label: &str,
    color: [f32; 4],
    gui_scale: f32,
) {
    if crate::options_view::push_modern_label(
        out, [button_x, button_y, button_width, button_height], gui_scale, label, color,
    ) {
        return;
    }
    let label_width = measure_unicode_text(1.0, label);
    let label_x_px = ((button_x as f32) + ((button_width as f32) - label_width) * 0.5) * gui_scale;
    let label_y_px = ((button_y + (button_height - 8) / 2) as f32) * gui_scale;
    push_screen_text(out, label_x_px, label_y_px, gui_scale, label, color, true);
}

#[inline]
pub(crate) fn push_centered_text(
    out: &mut ScreenDrawBatches,
    center_x: i32,
    gui_y: i32,
    text: &str,
    color: [f32; 4],
    gui_scale: f32,
) {
    if crate::options_view::push_modern_label(out, [0, gui_y, center_x * 2, 8], gui_scale, text, color) {
        return;
    }
    let text_w = measure_unicode_text(1.0, text);
    let text_x = (center_x as f32) - text_w * 0.5;
    push_screen_text(out, text_x * gui_scale, (gui_y as f32) * gui_scale, gui_scale, text, color, true);
}

/// Vanilla-compatible word wrapper (`FontRenderer.listFormattedStringToWidth`) that splits
/// `text` into lines fitting within `max_width` scaled GUI pixels while respecting explicit
/// `\n` newlines and propagating active Minecraft `§` color codes across wrapped lines.
pub fn wrap_text_to_width(text: &str, max_width: i32) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let limit = max_width.max(1) as f32;
    let mut out = Vec::new();
    let mut active_format: Option<char> = None;

    for raw_line in text.split('\n') {
        if raw_line.is_empty() {
            out.push(String::new());
            continue;
        }

        let mut rest = raw_line;
        let mut is_continuation = false;
        while !rest.is_empty() {
            let prefix = if is_continuation {
                active_format.map(|code| format!("§{code}")).unwrap_or_default()
            } else {
                String::new()
            };

            let split_byte = find_wrap_split_byte(rest, limit);
            let chunk = &rest[..split_byte];
            let trimmed_chunk = chunk.trim_end_matches(' ');

            let mut line = String::with_capacity(prefix.len() + trimmed_chunk.len());
            line.push_str(&prefix);
            line.push_str(trimmed_chunk);
            out.push(line);

            active_format = update_active_format(active_format, chunk);

            let remainder = &rest[split_byte..];
            rest = remainder.strip_prefix(' ').unwrap_or(remainder);
            is_continuation = true;
        }
    }

    out
}

/// Finds the byte offset in `s` where a line of width `<= limit` should break.
fn find_wrap_split_byte(s: &str, limit: f32) -> usize {
    if measure_unicode_text(1.0, s) <= limit {
        return s.len();
    }

    let mut last_fit_byte = 0usize;
    let mut last_space_byte = None;
    let mut iter = s.char_indices().peekable();

    while let Some((byte_idx, ch)) = iter.next() {
        let mut next_byte = byte_idx + ch.len_utf8();
        if ch == '§'
            && let Some(&(code_idx, code_ch)) = iter.peek()
        {
            iter.next();
            next_byte = code_idx + code_ch.len_utf8();
        }

        let w = measure_unicode_text(1.0, &s[..next_byte]);
        if w > limit {
            break;
        }
        last_fit_byte = next_byte;
        if ch == ' ' {
            last_space_byte = Some(byte_idx);
        }
    }

    if let Some(space_idx) = last_space_byte
        && space_idx > 0
    {
        return space_idx;
    }

    if last_fit_byte > 0 {
        last_fit_byte
    } else {
        // Guarantee forward progress even if `limit` is narrower than a single glyph.
        let mut chars = s.char_indices();
        let Some((_, first_ch)) = chars.next() else {
            return s.len();
        };
        let mut end = first_ch.len_utf8();
        if first_ch == '§'
            && let Some((idx, code_ch)) = chars.next()
        {
            end = idx + code_ch.len_utf8();
        }
        end
    }
}

/// Tracks the trailing active Minecraft `§` color code across wrapped lines.
fn update_active_format(mut active: Option<char>, s: &str) -> Option<char> {
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '§'
            && let Some(code) = chars.next()
        {
            let lower = code.to_ascii_lowercase();
            if lower == 'r' {
                active = None;
            } else if matches!(lower, '0'..='9' | 'a'..='f') {
                active = Some(lower);
            }
        }
    }
    active
}

const PLACEHOLDER_GRAY: [f32; 4] = [140.0 / 255.0, 140.0 / 255.0, 140.0 / 255.0, 1.0];

/// Draws text, optional placeholder, and blinking underscore cursor inside a vanilla PNG's
/// pre-rendered text box recess (e.g., `tab_item_search.png` or `anvil.png`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_text_input_overlay(
    out: &mut ScreenDrawBatches,
    text_x: i32,
    text_y: i32,
    w: i32,
    _h: i32,
    text: &str,
    placeholder: &str,
    enabled: bool,
    focused: bool,
    time_secs: f64,
    gui_scale: f32,
) {
    // Exact `GuiTextField.java:345-346` when `enableBackgroundDrawing == false`:
    // text renders directly at `(xPosition, yPosition)`.
    if !text.is_empty() {
        push_screen_text(
            out,
            (text_x as f32) * gui_scale,
            (text_y as f32) * gui_scale,
            gui_scale,
            text,
            WHITE,
            true,
        );
    } else if !placeholder.is_empty() && enabled {
        push_screen_text(
            out,
            (text_x as f32) * gui_scale,
            (text_y as f32) * gui_scale,
            gui_scale,
            placeholder,
            PLACEHOLDER_GRAY,
            false,
        );
    }

    if enabled && focused {
        let blink_on = if time_secs.is_finite() {
            ((time_secs.abs() / 0.3) as u64).is_multiple_of(2)
        } else {
            true
        };
        if blink_on {
            let text_w = measure_unicode_text(1.0, text).round() as i32;
            let cursor_x = (text_x + text_w).min(text_x + w - 4);
            out.batch_mut(ScreenTexture::FontAscii).push_text(
                (cursor_x as f32) * gui_scale,
                (text_y as f32) * gui_scale,
                gui_scale,
                "_",
                WHITE,
                true,
            );
        }
    }
}

