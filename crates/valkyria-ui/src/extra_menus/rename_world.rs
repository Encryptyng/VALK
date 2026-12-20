//! GuiRenameWorld

use super::LABEL_GRAY;
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::background::push_scrolled_background;
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::components::text::{push_centered_button_label, push_centered_title_screen};
use crate::debug_and_widgets::GuiTextField;
use crate::i18n_bridge::tr;
use crate::quad::UiDrawList;
use crate::screens::{BUTTON_HEIGHT, BUTTON_WIDTH, ScreenDrawBatches, ScreenTexture, mouse_to_gui, push_screen_text};
use crate::vanilla_hud::ScaledResolution;

/// Vanilla 1.8.9 `GuiRenameWorld` state (`GuiTextField` + Rename + Cancel).
#[derive(Clone, Debug)]
pub struct RenameWorldState {
    pub folder_name: String,
    pub name_field: GuiTextField,
}

/// Interactive action emitted by [`rename_world_click_at`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RenameWorldAction {
    FocusField,
    Rename(String),
    Cancel,
}

impl RenameWorldState {
    /// Creates a new `GuiRenameWorld` state pre-filled and focused with `current_name`.
    pub fn new(folder_name: impl Into<String>, current_name: impl Into<String>) -> Self {
        let mut field = GuiTextField::new(2, 0, 60, BUTTON_WIDTH, BUTTON_HEIGHT);
        field.set_max_string_length(32);
        field.set_text(&current_name.into());
        field.set_focused(true);
        Self {
            folder_name: folder_name.into(),
            name_field: field,
        }
    }

    /// Returns `true` when the trimmed name is non-empty (vanilla disables `"Rename"` when blank).
    #[inline]
    pub fn can_rename(&self) -> bool {
        !self.name_field.text().trim().is_empty()
    }

    /// Returns the trimmed world name string.
    #[inline]
    pub fn trimmed_name(&self) -> &str {
        self.name_field.text().trim()
    }
}

/// Returns `(x, y, width, height)` for the `GuiRenameWorld` name text field.
#[inline]
pub const fn rename_world_field_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    (gui_width / 2 - 100, 60, BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Returns `(x, y, width, height)` for the `GuiRenameWorld` `"Rename"` button.
#[inline]
pub const fn rename_world_confirm_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 - 100, gui_height / 4 + 96 + 12, BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Returns `(x, y, width, height)` for the `GuiRenameWorld` `"Cancel"` button.
#[inline]
pub const fn rename_world_cancel_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 - 100, gui_height / 4 + 120 + 12, BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Hit-tests `GuiRenameWorld` at physical display pixel `(mouse_x_px, mouse_y_px)`.
pub fn rename_world_click_at(
    res: ScaledResolution,
    state: &RenameWorldState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<RenameWorldAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;

    let (fx, fy, fw, fh) = rename_world_field_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, fx, fy, fw, fh) {
        return Some(RenameWorldAction::FocusField);
    }

    let (rx, ry, rw, rh) = rename_world_confirm_rect(res);
    if state.can_rename() && point_in_rect(mouse_gui_x, mouse_gui_y, rx, ry, rw, rh) {
        return Some(RenameWorldAction::Rename(state.trimmed_name().to_string()));
    }

    let (cx, cy, cw, ch) = rename_world_cancel_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, cx, cy, cw, ch) {
        return Some(RenameWorldAction::Cancel);
    }

    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiRenameWorld` draw batches.
pub fn build_rename_world_screen(
    res: ScaledResolution,
    state: &RenameWorldState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    elapsed_secs: f64,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);

    push_scrolled_background(
        out.batch_mut(ScreenTexture::OptionsBackground),
        0,
        0,
        gui_width,
        gui_height,
        gui_scale,
        false,
        0,
    );

    // Text field positioned at exact vanilla coordinates `(sw/2 - 100, 60, 200, 20)`
    let name_rect = rename_world_field_rect(res);
    state.name_field.render_at(&mut out, res, name_rect, elapsed_secs);

    let mut widgets = UiDrawList::new();
    let can_rename = state.can_rename();
    let (rx, ry, rw, rh) = rename_world_confirm_rect(res);
    let rename_hov =
        can_rename && mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, rx, ry, rw, rh));
    push_vanilla_button_bg(
        &mut widgets,
        rx,
        ry,
        rw,
        rh,
        button_uv(can_rename, rename_hov),
        gui_scale,
    );

    let (cx, cy, cw, ch) = rename_world_cancel_rect(res);
    let cancel_hov = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, cx, cy, cw, ch));
    push_vanilla_button_bg(
        &mut widgets,
        cx,
        cy,
        cw,
        ch,
        button_uv(true, cancel_hov),
        gui_scale,
    );
    out.push(ScreenTexture::GuiWidgets, widgets);

    let title = tr("selectWorld.renameTitle", "Rename World");
    let enter_name = tr("selectWorld.enterName", "World Name");
    let rename_label = tr("selectWorld.renameButton", "Rename");
    let cancel_label = tr("gui.cancel", "Cancel");

    push_centered_title_screen(&mut out, gui_width, 20, &title, gui_scale);
    push_screen_text(&mut out, name_rect.0 as f32 * gui_scale, 47.0 * gui_scale, gui_scale, &enter_name, LABEL_GRAY, true);
    push_centered_button_label(
        &mut out,
        rx,
        ry,
        rw,
        rh,
        &rename_label,
        button_text_color(can_rename, rename_hov),
        gui_scale,
    );
    push_centered_button_label(
        &mut out,
        cx,
        cy,
        cw,
        ch,
        &cancel_label,
        button_text_color(true, cancel_hov),
        gui_scale,
    );
    out.prune_empty();
    out
}
