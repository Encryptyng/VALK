//! GUI-space drawing shared by the vanilla screens. Scale is applied once, at emission.
//! The overlay uses its own pixel-space canvas.

pub(crate) mod background;
pub(crate) mod buttons;
pub(crate) mod command_block;
pub(crate) mod items;
pub(crate) mod slots;
pub(crate) mod text;

use crate::{ScaledResolution, UiDrawList};

const WHITE: [f32; 4] = [1.; 4];

#[cfg(test)]
mod tests;

#[inline]
pub(crate) const fn is_valid_resolution(res: ScaledResolution) -> bool {
    res.display_width > 0 && res.display_height > 0 && res.scale_factor > 0
}

#[inline]
pub(crate) const fn point_in_rect(mouse_gui_x: i32, mouse_gui_y: i32, left: i32, top: i32, width: i32, height: i32) -> bool {
    mouse_gui_x >= left && mouse_gui_y >= top && mouse_gui_x < left + width && mouse_gui_y < top + height
}

#[inline]
pub(crate) fn clamped_scroll_i32(scroll_offset: f32, max_scroll: i32) -> i32 {
    if !scroll_offset.is_finite() || max_scroll <= 0 {
        return 0;
    }
    scroll_offset.clamp(0.0, max_scroll as f32) as i32
}

#[inline]
pub(crate) fn push_scaled_rect(
    list: &mut UiDrawList,
    gui_x: i32,
    gui_y: i32,
    width: i32,
    height: i32,
    color: [f32; 4],
    gui_scale: f32,
) {
    list.push_rect(
        (gui_x as f32) * gui_scale,
        (gui_y as f32) * gui_scale,
        (width as f32) * gui_scale,
        (height as f32) * gui_scale,
        color,
    );
}

#[inline]
pub(crate) fn push_scaled_gradient_rect(
    list: &mut UiDrawList,
    gui_x: i32,
    gui_y: i32,
    width: i32,
    height: i32,
    top_color: [f32; 4],
    bottom_color: [f32; 4],
    gui_scale: f32,
) {
    list.push_gradient_rect(
        (gui_x as f32) * gui_scale,
        (gui_y as f32) * gui_scale,
        (width as f32) * gui_scale,
        (height as f32) * gui_scale,
        top_color,
        bottom_color,
    );
}

#[allow(clippy::too_many_arguments)]
#[inline]
pub(crate) fn push_scaled_textured_rect(
    list: &mut UiDrawList,
    gui_x: i32,
    gui_y: i32,
    width: i32,
    height: i32,
    uv: [f32; 4],
    color: [f32; 4],
    gui_scale: f32,
) {
    list.push_textured_rect(
        (gui_x as f32) * gui_scale,
        (gui_y as f32) * gui_scale,
        (width as f32) * gui_scale,
        (height as f32) * gui_scale,
        uv,
        color,
    );
}
