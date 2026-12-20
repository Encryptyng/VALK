//! Backgrounds for full-screen menus, scrolling lists and in-game screens.
use super::push_scaled_textured_rect;
use crate::screens::{SCREEN_BACKDROP_BOTTOM_COLOR, SCREEN_BACKDROP_COLOR};
use crate::{ScaledResolution, ScreenDrawBatches, ScreenTexture, UiDrawList};

pub const OPTIONS_BG_TINT: [f32; 4] = [64.0 / 255.0, 64.0 / 255.0, 64.0 / 255.0, 1.0];
pub const OPTIONS_BG_RECESSED_TINT: [f32; 4] = [32.0 / 255.0, 32.0 / 255.0, 32.0 / 255.0, 1.0];

pub(crate) fn push_screen_backdrop(out: &mut ScreenDrawBatches, res: ScaledResolution) {
    // Exact GuiScreen.drawWorldBackground: vertical gradient 0xC0101010 -> 0xD0101010
    out.batch_mut(ScreenTexture::Solid).push_gradient_rect(
        0.0,
        0.0,
        res.display_width as f32,
        res.display_height as f32,
        SCREEN_BACKDROP_COLOR,
        SCREEN_BACKDROP_BOTTOM_COLOR,
    );
}

/// Renders a 1-to-1 vanilla 1.8.9 tiled `options_background.png` region
/// (`GuiScreen.drawBackground` / `GuiSlot.drawScreen` / `GuiSlot.overlayBackground`).
///
/// Emits one quad per `32×32` scaled-pixel tile aligned to screen-space `(0, 0)` with exact
/// vanilla tint (`[64/255, 64/255, 64/255, 1.0]` normal or `[32/255, 32/255, 32/255, 1.0]`
/// recessed). Edge tiles are clipped to `[x, x + w) × [y, y + h)` with exact proportional UVs
/// strictly inside `[0.0, 1.0]` so `ClampToEdge` GPU samplers tile seamlessly without artifacts.
pub(crate) fn push_options_bg_tiled_region(
    bg: &mut UiDrawList,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    gui_scale: f32,
    recessed: bool,
) {
    push_scrolled_background(bg, x, y, width, height, gui_scale, recessed, 0);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_scrolled_background(
    bg: &mut UiDrawList,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    gui_scale: f32,
    recessed: bool,
    scroll_y_px: i32,
) {
    let tint = if recessed {
        OPTIONS_BG_RECESSED_TINT
    } else {
        OPTIONS_BG_TINT
    };
    push_options_bg_tiled_region_tinted(bg, x, y, width, height, gui_scale, tint, scroll_y_px);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_options_bg_tiled_region_tinted(
    bg: &mut UiDrawList,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    gui_scale: f32,
    tint: [f32; 4],
    scroll_y_px: i32,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    const TILE: i32 = 32;
    const INV_TILE: f32 = 1.0 / (TILE as f32);

    let x_end = x + width;
    let y_end = y + height;
    let start_col = x.div_euclid(TILE);
    let end_col = (x_end - 1).div_euclid(TILE);
    let start_row = (y + scroll_y_px).div_euclid(TILE);
    let end_row = (y_end - 1 + scroll_y_px).div_euclid(TILE);

    for row in start_row..=end_row {
        let ty = row * TILE - scroll_y_px;
        let qy0 = ty.max(y);
        let qy1 = (ty + TILE).min(y_end);
        let tile_height = qy1 - qy0;
        if tile_height <= 0 {
            continue;
        }
        let v0 = ((qy0 - ty) as f32) * INV_TILE;
        let v1 = ((qy1 - ty) as f32) * INV_TILE;

        for col in start_col..=end_col {
            let tx = col * TILE;
            let qx0 = tx.max(x);
            let qx1 = (tx + TILE).min(x_end);
            let tile_width = qx1 - qx0;
            if tile_width <= 0 {
                continue;
            }
            let u0 = ((qx0 - tx) as f32) * INV_TILE;
            let u1 = ((qx1 - tx) as f32) * INV_TILE;
            push_scaled_textured_rect(bg, qx0, qy0, tile_width, tile_height, [u0, v0, u1, v1], tint, gui_scale);
        }
    }
}
