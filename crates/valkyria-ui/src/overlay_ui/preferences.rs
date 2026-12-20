//! Theme, interface scale and editor preferences.

use super::{OverlayRuntime, OverlayUiState, canvas::Canvas};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_prefs_page(
    canvas: &mut Canvas<'_>,
    runtime: &OverlayRuntime,
    ui: &mut OverlayUiState,
    x: f32,
    y_top: f32,
    w: f32,
    y_bottom: f32,
    mouse_x: f32,
    mouse_y: f32,
    dp: f32,
) -> f32 {
    let _ = y_bottom;
    super::native::controls::preferences(
        canvas,
        ui,
        runtime,
        [x, y_top - runtime.scroll_y, w],
        [mouse_x, mouse_y],
        dp,
    )
}
