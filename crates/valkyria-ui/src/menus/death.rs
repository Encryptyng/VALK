//! Death / Game Over Screen (`GuiGameOver.java`)

use super::{
    DEATH_GRADIENT_BOTTOM, DEATH_GRADIENT_TOP, WHITE, measure_menu_text, push_centered_button_label, push_menu_text,
};
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::buttons::push_vanilla_button_bg;
use crate::i18n_bridge::tr;
use crate::screens::{
    BUTTON_HEIGHT, BUTTON_TEXT_DISABLED, BUTTON_TEXT_HOVERED, BUTTON_TEXT_NORMAL, BUTTON_WIDTH, ScreenDrawBatches,
    ScreenTexture, UV_BUTTON_DISABLED, UV_BUTTON_HOVERED, UV_BUTTON_NORMAL, mouse_to_gui,
};
use crate::vanilla_hud::ScaledResolution;

/// Interactive actions on the vanilla 1.8.9 Death / Game Over screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeathAction {
    Respawn,
    TitleScreen,
}

pub(super) const DEATH_ACTIONS: [DeathAction; 2] = [DeathAction::Respawn, DeathAction::TitleScreen];

/// Returns `(x, y, width, height)` in scaled GUI pixels for a Death Screen button.
///
/// Exact vanilla `GuiGameOver.java:21-22`:
/// - `Respawn`: `(width / 2 - 100, height / 4 + 72, 200, 20)`
/// - `Title screen`: `(width / 2 - 100, height / 4 + 96, 200, 20)`
#[inline]
pub const fn death_button_rect(res: ScaledResolution, action: DeathAction) -> (i32, i32, i32, i32) {
    let x = (res.scaled_width as i32) / 2 - BUTTON_WIDTH / 2;
    let base_y = (res.scaled_height as i32) / 4;
    let y = match action {
        DeathAction::Respawn => base_y + 72,
        DeathAction::TitleScreen => base_y + 96,
    };
    (x, y, BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Vanilla `GuiGameOver` button unlock cooldown in client ticks (`20` ticks = 1 second, `GuiGameOver.java:108`).
pub const DEATH_SCREEN_COOLDOWN_TICKS: u32 = 20;

/// Hit-tests the Death Screen buttons at physical display pixel `(mouse_x_px, mouse_y_px)`,
/// honoring the vanilla 20-tick button cooldown (`GuiGameOver.java:106-116`).
pub fn death_action_at_ex(
    res: ScaledResolution,
    ticks_open: u32,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<DeathAction> {
    if ticks_open < DEATH_SCREEN_COOLDOWN_TICKS {
        return None;
    }
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for action in DEATH_ACTIONS {
        let (bx, by, bw, bh) = death_button_rect(res, action);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(action);
        }
    }
    None
}

/// Hit-tests the Death Screen buttons at physical display pixel `(mouse_x_px, mouse_y_px)`.
#[cfg(test)]
pub(super) fn death_action_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<DeathAction> {
    death_action_at_ex(res, DEATH_SCREEN_COOLDOWN_TICKS, mouse_x_px, mouse_y_px)
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for the Hardcore Death Screen
/// `"Delete world"` / `"Leave server"` button (`GuiGameOver.java:16, 18`: `(sw / 2 - 100, sh / 4 + 96, 200, 20)`).
#[inline]
pub const fn death_hardcore_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    death_button_rect(res, DeathAction::TitleScreen)
}

/// Hit-tests the Hardcore Death Screen button at `(sw / 2 - 100, sh / 4 + 96, 200, 20)`,
/// honoring the vanilla 20-tick cooldown (`GuiGameOver.java:15-19, 101-105`).
pub fn death_hardcore_action_at(
    res: ScaledResolution,
    ticks_open: u32,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<DeathAction> {
    if ticks_open < DEATH_SCREEN_COOLDOWN_TICKS {
        return None;
    }
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (bx, by, bw, bh) = death_hardcore_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
        Some(DeathAction::TitleScreen)
    } else {
        None
    }
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiGameOver` draw batches with explicit `ticks_open`,
/// Hardcore mode (`"Game over!"`, `"You cannot respawn in hardcore mode!"`, single Delete/Leave button
/// at `sh / 4 + 96`), and the authentic 20-tick button unlock cooldown (`GuiGameOver.java:14-106`).
#[allow(clippy::too_many_arguments)]
pub fn build_death_screen_hardcore(
    res: ScaledResolution,
    score: i32,
    ticks_open: u32,
    is_hardcore: bool,
    is_singleplayer: bool,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    if !is_hardcore {
        return build_death_screen_ex(res, score, ticks_open, mouse_x_px, mouse_y_px);
    }
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }
    let gui_width = res.scaled_width as i32;
    let gui_scale = res.scale_factor as f32;
    let buttons_enabled = ticks_open >= DEATH_SCREEN_COOLDOWN_TICKS;
    let hovered = if buttons_enabled {
        death_hardcore_action_at(res, ticks_open, mouse_x_px, mouse_y_px)
    } else {
        None
    };

    out.batch_mut(ScreenTexture::Solid).push_gradient_rect(
        0.0,
        0.0,
        res.display_width as f32,
        res.display_height as f32,
        DEATH_GRADIENT_TOP,
        DEATH_GRADIENT_BOTTOM,
    );

    // Exact vanilla `GuiGameOver.java:16, 18`: Hardcore button is at `height / 4 + 96` (TitleScreen row).
    let (bx, by, bw, bh) = death_hardcore_button_rect(res);
    let uv = if !buttons_enabled {
        UV_BUTTON_DISABLED
    } else if hovered == Some(DeathAction::TitleScreen) {
        UV_BUTTON_HOVERED
    } else {
        UV_BUTTON_NORMAL
    };
    push_vanilla_button_bg(out.batch_mut(ScreenTexture::GuiWidgets), bx, by, bw, bh, uv, gui_scale);

    let title = tr("deathScreen.title.hardcore", "Game over!");
    let title_scale = 2.0 * gui_scale;
    let title_w = measure_menu_text(title_scale, &title);
    push_menu_text(
        &mut out,
        (gui_width as f32) * 0.5 * gui_scale - title_w * 0.5,
        60.0 * gui_scale,
        title_scale,
        &title,
        WHITE,
        true,
    );

    let sub = tr(
        "deathScreen.hardcoreInfo",
        "You cannot respawn in hardcore mode!",
    );
    let sub_w = measure_menu_text(1.0, &sub);
    push_menu_text(
        &mut out,
        ((gui_width as f32) * 0.5 - sub_w * 0.5) * gui_scale,
        144.0 * gui_scale,
        gui_scale,
        &sub,
        WHITE,
        true,
    );

    let score_prefix = tr("deathScreen.score", "Score");
    let score_text = format!("{score_prefix}: §e{score}");
    let score_w = measure_menu_text(1.0, &score_text);
    push_menu_text(
        &mut out,
        ((gui_width as f32) * 0.5 - score_w * 0.5) * gui_scale,
        100.0 * gui_scale,
        gui_scale,
        &score_text,
        WHITE,
        true,
    );

    let label = if is_singleplayer {
        tr("deathScreen.deleteWorld", "Delete world")
    } else {
        tr("deathScreen.leaveServer", "Leave server")
    };
    let text_color = if !buttons_enabled {
        BUTTON_TEXT_DISABLED
    } else if hovered == Some(DeathAction::TitleScreen) {
        BUTTON_TEXT_HOVERED
    } else {
        BUTTON_TEXT_NORMAL
    };
    push_centered_button_label(&mut out, bx, by, bw, bh, &label, text_color, gui_scale);

    out.prune_empty();
    out
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiGameOver` draw batches with explicit `ticks_open` for the
/// authentic 20-tick button unlock cooldown (`GuiGameOver.java:43, 106-116`).
pub fn build_death_screen_ex(
    res: ScaledResolution,
    score: i32,
    ticks_open: u32,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_scale = res.scale_factor as f32;
    let buttons_enabled = ticks_open >= DEATH_SCREEN_COOLDOWN_TICKS;
    let hovered = if buttons_enabled {
        death_action_at_ex(res, ticks_open, mouse_x_px, mouse_y_px)
    } else {
        None
    };

    // 1. Exact vanilla red gradient (`1615855616` = `#60500000` -> `-1602211792` = `#A0803030`)
    out.batch_mut(ScreenTexture::Solid).push_gradient_rect(
        0.0,
        0.0,
        res.display_width as f32,
        res.display_height as f32,
        DEATH_GRADIENT_TOP,
        DEATH_GRADIENT_BOTTOM,
    );

    // 2. `Respawn` and `Title screen` 200×20 `widgets.png` buttons (disabled for first 20 ticks)
    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    for action in DEATH_ACTIONS {
        let (bx, by, bw, bh) = death_button_rect(res, action);
        let uv = if !buttons_enabled {
            UV_BUTTON_DISABLED
        } else if hovered == Some(action) {
            UV_BUTTON_HOVERED
        } else {
            UV_BUTTON_NORMAL
        };
        push_vanilla_button_bg(widgets, bx, by, bw, bh, uv, gui_scale);
    }

    // 3. Title `"You died!"` at 2× scale (`y = 30 * 2 = 60`), `"Score: §e{score}"` at `y = 100`, button labels
    let title = tr("deathScreen.title", "You died!");
    let title_scale = 2.0 * gui_scale;
    let title_w = measure_menu_text(title_scale, &title);
    push_menu_text(
        &mut out,
        (gui_width as f32) * 0.5 * gui_scale - title_w * 0.5,
        60.0 * gui_scale,
        title_scale,
        &title,
        WHITE,
        true,
    );

    let score_prefix = tr("deathScreen.score", "Score");
    let score_text = format!("{score_prefix}: §e{score}");
    let score_w = measure_menu_text(1.0, &score_text);
    push_menu_text(
        &mut out,
        ((gui_width as f32) * 0.5 - score_w * 0.5) * gui_scale,
        100.0 * gui_scale,
        gui_scale,
        &score_text,
        WHITE,
        true,
    );

    for (action, key, fallback) in [
        (DeathAction::Respawn, "deathScreen.respawn", "Respawn"),
        (DeathAction::TitleScreen, "deathScreen.titleScreen", "Title screen"),
    ] {
        let (bx, by, bw, bh) = death_button_rect(res, action);
        let text_color = if !buttons_enabled {
            BUTTON_TEXT_DISABLED
        } else if hovered == Some(action) {
            BUTTON_TEXT_HOVERED
        } else {
            BUTTON_TEXT_NORMAL
        };
        let label = tr(key, fallback);
        push_centered_button_label(&mut out, bx, by, bw, bh, &label, text_color, gui_scale);
    }

    out.prune_empty();
    out
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiGameOver` draw batches.
///
/// Renders:
/// - Exact vanilla red vertical gradient (`#60500000` -> `#A0803030`)
/// - `"You died!"` at 2× scale centered at `y = 60` (`GuiGameOver.java:73-76`)
/// - `"Score: §e{score}"` centered at `y = 100` (`GuiGameOver.java:82-88`)
/// - `Respawn` and `Title screen` 200×20 `widgets.png` buttons
#[cfg(test)]
pub(crate) fn build_death_screen(
    res: ScaledResolution,
    score: i32,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    build_death_screen_ex(res, score, DEATH_SCREEN_COOLDOWN_TICKS, mouse_x_px, mouse_y_px)
}
