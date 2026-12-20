//! Shared text editing and draggable list geometry.

use valkyria_render::FrameInput;
use valkyria_ui::debug_and_widgets::{GuiTextField, TextFieldKey};
use valkyria_ui::{ScaledResolution, mouse_to_gui};

/// Coordinates are scaled GUI units. Only the raw cursor comes in physical pixels.
pub(super) struct ListScrollbar {
    pub left: i32,
    pub top: i32,
    pub bottom: i32,
    pub content_height: i32,
    pub max_scroll: i32,
}

impl ListScrollbar {
    fn thumb(&self, offset: f32) -> Option<(i32, i32)> {
        compute_slot_scrollbar_thumb(
            self.top,
            self.bottom,
            self.content_height,
            offset as i32,
            self.max_scroll,
        )
    }

    /// Clicking the track centers the thumb. Dragging the thumb keeps the original grab point.
    pub fn grab(&self, res: ScaledResolution, input: &FrameInput, offset: &mut f32) -> Option<i32> {
        let (mouse_x, mouse_y) = mouse_to_gui(res, input.mouse_x_px, input.mouse_y_px)?;
        if !(self.top..self.bottom).contains(&mouse_y) || !(self.left..self.left + 6).contains(&mouse_x) {
            return None;
        }
        let (thumb_y, height) = self.thumb(*offset)?;
        if (thumb_y..thumb_y + height).contains(&mouse_y) {
            return Some(mouse_y - thumb_y);
        }
        let grab_offset = height / 2;
        *offset = scrollbar_drag_scroll_offset(
            res,
            input.mouse_y_px,
            self.top,
            self.bottom,
            height,
            grab_offset,
            self.max_scroll,
        );
        Some(grab_offset)
    }

    pub fn drag(&self, res: ScaledResolution, mouse_y_px: f32, grab_offset: i32, offset: &mut f32) {
        if let Some((_, height)) = self.thumb(*offset) {
            *offset = scrollbar_drag_scroll_offset(
                res,
                mouse_y_px,
                self.top,
                self.bottom,
                height,
                grab_offset,
                self.max_scroll,
            );
        }
    }
}

/// Computes `(thumb_y, thumb_h)` matching vanilla `GuiSlot` scrollbar geometry.
pub(crate) fn compute_slot_scrollbar_thumb(
    top: i32,
    bottom: i32,
    content_height: i32,
    scroll_px: i32,
    max_scroll: i32,
) -> Option<(i32, i32)> {
    let viewport_height = bottom - top;
    if max_scroll <= 0 || viewport_height <= 0 || content_height <= 0 {
        return None;
    }
    let max_thumb_height = (viewport_height - 8).max(1);
    let min_thumb_height = 32.min(max_thumb_height);
    let raw_height = ((viewport_height as i64) * (viewport_height as i64) / (content_height as i64)) as i32;
    let thumb_height = raw_height.clamp(min_thumb_height, max_thumb_height);
    let travel = (viewport_height - thumb_height).max(0) as f32;
    let fraction = (scroll_px.clamp(0, max_scroll) as f32 / max_scroll as f32).clamp(0.0, 1.0);
    let thumb_y = (top + (fraction * travel).round() as i32).clamp(top, bottom - thumb_height);
    Some((thumb_y, thumb_height))
}

pub(crate) fn scrollbar_drag_scroll_offset(
    res: ScaledResolution,
    mouse_y_px: f32,
    top: i32,
    bottom: i32,
    thumb_height: i32,
    grab_offset_y: i32,
    max_scroll: i32,
) -> f32 {
    if max_scroll <= 0 {
        return 0.0;
    }
    let Some((_, mouse_gui_y)) = mouse_to_gui(res, 0.0, mouse_y_px) else {
        return 0.0;
    };
    let travel = (bottom - top - thumb_height).max(1) as f32;
    let thumb_top = (mouse_gui_y - grab_offset_y) as f32;
    let fraction = ((thumb_top - top as f32) / travel).clamp(0.0, 1.0);
    fraction * (max_scroll as f32)
}

/// Copy a selection, or the whole field if nothing is selected. An empty field
/// leaves any previously requested clipboard operation alone.
pub(super) fn copy_field(field: &GuiTextField, pending: &mut Option<String>) {
    let selected = field.selected_text();
    let text = if selected.is_empty() { field.text() } else { selected };
    if !text.is_empty() {
        *pending = Some(text.to_owned());
    }
}

