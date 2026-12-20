//! Button sprites, slider geometry and interaction states.
use super::{WHITE, push_scaled_textured_rect};
use crate::i18n_bridge::tr;
use crate::screens::{
    BUTTON_HEIGHT, BUTTON_TEXT_DISABLED, BUTTON_TEXT_HOVERED, BUTTON_TEXT_NORMAL, BUTTON_WIDTH,
    UV_BUTTON_DISABLED, UV_BUTTON_HOVERED, UV_BUTTON_NORMAL,
};
use crate::{UiDrawList, sprite_uv};

pub const UV_SLIDER_KNOB_LEFT: [f32; 4] = sprite_uv(0, 66, 4, 20);
pub const UV_SLIDER_KNOB_RIGHT: [f32; 4] = sprite_uv(196, 66, 4, 20);

#[inline]
pub(crate) const fn button_uv(enabled: bool, hovered: bool) -> [f32; 4] {
    if !enabled {
        UV_BUTTON_DISABLED
    } else if hovered {
        UV_BUTTON_HOVERED
    } else {
        UV_BUTTON_NORMAL
    }
}

#[inline]
pub(crate) const fn button_text_color(enabled: bool, hovered: bool) -> [f32; 4] {
    if !enabled {
        BUTTON_TEXT_DISABLED
    } else if hovered {
        BUTTON_TEXT_HOVERED
    } else {
        BUTTON_TEXT_NORMAL
    }
}

#[inline]
pub(crate) fn on_off_label(prefix: &str, enabled: bool) -> String {
    if enabled {
        format!("{prefix}: {}", tr("options.on", "ON"))
    } else {
        format!("{prefix}: {}", tr("options.off", "OFF"))
    }
}

#[inline]
pub(crate) fn clamp_unit_ratio(value: f32) -> f32 {
    if value.is_finite() {
        value.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

/// Computes the exact vanilla `GuiOptionSlider` drag ratio `0.0..=1.0` from a scaled GUI X
/// coordinate (`GuiOptionSlider.java:38-39, 56-57`: `(mouseX - (x + 4)) / (width - 8)`).
#[inline]
pub fn slider_ratio_at(mouse_gui_x: f32, button_x: i32, button_width: i32) -> f32 {
    if !mouse_gui_x.is_finite() {
        return 0.0;
    }
    let usable = (button_width - 8).max(1) as f32;
    ((mouse_gui_x - (button_x + 4) as f32) / usable).clamp(0.0, 1.0)
}

/// Renders a vanilla 1.8.9 `GuiButton` background from `widgets.png`.
///
/// - `200×20`: single full-width quad.
/// - `<= 400` wide (including `150`, `75`, `50`, and `310` for Master Volume): exact vanilla
///   two-half stretch (`GuiButton.java:55-56`: `0..left_w` and `(200 - right_w)..200`).
/// - `> 400` wide: 3-slice fallback so UVs remain strictly in `[0.0, 1.0]`.
pub(crate) fn push_vanilla_button_bg(
    widgets: &mut UiDrawList,
    button_x: i32,
    button_y: i32,
    button_width: i32,
    button_height: i32,
    uv: [f32; 4],
    gui_scale: f32,
) {
    if button_width <= 0 || button_height <= 0 {
        return;
    }
    if button_width == BUTTON_WIDTH && button_height == BUTTON_HEIGHT {
        push_scaled_textured_rect(widgets, button_x, button_y, button_width, button_height, uv, WHITE, gui_scale);
    } else if button_width <= BUTTON_WIDTH * 2 {
        let left_width = button_width / 2;
        let right_width = button_width - left_width;
        let v0 = uv[1];
        let v1 = uv[3];
        let inv = 1.0 / 256.0;
        let left_uv = [0.0, v0, (left_width as f32) * inv, v1];
        let right_uv = [((200 - right_width) as f32) * inv, v0, 200.0 * inv, v1];
        push_scaled_textured_rect(widgets, button_x, button_y, left_width, button_height, left_uv, WHITE, gui_scale);
        push_scaled_textured_rect(
            widgets,
            button_x + left_width,
            button_y,
            right_width,
            button_height,
            right_uv,
            WHITE,
            gui_scale,
        );
    } else {
        let cap = 4;
        let middle_width = button_width - cap * 2;
        let v0 = uv[1];
        let v1 = uv[3];
        let inv = 1.0 / 256.0;
        push_scaled_textured_rect(
            widgets,
            button_x,
            button_y,
            cap,
            button_height,
            [0.0, v0, (cap as f32) * inv, v1],
            WHITE,
            gui_scale,
        );
        push_scaled_textured_rect(
            widgets,
            button_x + cap,
            button_y,
            middle_width,
            button_height,
            [(cap as f32) * inv, v0, ((200 - cap) as f32) * inv, v1],
            WHITE,
            gui_scale,
        );
        push_scaled_textured_rect(
            widgets,
            button_x + button_width - cap,
            button_y,
            cap,
            button_height,
            [((200 - cap) as f32) * inv, v0, 200.0 * inv, v1],
            WHITE,
            gui_scale,
        );
    }
}

/// Renders a vanilla 1.8.9 slider (`GuiOptionSlider` / `GuiScreenOptionsSounds.Button`):
/// disabled button track + 8×20 split knob at `bx + (ratio * (bw - 8)) as i32`.
pub(crate) fn push_vanilla_slider(
    widgets: &mut UiDrawList,
    button_x: i32,
    button_y: i32,
    button_width: i32,
    button_height: i32,
    ratio: f32,
    gui_scale: f32,
) {
    push_vanilla_button_bg(widgets, button_x, button_y, button_width, button_height, UV_BUTTON_DISABLED, gui_scale);
    let clamped = clamp_unit_ratio(ratio);
    let knob_x = button_x + (clamped * ((button_width - 8).max(0) as f32)) as i32;
    push_scaled_textured_rect(widgets, knob_x, button_y, 4, button_height, UV_SLIDER_KNOB_LEFT, WHITE, gui_scale);
    push_scaled_textured_rect(widgets, knob_x + 4, button_y, 4, button_height, UV_SLIDER_KNOB_RIGHT, WHITE, gui_scale);
}
