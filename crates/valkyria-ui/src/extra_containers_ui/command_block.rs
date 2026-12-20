//! Command Block (`GuiCommandBlock.java`)

use super::COMMAND_BLOCK_MAX_LEN;
use crate::components::point_in_rect;
use crate::debug_and_widgets::GuiTextField;
use crate::screens::{ScreenDrawBatches, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;
use crate::components::command_block::{self as editor, Output};
use crate::nametags_and_signs::{CommandBlockButton, command_block_button_rect};
pub use crate::nametags_and_signs::{
    command_block_command_field_rect as command_block_field_rect, command_block_output_field_rect,
};

/// Interactive click action on a vanilla 1.8.9 `GuiCommandBlock` screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CommandBlockAction {
    /// Clicked inside the console command `GuiTextField`.
    FocusCommandField,
    /// Clicked the output tracking toggle button (`"O"` when `true`, `"X"` when `false`).
    ToggleTrackOutput(bool),
    /// Clicked the `"Done"` button.
    Done,
    /// Clicked the `"Cancel"` button.
    Cancel,
}

/// Interactive UI state for vanilla 1.8.9 `GuiCommandBlock`.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandBlockScreenState {
    /// Editable console command `GuiTextField` (`max_string_length = 32767`).
    pub command_field: GuiTextField,
    /// Read-only previous command execution output shown above `"Done"`/`"Cancel"`.
    pub previous_output: String,
    /// Whether command output tracking is enabled (`true` -> `"O"`, `false` -> `"X"`).
    pub track_output: bool,
}

impl Default for CommandBlockScreenState {
    fn default() -> Self {
        Self::new("", "", true)
    }
}

impl CommandBlockScreenState {
    /// Creates a new [`CommandBlockScreenState`] initialized with `command`, `previous_output`,
    /// and `track_output` (`GuiCommandBlock.initGui`).
    pub fn new(command: &str, previous_output: &str, track_output: bool) -> Self {
        let mut command_field = GuiTextField::new(0, 0, 50, 300, 20);
        command_field.set_max_string_length(COMMAND_BLOCK_MAX_LEN);
        command_field.set_focused(true);
        command_field.set_text(command);
        Self { command_field, previous_output: previous_output.to_string(), track_output }
    }

    /// Returns `true` when the `"Done"` button is enabled (`GuiCommandBlock.java:48, 85`:
    /// `commandTextField.getText().trim().length() > 0`).
    #[inline]
    pub fn is_done_enabled(&self) -> bool {
        editor::can_submit(&self.command_field)
    }

    /// Returns the exact displayed previous output string (`GuiCommandBlock.java:45, 129-137`):
    /// `"-"` when output tracking is disabled or no output has been recorded yet.
    #[inline]
    pub fn displayed_previous_output(&self) -> &str {
        if !self.track_output || self.previous_output.is_empty() { "-" } else { self.previous_output.as_str() }
    }

    /// Returns `"O"` when tracking output or `"X"` when disabled (`GuiCommandBlock.java:184-191`).
    #[inline]
    pub const fn output_toggle_label(&self) -> &'static str {
        editor::output_toggle_label(self.track_output)
    }

    /// Applies a [`CommandBlockAction`] to `self`. Returns `true` when the screen should close (`Done` or `Cancel`).
    pub fn apply(&mut self, action: CommandBlockAction) -> bool {
        match action {
            CommandBlockAction::FocusCommandField => {
                self.command_field.set_focused(true);
                false
            }
            CommandBlockAction::ToggleTrackOutput(enabled) => {
                self.track_output = enabled;
                false
            }
            CommandBlockAction::Done | CommandBlockAction::Cancel => true,
        }
    }
}

pub const fn command_block_output_toggle_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    command_block_button_rect(res, CommandBlockButton::ToggleTrackOutput)
}

pub const fn command_block_done_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    command_block_button_rect(res, CommandBlockButton::Done)
}

pub const fn command_block_cancel_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    command_block_button_rect(res, CommandBlockButton::Cancel)
}

/// Hit-tests `GuiCommandBlock` (command text field, `"O"`/`"X"` toggle, `"Done"`, `"Cancel"`),
/// updating `state.command_field` focus/cursor and `state.track_output` on toggle clicks.
pub fn command_block_click_at(
    res: ScaledResolution,
    state: &mut CommandBlockScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<CommandBlockAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (fx, fy, fw, fh) = command_block_field_rect(res);
    state.command_field.set_gui_rect((fx, fy, fw, fh));
    let in_field = point_in_rect(mouse_gui_x, mouse_gui_y, fx, fy, fw, fh);
    state.command_field.set_focused(in_field);
    if in_field {
        state.command_field.mouse_clicked_gui(mouse_gui_x, mouse_gui_y, 0);
        return Some(CommandBlockAction::FocusCommandField);
    }

    match Output::Text(state.displayed_previous_output()).button_at(res, mouse_gui_x, mouse_gui_y)? {
        CommandBlockButton::ToggleTrackOutput => {
            state.track_output = !state.track_output;
            Some(CommandBlockAction::ToggleTrackOutput(state.track_output))
        }
        CommandBlockButton::Done => state.is_done_enabled().then_some(CommandBlockAction::Done),
        CommandBlockButton::Cancel => Some(CommandBlockAction::Cancel),
    }
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiCommandBlock` draw batches.
pub fn build_command_block_screen(
    res: ScaledResolution,
    state: &CommandBlockScreenState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    time_secs: f64,
) -> ScreenDrawBatches {
    Output::Text(state.displayed_previous_output()).screen(
        res,
        &state.command_field,
        state.track_output,
        mouse_x_px,
        mouse_y_px,
        time_secs,
    )
}
