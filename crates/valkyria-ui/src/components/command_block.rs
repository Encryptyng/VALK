//! Command editor geometry shared by live container packets and retained editing state.
use super::background::push_screen_backdrop;
use super::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use super::text::push_centered_button_label;
use super::{is_valid_resolution, point_in_rect};
use crate::debug_and_widgets::GuiTextField;
use crate::i18n_bridge::tr;
use crate::nametags_and_signs::{
    COMMAND_BLOCK_COMMAND_LABEL, COMMAND_BLOCK_LABEL_COLOR, COMMAND_BLOCK_MAX_LEN, COMMAND_BLOCK_OUTPUT_LABEL,
    COMMAND_BLOCK_SELECTOR_HINTS, COMMAND_BLOCK_TITLE, CommandBlockButton, command_block_button_rect,
    command_block_command_field_rect, command_block_output_field_rect,
};
use crate::quad::measure_unicode_text;
use crate::screens::push_screen_text;
use crate::{ScaledResolution, ScreenDrawBatches, ScreenTexture, mouse_to_gui};

pub(crate) const fn output_toggle_label(track: bool) -> &'static str {
    if track { "O" } else { "X" }
}

pub(crate) fn can_submit(field: &GuiTextField) -> bool {
    !field.text().trim().is_empty()
}

#[derive(Clone, Copy)]
pub(crate) enum Output<'a> {
    /// Live packets supply text. Paint the toggle first and center titles to the half-pixel.
    Text(&'a str),
    /// Preserve the field scroll/cursor and the legacy button and title order.
    Field(&'a GuiTextField),
}

impl Output<'_> {
    fn buttons(self) -> [CommandBlockButton; 3] {
        use CommandBlockButton::{Cancel, Done, ToggleTrackOutput};
        match self {
            Self::Text(_) => [ToggleTrackOutput, Done, Cancel],
            Self::Field(_) => [Done, Cancel, ToggleTrackOutput],
        }
    }

    pub(crate) fn button_at(
        self,
        res: ScaledResolution,
        mouse_gui_x: i32,
        mouse_gui_y: i32,
    ) -> Option<CommandBlockButton> {
        self.buttons().into_iter().find(|&button| {
            let (x, y, w, h) = command_block_button_rect(res, button);
            point_in_rect(mouse_gui_x, mouse_gui_y, x, y, w, h)
        })
    }

    fn draw_field(self, out: &mut ScreenDrawBatches, res: ScaledResolution, elapsed: f64) -> bool {
        let mut field = match self {
            Self::Field(field) if !field.text().is_empty() => field.clone(),
            Self::Text(text) if !text.is_empty() => {
                let (x, y, w, h) = command_block_output_field_rect(res);
                let mut field = GuiTextField::new(1, x, y, w, h);
                field.set_max_string_length(COMMAND_BLOCK_MAX_LEN);
                field.set_text(text);
                field
            }
            _ => return false,
        };
        field.set_gui_rect(command_block_output_field_rect(res));
        field.enabled = false;
        field.render_into(out, res, elapsed);
        true
    }

    pub(crate) fn screen(
        self,
        res: ScaledResolution,
        command: &GuiTextField,
        track_output: bool,
        mouse_x_px: f32,
        mouse_y_px: f32,
        elapsed: f64,
    ) -> ScreenDrawBatches {
        let mut out = ScreenDrawBatches::new();
        if !is_valid_resolution(res) {
            return out;
        }
        let gui_scale = res.scale_factor as f32;
        let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);
        let live = matches!(self, Self::Text(_));
        push_screen_backdrop(&mut out, res);
        let mut field = command.clone();
        field.set_gui_rect(command_block_command_field_rect(res));
        if live {
            field.enable_background_drawing = true;
        }
        field.render_into(&mut out, res, elapsed);
        let show_output = self.draw_field(&mut out, res, elapsed);
        let done = tr("gui.done", "Done");
        let cancel = tr("gui.cancel", "Cancel");
        let buttons = self.buttons().map(|button| {
            let (x, y, w, h) = command_block_button_rect(res, button);
            let (label, enabled) = match button {
                CommandBlockButton::ToggleTrackOutput => (output_toggle_label(track_output), true),
                CommandBlockButton::Done => (done.as_ref(), can_submit(command)),
                CommandBlockButton::Cancel => (cancel.as_ref(), true),
            };
            let over = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, x, y, w, h));
            push_vanilla_button_bg(
                out.batch_mut(ScreenTexture::GuiWidgets),
                x,
                y,
                w,
                h,
                button_uv(enabled, over),
                gui_scale,
            );
            (x, y, w, h, label, button_text_color(enabled, over))
        });
        let labels = |out: &mut ScreenDrawBatches| {
            for (x, y, w, h, label, color) in buttons {
                push_centered_button_label(out, x, y, w, h, label, color, gui_scale);
            }
        };
        if live {
            labels(&mut out);
        }
        let center_x = if live { res.scaled_width as f32 * 0.5 } else { (res.scaled_width / 2) as f32 };
        draw_help(&mut out, res, center_x, show_output);
        if !live {
            labels(&mut out);
        }
        out.prune_empty();
        out
    }
}

fn draw_help(out: &mut ScreenDrawBatches, res: ScaledResolution, center_x: f32, show_output: bool) {
    let gui_scale = res.scale_factor as f32;
    let title = tr("advMode.setCommand", COMMAND_BLOCK_TITLE);
    let title_x = (center_x - measure_unicode_text(1., &title) * 0.5) * gui_scale;
    push_screen_text(out, title_x, 20. * gui_scale, gui_scale, &title, [1.; 4], true);
    let left_x = command_block_command_field_rect(res).0 as f32 * gui_scale;
    let mut label = |y: i32, key: &str, fallback: &str| {
        push_screen_text(
            out,
            left_x,
            y as f32 * gui_scale,
            gui_scale,
            &tr(key, fallback),
            COMMAND_BLOCK_LABEL_COLOR,
            true,
        );
    };
    label(37, "advMode.command", COMMAND_BLOCK_COMMAND_LABEL);
    let keys = ["advMode.nearestPlayer", "advMode.randomPlayer", "advMode.allPlayers", "advMode.allEntities"];
    for (i, key) in keys.into_iter().enumerate() {
        label(75 + i as i32 * 9, key, COMMAND_BLOCK_SELECTOR_HINTS[i]);
    }
    if show_output {
        label(136, "advMode.previousOutput", COMMAND_BLOCK_OUTPUT_LABEL);
    }
}
