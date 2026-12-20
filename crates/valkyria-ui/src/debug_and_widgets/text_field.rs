//! Reusable 1.8.9 `GuiTextField` Widget

use super::{
    CURSOR_BLINK_PERIOD_SECS, DEBUG_LINE_HEIGHT, TEXT_FIELD_BG_COLOR, TEXT_FIELD_BORDER_COLOR,
    TEXT_FIELD_CURSOR_COLOR, TEXT_FIELD_DEFAULT_MAX_LEN, TEXT_FIELD_DISABLED_COLOR, TEXT_FIELD_ENABLED_COLOR,
    TEXT_FIELD_SELECTION_COLOR, is_allowed_text_char, trim_str_to_width, trim_str_to_width_reverse,
};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_rect};
use crate::components::text::char_to_byte_idx;
use crate::quad::measure_unicode_text;
use crate::screens::{ScreenDrawBatches, ScreenTexture, mouse_to_gui, push_screen_text};
use crate::vanilla_hud::ScaledResolution;

/// Logical navigation / editing keys accepted by [`GuiTextField::handle_key`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TextFieldKey {
    Left,
    Right,
    Home,
    End,
    Backspace,
    Delete,
    /// `Ctrl+A` (select entire text).
    SelectAll,
}

/// Reusable 1-to-1 port of vanilla Minecraft 1.8.9 `net.minecraft.client.gui.GuiTextField`.
#[derive(Clone, Debug, PartialEq)]
pub struct GuiTextField {
    /// Widget identifier (matching vanilla `GuiTextField.id`).
    pub id: i32,
    /// Left X coordinate in scaled GUI pixels.
    pub x: i32,
    /// Top Y coordinate in scaled GUI pixels.
    pub y: i32,
    /// Box width in scaled GUI pixels.
    pub width: i32,
    /// Box height in scaled GUI pixels.
    pub height: i32,
    /// Current text content.
    pub text: String,
    /// Maximum allowed character count (vanilla default `32`).
    pub max_string_length: usize,
    /// Cursor character index (`0..=text.chars().count()`).
    pub cursor: usize,
    /// Selection anchor character index (`0..=text.chars().count()`); equals `cursor` when no selection.
    pub selection_end: usize,
    /// First visible character index for horizontal scrolling when text exceeds inner width.
    pub line_scroll_offset: usize,
    /// Whether this field currently has keyboard focus.
    pub is_focused: bool,
    /// Whether text edits are permitted (`false` renders in `#707070` disabled color).
    pub enabled: bool,
    /// Whether clicking outside this field clears `is_focused`.
    pub can_lose_focus: bool,
    /// Whether the widget draws itself and handles mouse hits.
    pub visible: bool,
    /// Whether to draw the vanilla `#A0A0A0` 1px border and `#000000` interior box.
    pub enable_background_drawing: bool,
    /// Enabled foreground text color (vanilla `#E0E0E0`).
    pub enabled_color: [f32; 4],
    /// Disabled foreground text color (vanilla `#707070`).
    pub disabled_color: [f32; 4],
}

impl GuiTextField {
    /// Apply the same scaled rectangle for text entry, mouse hit testing and rendering.
    pub(crate) fn set_gui_rect(&mut self, rect: (i32, i32, i32, i32)) {
        (self.x, self.y, self.width, self.height) = rect;
    }

    pub(crate) fn render_at(
        &self,
        out: &mut ScreenDrawBatches,
        res: ScaledResolution,
        rect: (i32, i32, i32, i32),
        time_secs: f64,
    ) {
        let mut field = self.clone();
        field.set_gui_rect(rect);
        field.render_into(out, res, time_secs);
    }

