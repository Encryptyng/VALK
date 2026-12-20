//! Superflat layers, presets and customized terrain.

use super::input::{ListScrollbar, apply_gui_text_field_input};
use super::worlds::{serialize_customize_world_json, serialize_flat_world_preset};
use crate::app_controller::{ActiveDragControl, AppMode, ValkyriaAppController};
use valkyria_render::FrameInput;
use valkyria_ui::extra_menus::{
    CustomizeWorldAction, CustomizeWorldOption, FLAT_LIST_BOTTOM_MARGIN, FLAT_LIST_TOP,
    FLAT_PRESETS_LIST_BOTTOM_MARGIN, FLAT_PRESETS_LIST_TOP, FLAT_PRESETS_ROW_HEIGHT, FLAT_ROW_HEIGHT, FlatPreset,
    FlatWorldAction, build_customize_world_screen, build_flat_world_screen, customize_world_click_at,
    customize_world_option_rect, flat_world_click_at, ratio_to_sea_level,
};
use valkyria_ui::menus::slider_ratio_at;
use valkyria_ui::{ScaledResolution, ScreenDrawBatches};

impl ValkyriaAppController {
    pub(super) fn update_create_flat_world(
        &mut self,
        input: &FrameInput,
        res: ScaledResolution,
        pending_clipboard: &mut Option<String>,
    ) -> ScreenDrawBatches {
        let AppMode::CreateFlatWorld { state, .. } = &mut self.mode else {
            unreachable!("expected CreateFlatWorld")
        };
        let mut exit_save: Option<bool> = None; // Some(true)=Done, Some(false)=Cancel
        let gui_width = res.scaled_width as i32;
        let gui_height = res.scaled_height as i32;
        let (top, bottom_margin, content_height) = if state.showing_presets {
            (
                FLAT_PRESETS_LIST_TOP,
                FLAT_PRESETS_LIST_BOTTOM_MARGIN,
                FlatPreset::ALL.len() as i32 * FLAT_PRESETS_ROW_HEIGHT + 8,
            )
        } else {
            (
                FLAT_LIST_TOP,
                FLAT_LIST_BOTTOM_MARGIN,
                state.layers.len() as i32 * FLAT_ROW_HEIGHT + 8,
            )
        };
        let bottom = (gui_height - bottom_margin).max(top);
        let max_scroll = (content_height - (bottom - top)).max(0);
        let scrollbar = ListScrollbar {
            left: gui_width / 2 + 144,
            top,
            bottom,
            content_height,
            max_scroll,
        };

        if input.escape_pressed {
            self.menu_audio.play_ui_click();
            if state.showing_presets {
                state.apply(FlatWorldAction::CancelPresets);
            } else {
                exit_save = Some(false);
            }
        } else {
            if input.scroll_delta != 0 && max_scroll > 0 {
                state.scroll_offset =
                    (state.scroll_offset - (input.scroll_delta as f32) * 18.0).clamp(0.0, max_scroll as f32);
            }
            if state.showing_presets {
                state.preset_field.x = 50;
                state.preset_field.y = 40;
                state.preset_field.width = (gui_width - 100).max(80);
                state.preset_field.height = 20;
                let (_, copy_out) = apply_gui_text_field_input(&mut state.preset_field, input);
                if copy_out.is_some() {
                    *pending_clipboard = copy_out;
                }
            }
            if input.left_click_pressed {
                if state.showing_presets {
                    state
                        .preset_field
                        .mouse_clicked(res, input.mouse_x_px, input.mouse_y_px, 0);
                }
                if let Some(grab_offset_y) = scrollbar.grab(res, input, &mut state.scroll_offset) {
                    self.active_drag = Some(ActiveDragControl::FlatWorldScrollbar { grab_offset_y });
                } else if let Some(action) = flat_world_click_at(res, state, input.mouse_x_px, input.mouse_y_px) {
                    self.menu_audio.play_ui_click();
                    match action {
                        FlatWorldAction::Done => exit_save = Some(true),
                        FlatWorldAction::Cancel => exit_save = Some(false),
                        other => {
                            state.apply(other);
                        }
                    }
                }
            } else if input.left_mouse_down
                && let Some(ActiveDragControl::FlatWorldScrollbar { grab_offset_y }) = self.active_drag
            {
                scrollbar.drag(res, input.mouse_y_px, grab_offset_y, &mut state.scroll_offset);
            }
        }
        let batches = build_flat_world_screen(res, state, input.mouse_x_px, input.mouse_y_px, self.elapsed_secs);
        if let Some(should_save) = exit_save {
            self.active_drag = None;
            let prev = std::mem::replace(&mut self.mode, AppMode::MainMenu);
            if let AppMode::CreateFlatWorld {
                state: edited_flat,
                mut return_create,
            } = prev
            {
                if should_save {
                    return_create.flat_preset = serialize_flat_world_preset(&edited_flat);
                    return_create.flat_state = edited_flat;
                }
                self.mode = AppMode::CreateWorld(return_create);
            }
        }
        batches
    }

    pub(super) fn update_customize_world(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let AppMode::CustomizeWorld { state, .. } = &mut self.mode else {
            unreachable!("expected CustomizeWorld")
        };
        let mut exit_save: Option<bool> = None; // Some(true)=Done, Some(false)=Cancel
        if input.escape_pressed {
            self.menu_audio.play_ui_click();
            exit_save = Some(false);
        } else if input.left_click_pressed {
            if let Some(action) = customize_world_click_at(res, state, input.mouse_x_px, input.mouse_y_px) {
                self.menu_audio.play_ui_click();
                match action {
                    CustomizeWorldAction::Done => exit_save = Some(true),
                    CustomizeWorldAction::Cancel => exit_save = Some(false),
                    CustomizeWorldAction::SetSeaLevel(_) => {
                        self.active_drag = Some(ActiveDragControl::CustomizeSeaLevel);
                        state.apply(action);
                    }
                    other => {
                        state.apply(other);
                    }
                }
            }
        } else if input.left_mouse_down && self.active_drag == Some(ActiveDragControl::CustomizeSeaLevel) {
            let (slider_left, _, slider_width, _) = customize_world_option_rect(res, CustomizeWorldOption::SeaLevel);
            let mouse_gui_x = input.mouse_x_px / (res.scale_factor.max(1) as f32);
            let ratio = slider_ratio_at(mouse_gui_x, slider_left, slider_width);
            state.apply(CustomizeWorldAction::SetSeaLevel(ratio_to_sea_level(ratio)));
        }
        let batches = build_customize_world_screen(res, state, input.mouse_x_px, input.mouse_y_px);
        if let Some(should_save) = exit_save {
            self.active_drag = None;
            let prev = std::mem::replace(&mut self.mode, AppMode::MainMenu);
            if let AppMode::CustomizeWorld {
                state: edited_cust,
                mut return_create,
            } = prev
            {
                if should_save {
                    return_create.customize_state = edited_cust;
                    return_create.customize_json = serialize_customize_world_json(&edited_cust);
                }
                self.mode = AppMode::CreateWorld(return_create);
            }
        }
        batches
    }
}