/// World and connection forms apply editing keys after Select All and Copy.
pub(super) fn form_keys(input: &FrameInput) -> impl Iterator<Item = TextFieldKey> {
    [
        (input.arrow_left_pressed, TextFieldKey::Left),
        (input.arrow_right_pressed, TextFieldKey::Right),
        (input.home_pressed, TextFieldKey::Home),
        (input.end_pressed, TextFieldKey::End),
        (input.backspace_pressed, TextFieldKey::Backspace),
        (input.delete_pressed, TextFieldKey::Delete),
    ]
    .into_iter()
    .filter_map(|(pressed, key)| pressed.then_some(key))
}

pub(super) fn form_characters(input: &FrameInput) -> impl Iterator<Item = char> + '_ {
    let pasted = input.paste_text.as_deref().unwrap_or_default();
    input
        .typed_chars
        .iter()
        .copied()
        .chain(pasted.chars().filter(|ch| !ch.is_control()))
}

/// Applies full vanilla `GuiTextField` navigation, editing, selection, and clipboard paste.
/// Returns `(mutated, optional_clipboard_copy)`.
pub(crate) fn apply_gui_text_field_input(field: &mut GuiTextField, input: &FrameInput) -> (bool, Option<String>) {
    let mut mutated = false;
    let mut copy_out = None;
    if !field.is_focused {
        return (false, None);
    }
    if input.select_all_pressed {
        field.handle_key(TextFieldKey::SelectAll, false, true);
    }
    if input.copy_pressed {
        copy_field(field, &mut copy_out);
    }
    if input.cut_pressed {
        let selected_text = field.selected_text();
        if !selected_text.is_empty() {
            copy_out = Some(selected_text.to_owned());
            let before = field.text().to_owned();
            if field.handle_key(TextFieldKey::Backspace, false, false) && field.text() != before {
                mutated = true;
            }
        } else if !field.text().is_empty() {
            copy_out = Some(field.text().to_owned());
            field.set_text("");
            mutated = true;
        }
    }
    if input.home_pressed {
        field.handle_key(TextFieldKey::Home, input.shift_down, input.ctrl_down);
    }
    if input.end_pressed {
        field.handle_key(TextFieldKey::End, input.shift_down, input.ctrl_down);
    }
    if input.arrow_left_pressed {
        field.handle_key(TextFieldKey::Left, input.shift_down, input.ctrl_down);
    }
    if input.arrow_right_pressed {
        field.handle_key(TextFieldKey::Right, input.shift_down, input.ctrl_down);
    }
    if input.backspace_pressed {
        let before = field.text().to_owned();
        if field.handle_key(TextFieldKey::Backspace, input.shift_down, input.ctrl_down) && field.text() != before {
            mutated = true;
        }
    }
    if input.delete_pressed {
        let before = field.text().to_owned();
        if field.handle_key(TextFieldKey::Delete, input.shift_down, input.ctrl_down) && field.text() != before {
            mutated = true;
        }
    }
    for ch in form_characters(input) {
        if !ch.is_control() && field.handle_char(ch) {
            mutated = true;
        }
    }
    (mutated, copy_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrollbar_tracks_cursor_in_gui_units_and_preserves_grab_point() {
        let bar = ListScrollbar {
            left: 100,
            top: 20,
            bottom: 120,
            content_height: 200,
            max_scroll: 100,
        };
        for scale in [1, 2, 3] {
            let res = ScaledResolution::new(1920, 1080, scale, false);
            let cursor = |x: f32, y: f32| FrameInput {
                mouse_x_px: x * scale as f32,
                mouse_y_px: y * scale as f32,
                ..Default::default()
            };
            let mut offset = 0.;
            assert_eq!(bar.grab(res, &cursor(106., 25.), &mut offset), None);
            assert_eq!(bar.grab(res, &cursor(101., 25.), &mut offset), Some(5));
            assert_eq!(offset, 0.);
            bar.drag(res, cursor(101., 50.).mouse_y_px, 5, &mut offset);
            assert_eq!(offset, 50.);
            assert_eq!(bar.grab(res, &cursor(101., 115.), &mut offset), Some(25));
            assert_eq!(offset, 100.);
        }
    }
}