    /// Creates a new vanilla 1.8.9 `GuiTextField` at scaled GUI rectangle `(x, y, width, height)`.
    pub fn new(id: i32, x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            id,
            x,
            y,
            width: width.max(0),
            height: height.max(0),
            text: String::new(),
            max_string_length: TEXT_FIELD_DEFAULT_MAX_LEN,
            cursor: 0,
            selection_end: 0,
            line_scroll_offset: 0,
            is_focused: false,
            enabled: true,
            can_lose_focus: true,
            visible: true,
            enable_background_drawing: true,
            enabled_color: TEXT_FIELD_ENABLED_COLOR,
            disabled_color: TEXT_FIELD_DISABLED_COLOR,
        }
    }

    /// Returns the inner horizontal pixel width available for text rendering.
    #[inline]
    pub const fn inner_width(&self) -> i32 {
        if self.enable_background_drawing {
            let w = self.width - 8;
            if w > 0 { w } else { 0 }
        } else if self.width > 0 {
            self.width
        } else {
            0
        }
    }

    /// Returns `(text_x, text_y)` in scaled GUI pixels where the visible text starts.
    #[inline]
    pub const fn text_origin(&self) -> (i32, i32) {
        if self.enable_background_drawing {
            (self.x + 4, self.y + (self.height - 8) / 2)
        } else {
            (self.x, self.y)
        }
    }

    /// Returns the current text slice.
    #[inline]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the number of Unicode scalar values (`char`s) in `self.text`.
    #[inline]
    pub fn char_len(&self) -> usize {
        self.text.chars().count()
    }

    /// Returns the normalized `(start, end)` character index range of the current selection.
    #[inline]
    pub fn selection_range(&self) -> (usize, usize) {
        let len = self.char_len();
        let a = self.cursor.min(len);
        let b = self.selection_end.min(len);
        if a <= b { (a, b) } else { (b, a) }
    }

    /// Returns `true` when a non-empty text range is currently selected.
    #[inline]
    pub fn has_selection(&self) -> bool {
        let (start, end) = self.selection_range();
        start != end
    }

    /// Returns the currently selected substring (empty string when there is no selection).
    pub fn selected_text(&self) -> &str {
        let (start, end) = self.selection_range();
        let b0 = char_to_byte_idx(&self.text, start);
        let b1 = char_to_byte_idx(&self.text, end);
        &self.text[b0..b1]
    }

    /// Replaces the entire text value (truncating to `max_string_length`) and places the cursor at the end.
    pub fn set_text(&mut self, value: &str) {
        self.text = value
            .chars()
            .filter(|ch| is_allowed_text_char(*ch))
            .take(self.max_string_length)
            .collect();
        let len = self.char_len();
        self.cursor = len;
        self.selection_end = len;
        self.line_scroll_offset = 0;
        self.sync_scroll_to_pos(len);
    }

    /// Updates `max_string_length`, truncating existing text and clamping cursor/selection if needed.
    pub fn set_max_string_length(&mut self, max_len: usize) {
        self.max_string_length = max_len;
        if self.char_len() > max_len {
            let cut = char_to_byte_idx(&self.text, max_len);
            self.text.truncate(cut);
        }
        let len = self.char_len();
        self.cursor = self.cursor.min(len);
        self.selection_end = self.selection_end.min(len);
        self.line_scroll_offset = self.line_scroll_offset.min(len);
        self.sync_scroll_to_pos(self.selection_end);
    }

    /// Sets focus directly (matching vanilla `GuiTextField.setFocused`).
    #[inline]
    pub fn set_focused(&mut self, focused: bool) {
        self.is_focused = focused;
    }

    /// Attempts to remove focus, honoring [`Self::can_lose_focus`].
    #[inline]
    pub fn blur(&mut self) {
        if self.can_lose_focus {
            self.is_focused = false;
        }
    }

    /// Sets `cursor` to `pos` (clamped) and collapses `selection_end` to match (unless `keep_selection`).
    pub fn set_cursor_position(&mut self, pos: usize, extend_selection: bool) {
        let len = self.char_len();
        let clamped = pos.min(len);
        self.cursor = clamped;
        if !extend_selection {
            self.selection_end = clamped;
        }
        self.sync_scroll_to_pos(self.cursor);
    }

    /// Sets `selection_end` to `pos` (clamped) and scrolls horizontally so it stays visible.
    pub fn set_selection_pos(&mut self, pos: usize) {
        let len = self.char_len();
        let clamped = pos.min(len);
        self.selection_end = clamped;
        self.sync_scroll_to_pos(clamped);
    }

    /// Selects the entire string (`selection_end = 0`, `cursor = char_len`).
    pub fn select_all(&mut self) {
        let len = self.char_len();
        self.cursor = len;
        self.selection_end = 0;
        self.sync_scroll_to_pos(0);
    }

    /// Moves the cursor one character left.
    ///
    /// When `extend_selection` is `false` and a selection is active, collapses to the start of the
    /// selection instead of stepping past it (standard desktop / vanilla ergonomics).
    pub fn move_left(&mut self, extend_selection: bool) {
        if !extend_selection && self.has_selection() {
            let (start, _) = self.selection_range();
            self.set_cursor_position(start, false);
            return;
        }
        let target = self.cursor.min(self.char_len()).saturating_sub(1);
        self.set_cursor_position(target, extend_selection);
    }

    /// Moves the cursor one character right.
    ///
    /// When `extend_selection` is `false` and a selection is active, collapses to the end of the
    /// selection.
    pub fn move_right(&mut self, extend_selection: bool) {
        if !extend_selection && self.has_selection() {
            let (_, end) = self.selection_range();
            self.set_cursor_position(end, false);
            return;
        }
        let len = self.char_len();
        let target = (self.cursor.min(len) + 1).min(len);
        self.set_cursor_position(target, extend_selection);
    }

    /// Moves the cursor to the start of the text (`Home`).
    pub fn move_home(&mut self, extend_selection: bool) {
        self.set_cursor_position(0, extend_selection);
    }

    /// Moves the cursor to the end of the text (`End`).
    pub fn move_end(&mut self, extend_selection: bool) {
        let len = self.char_len();
        self.set_cursor_position(len, extend_selection);
    }

    /// Moves the cursor to the previous or next word boundary (`Ctrl+Left` / `Ctrl+Right`).
    pub fn move_word(&mut self, direction: isize, extend_selection: bool) {
        let target = self.nth_word_from_pos(direction, self.cursor);
        self.set_cursor_position(target, extend_selection);
    }

    /// Inserts `text` at the cursor, replacing any active selection and enforcing `max_string_length`.
    pub fn write_text(&mut self, input: &str) {
        let filtered: String = input
            .chars()
            .filter(|ch| is_allowed_text_char(*ch))
            .collect();
        let (sel_start, sel_end) = self.selection_range();
        let selected_chars = sel_end - sel_start;
        let current_chars = self.char_len();
        let remaining_capacity = self
            .max_string_length
            .saturating_sub(current_chars.saturating_sub(selected_chars));

        let to_insert: String = filtered.chars().take(remaining_capacity).collect();
        let inserted_chars = to_insert.chars().count();

        let b0 = char_to_byte_idx(&self.text, sel_start);
        let b1 = char_to_byte_idx(&self.text, sel_end);
        self.text.replace_range(b0..b1, &to_insert);

        let new_cursor = sel_start + inserted_chars;
        self.cursor = new_cursor;
        self.selection_end = new_cursor;
        self.sync_scroll_to_pos(new_cursor);
    }

    /// Inserts a single printable character at the cursor (replacing any active selection).
    pub fn insert_char(&mut self, ch: char) {
        if !is_allowed_text_char(ch) {
            return;
        }
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        self.write_text(s);
    }

    /// Deletes the currently selected range if non-empty. Returns `true` if text was removed.
    pub fn delete_selection(&mut self) -> bool {
        let (start, end) = self.selection_range();
        if start == end {
            return false;
        }
        let b0 = char_to_byte_idx(&self.text, start);
        let b1 = char_to_byte_idx(&self.text, end);
        self.text.replace_range(b0..b1, "");
        self.cursor = start;
        self.selection_end = start;
        self.sync_scroll_to_pos(start);
        true
    }

    /// Deletes the active selection or the single character immediately before the cursor (`Backspace`).
    pub fn backspace(&mut self) {
        if self.delete_selection() {
            return;
        }
        let len = self.char_len();
        let cur = self.cursor.min(len);
        if cur == 0 {
            self.cursor = 0;
            self.selection_end = 0;
            return;
        }
        let b0 = char_to_byte_idx(&self.text, cur - 1);
        let b1 = char_to_byte_idx(&self.text, cur);
        self.text.replace_range(b0..b1, "");
        self.cursor = cur - 1;
        self.selection_end = cur - 1;
        self.sync_scroll_to_pos(self.cursor);
    }

    /// Deletes the active selection or the single character immediately after the cursor (`Delete`).
    pub fn delete_forward(&mut self) {
        if self.delete_selection() {
            return;
        }
        let len = self.char_len();
        let cur = self.cursor.min(len);
        if cur >= len {
            self.cursor = len;
            self.selection_end = len;
            return;
        }
        let b0 = char_to_byte_idx(&self.text, cur);
        let b1 = char_to_byte_idx(&self.text, cur + 1);
        self.text.replace_range(b0..b1, "");
        self.cursor = cur;
        self.selection_end = cur;
        self.sync_scroll_to_pos(self.cursor);
    }

    /// Deletes `num` characters relative to the cursor, or deletes the active selection first
    /// (`GuiTextField.deleteFromCursor`, `GuiTextField.java:120-149`).
    ///
    /// Negative `num` deletes before the cursor; positive `num` deletes after the cursor.
    pub fn delete_from_cursor(&mut self, num: isize) {
        if self.text.is_empty() {
            return;
        }
        if self.delete_selection() {
            return;
        }
        let len = self.char_len();
        let cur = self.cursor.min(len);
        let backwards = num < 0;
        let amount = num.unsigned_abs();
        let (start, end) = if backwards {
            (cur.saturating_sub(amount), cur)
        } else {
            (cur, (cur.saturating_add(amount)).min(len))
        };
        if start == end {
            return;
        }
        let b0 = char_to_byte_idx(&self.text, start);
        let b1 = char_to_byte_idx(&self.text, end);
        self.text.replace_range(b0..b1, "");
        self.cursor = start;
        self.selection_end = start;
        self.sync_scroll_to_pos(start);
    }

    /// Deletes from the cursor to the previous (`-1`) or next (`+1`) word boundary
    /// (`GuiTextField.deleteWords`, `GuiTextField.java:108-118`).
    pub fn delete_word(&mut self, direction: isize) {
        if self.delete_selection() {
            return;
        }
        let target = self.get_nth_word_from_pos(direction, self.cursor);
        let delta = (target as isize) - (self.cursor as isize);
        self.delete_from_cursor(delta);
    }

    /// Computes the character index of the `num_words`-th word from `pos`
    /// (`GuiTextField.getNthWordFromPos`, `GuiTextField.java:155-157`).
    #[inline]
    pub fn get_nth_word_from_pos(&self, num_words: isize, pos: usize) -> usize {
        self.get_nth_word_from_pos_ws(num_words, pos, true)
    }

    /// Exact vanilla 1.8.9 `GuiTextField.func_146197_a` (`GuiTextField.java:159-191`).
    pub fn get_nth_word_from_pos_ws(&self, num_words: isize, pos: usize, skip_ws: bool) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let len = chars.len();
        let mut idx = pos.min(len);
        let backwards = num_words < 0;
        let steps = num_words.unsigned_abs();

        for _ in 0..steps {
            if !backwards {
                if let Some(rel_space) = chars[idx..].iter().position(|&c| c == ' ') {
                    idx += rel_space;
                    while skip_ws && idx < len && chars[idx] == ' ' {
                        idx += 1;
                    }
                } else {
                    idx = len;
                }
            } else {
                while skip_ws && idx > 0 && chars[idx - 1] == ' ' {
                    idx -= 1;
                }
                while idx > 0 && chars[idx - 1] != ' ' {
                    idx -= 1;
                }
            }
        }
        idx
    }

    /// Handles a logical key press when focused, returning `true` if the event was consumed.
    pub fn handle_key(&mut self, key: TextFieldKey, shift: bool, ctrl: bool) -> bool {
        if !self.is_focused {
            return false;
        }
        match key {
            TextFieldKey::SelectAll => {
                self.select_all();
                true
            }
            TextFieldKey::Left => {
                if ctrl {
                    self.move_word(-1, shift);
                } else {
                    self.move_left(shift);
                }
                true
            }
            TextFieldKey::Right => {
                if ctrl {
                    self.move_word(1, shift);
                } else {
                    self.move_right(shift);
                }
                true
            }
            TextFieldKey::Home => {
                self.move_home(shift);
                true
            }
            TextFieldKey::End => {
                self.move_end(shift);
                true
            }
            TextFieldKey::Backspace => {
                if self.enabled {
                    if ctrl {
                        self.delete_word(-1);
                    } else {
                        self.backspace();
                    }
                }
                true
            }
            TextFieldKey::Delete => {
                if self.enabled {
                    if ctrl {
                        self.delete_word(1);
                    } else {
                        self.delete_forward();
                    }
                }
                true
            }
        }
    }

    /// Handles a typed character when focused and enabled, returning `true` if inserted.
    pub fn handle_char(&mut self, ch: char) -> bool {
        if !self.is_focused || !self.enabled || !is_allowed_text_char(ch) {
            return false;
        }
        self.insert_char(ch);
        true
    }

    /// Handles a mouse click in physical display pixels (`button == 0` is left click).
    ///
    /// Updates focus (honoring `can_lose_focus`) and places the cursor at the clicked glyph
    /// boundary when clicking inside the box. Returns `true` if the click landed inside the box.
    pub fn mouse_clicked(
        &mut self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        button: u8,
    ) -> bool {
        let Some((mouse_gui_x, mouse_gui_y)) = mouse_to_gui(res, mouse_x_px, mouse_y_px) else {
            return false;
        };
        self.mouse_clicked_gui(mouse_gui_x, mouse_gui_y, button)
    }

    /// Handles a mouse click in scaled GUI integer coordinates (`button == 0` is left click).
    pub fn mouse_clicked_gui(&mut self, mouse_gui_x: i32, mouse_gui_y: i32, button: u8) -> bool {
        if !self.visible {
            return false;
        }
        let inside = point_in_rect(mouse_gui_x, mouse_gui_y, self.x, self.y, self.width, self.height);
        if self.can_lose_focus {
            self.set_focused(inside);
        }
        if self.is_focused && inside && button == 0 {
            let (text_x, _) = self.text_origin();
            let rel_x = (mouse_gui_x - text_x).max(0) as f32;
            let visible = self.visible_text_slice();
            // Exact GuiTextField.java:328: trimStringToWidth(visible, rel_x).length() + lineScrollOffset
            let offset_in_visible = trim_str_to_width(visible, rel_x).chars().count();
            let target = (self.line_scroll_offset + offset_in_visible).min(self.char_len());
            self.set_cursor_position(target, false);
            return true;
        }
        inside
    }

    /// Updates selection endpoint while dragging the mouse across the text box (scaled GUI coords).
    pub fn mouse_dragged_gui(&mut self, mouse_gui_x: i32) {
        if !self.visible || !self.is_focused {
            return;
        }
        let (text_x, _) = self.text_origin();
        let rel_x = (mouse_gui_x - text_x).max(0) as f32;
        let visible = self.visible_text_slice();
        let offset_in_visible = trim_str_to_width(visible, rel_x).chars().count();
        let target = (self.line_scroll_offset + offset_in_visible).min(self.char_len());
        self.cursor = target;
        self.sync_scroll_to_pos(target);
    }

    /// Renders this `GuiTextField` into `out` at `res` using `elapsed_secs` for cursor blink.
    ///
    /// Matches vanilla 1.8.9 `GuiTextField.drawTextBox`:
    /// - 1px `#A0A0A0` outer border + `#000000` black interior box
    /// - Translucent blue selection highlight when `cursor != selection_end`
    /// - Horizontally scrolled visible text clipped to `inner_width` in `#E0E0E0` (or `#707070` disabled)
    /// - Blinking `_` at end-of-line (when below `max_string_length`) or vertical 1px `|` bar mid-line
    pub fn render_into(
        &self,
        out: &mut ScreenDrawBatches,
        res: ScaledResolution,
        elapsed_secs: f64,
    ) {
        if !self.visible || !is_valid_resolution(res) || self.width <= 0 || self.height <= 0 {
            return;
        }

        let gui_scale = res.scale_factor as f32;
        let inner_w = self.inner_width();
        let (text_x, text_y) = self.text_origin();
        let text_color = if self.enabled {
            self.enabled_color
        } else {
            self.disabled_color
        };

        let char_len = self.char_len();
        let scroll = self.line_scroll_offset.min(char_len);
        let cur = self.cursor.min(char_len);
        let visible = self.visible_text_slice();
        let visible_chars = visible.chars().count();

        // The text origin stays fixed so clicks and caret movement retain the same metrics.
        if self.enable_background_drawing && crate::options_view::modern_controls() {
            let solid = out.batch_mut(ScreenTexture::Solid);
            let [x, y, w, h] = [self.x, self.y, self.width, self.height].map(|n| n as f32 * gui_scale);
            let edge = if self.is_focused { [0.72, 0.72, 1., 1.] } else { [0.74, 0.81, 1., 0.38] };
            solid.push_rounded_rect(x, y, w, h, 4.5 * gui_scale, [0.03, 0.04, 0.075, 0.91]);
            solid.push_rounded_border(x, y, w, h, 4.5 * gui_scale, false, edge);
        } else if self.enable_background_drawing {
            let solid = out.batch_mut(ScreenTexture::Solid);
            push_scaled_rect(
                solid,
                self.x - 1,
                self.y - 1,
                self.width + 2,
                self.height + 2,
                TEXT_FIELD_BORDER_COLOR,
                gui_scale,
            );
            push_scaled_rect(
                solid,
                self.x,
                self.y,
                self.width,
                self.height,
                TEXT_FIELD_BG_COLOR,
                gui_scale,
            );
        }

        // 2. Selection highlight rectangle (clamped strictly to visible inner box)
        let (sel_start, sel_end) = self.selection_range();
        if sel_start != sel_end && inner_w > 0 {
            let vis_end = scroll + visible_chars;
            let clamped_start = sel_start.clamp(scroll, vis_end);
            let clamped_end = sel_end.clamp(scroll, vis_end);
            if clamped_end > clamped_start {
                let start_byte = char_to_byte_idx(visible, clamped_start - scroll);
                let end_byte = char_to_byte_idx(visible, clamped_end - scroll);
                let x0 = (text_x as f32) + measure_unicode_text(1.0, &visible[..start_byte]);
                let x1 = ((text_x as f32) + measure_unicode_text(1.0, &visible[..end_byte]))
                    .min((text_x + inner_w) as f32);
                if x1 > x0 {
                    // Exact GuiTextField.java:377 / drawCursorVertical: y = text_y - 1 .. text_y + 1 + FONT_HEIGHT (height = 11)
                    out.batch_mut(ScreenTexture::Solid).push_rect(
                        x0 * gui_scale,
                        ((text_y - 1) as f32) * gui_scale,
                        (x1 - x0) * gui_scale,
                        ((DEBUG_LINE_HEIGHT + 2) as f32) * gui_scale,
                        TEXT_FIELD_SELECTION_COLOR,
                    );
                }
            }
        }

        // 3. Visible horizontally-scrolled text slice (full ASCII + Unicode BMP/Cyrillic routing)
        if !visible.is_empty() {
            push_screen_text(
                out,
                (text_x as f32) * gui_scale,
                (text_y as f32) * gui_scale,
                gui_scale,
                visible,
                text_color,
                true,
            );
        }

        // 4. Blinking cursor (`_` at end of line when under max length, vertical `|` bar otherwise)
        let blink_on = if elapsed_secs.is_finite() {
            ((elapsed_secs.abs() / CURSOR_BLINK_PERIOD_SECS) as u64).is_multiple_of(2)
        } else {
            true
        };
        let cursor_in_view = cur >= scroll && cur <= scroll + visible_chars;
        if self.is_focused && self.enabled && blink_on && cursor_in_view {
            let prefix_byte = char_to_byte_idx(visible, cur - scroll);
            let cursor_x = (text_x as f32) + measure_unicode_text(1.0, &visible[..prefix_byte]);
            let draw_bar = cur < char_len || char_len >= self.max_string_length;
            if draw_bar {
                // Exact GuiTextField.java:359,363: var11 = var9 - 1; drawRect(var11, text_y - 1, var11 + 1, text_y + 1 + FONT_HEIGHT, -3092272)
                out.batch_mut(ScreenTexture::Solid).push_rect(
                    (cursor_x - 1.0) * gui_scale,
                    ((text_y - 1) as f32) * gui_scale,
                    1.0 * gui_scale,
                    ((DEBUG_LINE_HEIGHT + 2) as f32) * gui_scale,
                    TEXT_FIELD_CURSOR_COLOR,
                );
            } else {
                out.batch_mut(ScreenTexture::FontAscii).push_text(
                    cursor_x * gui_scale,
                    (text_y as f32) * gui_scale,
                    gui_scale,
                    "_",
                    text_color,
                    true,
                );
            }
        }
    }

    /// Returns the horizontally-scrolled visible substring that fits within `inner_width`.
    pub fn visible_text_slice(&self) -> &str {
        let len = self.char_len();
        let scroll = self.line_scroll_offset.min(len);
        let start_byte = char_to_byte_idx(&self.text, scroll);
        let tail = &self.text[start_byte..];
        let max_w = self.inner_width() as f32;
        if max_w <= 0.0 {
            return "";
        }
        trim_str_to_width(tail, max_w)
    }

    /// Adjusts `line_scroll_offset` so `pos` remains visible within `inner_width`
    /// (exact vanilla `GuiTextField.setSelectionPos`, `GuiTextField.java:492-508`).
    fn sync_scroll_to_pos(&mut self, pos: usize) {
        let len = self.char_len();
        let target = pos.min(len);
        self.line_scroll_offset = self.line_scroll_offset.min(len);

        let max_w = self.inner_width() as f32;
        if max_w <= 0.0 {
            self.line_scroll_offset = target;
            return;
        }

        // Exact GuiTextField.java:496-499: when cursor reaches the left scroll edge, page left
        // by the reverse-trimmed width so text to the left comes smoothly into view.
        if target == self.line_scroll_offset && self.line_scroll_offset > 0 {
            let page_chars = trim_str_to_width_reverse(&self.text, max_w).chars().count();
            self.line_scroll_offset = self.line_scroll_offset.saturating_sub(page_chars);
        }

        if target < self.line_scroll_offset {
            self.line_scroll_offset = target;
            return;
        }

        // Advance scroll offset until `[line_scroll_offset..target]` fits within `max_w`.
        while self.line_scroll_offset < target {
            let b0 = char_to_byte_idx(&self.text, self.line_scroll_offset);
            let b1 = char_to_byte_idx(&self.text, target);
            if measure_unicode_text(1.0, &self.text[b0..b1]) <= max_w {
                break;
            }
            self.line_scroll_offset += 1;
        }

        // Pull scroll offset back toward 0 if trailing room opened up after deletions.
        while self.line_scroll_offset > 0 {
            let prev = self.line_scroll_offset - 1;
            let b0 = char_to_byte_idx(&self.text, prev);
            if measure_unicode_text(1.0, &self.text[b0..]) <= max_w {
                self.line_scroll_offset = prev;
            } else {
                break;
            }
        }
    }

    /// Computes word-boundary jump target matching vanilla `GuiTextField.getNthWordFromPos`.
    #[inline]
    fn nth_word_from_pos(&self, direction: isize, from_pos: usize) -> usize {
        self.get_nth_word_from_pos(direction, from_pos)
    }
}
