//! Sleep Screen (`GuiSleepMP.java`)

use super::push_centered_button_label;
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::i18n_bridge::tr;
use crate::screens::{BUTTON_HEIGHT, BUTTON_WIDTH, ScreenDrawBatches, ScreenTexture, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;
#[cfg(test)]
use crate::quad::measure_unicode_text;
#[cfg(test)]
use crate::screens::{BUTTON_TEXT_NORMAL, push_screen_text};

/// Interactive action on the vanilla 1.8.9 Sleeping overlay screen (`GuiSleepMP.java`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SleepScreenAction {
    /// Clicked the `"Leave Bed"` button (`GuiSleepMP.java:14`, sends stop-sleeping entity action).
    LeaveBed,
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for the `"Leave Bed"` button
/// (`GuiSleepMP.java:14`: `width / 2 - 100, height - 40, 200, 20`).
#[inline]
pub const fn sleep_leave_bed_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    (
        (res.scaled_width as i32) / 2 - BUTTON_WIDTH / 2,
        (res.scaled_height as i32) - 40,
        BUTTON_WIDTH,
        BUTTON_HEIGHT,
    )
}

/// Hit-tests the `"Leave Bed"` button on `GuiSleepMP` at display pixel `(mouse_x_px, mouse_y_px)`.
pub fn sleep_click_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<SleepScreenAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (bx, by, bw, bh) = sleep_leave_bed_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
        Some(SleepScreenAction::LeaveBed)
    } else {
        None
    }
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiSleepMP` draw batches (`"Leave Bed"` button at bottom center).
#[cfg(test)]
pub(crate) fn build_sleep_screen(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_scale = res.scale_factor as f32;
    let (bx, by, bw, bh) = sleep_leave_bed_rect(res);
    let hovered = sleep_click_at(res, mouse_x_px, mouse_y_px) == Some(SleepScreenAction::LeaveBed);

    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    push_vanilla_button_bg(
        widgets,
        bx,
        by,
        bw,
        bh,
        button_uv(true, hovered),
        gui_scale,
    );

    let leave_bed_label = tr("multiplayer.stopSleeping", "Leave Bed");
    push_centered_button_label(
        &mut out,
        bx,
        by,
        bw,
        bh,
        &leave_bed_label,
        button_text_color(true, hovered),
        gui_scale,
    );

    out.prune_empty();
    out
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiSleepMP` (`extends GuiChat`, `GuiSleepMP.java:7-44`,
/// `GuiChat.java:39, 202-210`) draw batches rendering BOTH:
/// 1. The bottom `GuiChat` input bar (`x = 2..sw - 2, y = sh - 14..sh - 2`, `0x80000000` black fill),
///    typed `chat_input` text at `(4, sh - 12)`, and blinking `"_"` cursor when `cursor_blink` is `true`.
/// 2. The centered `"Leave Bed"` button (`(sw / 2 - 100, sh - 40, 200, 20)`).
#[cfg(test)]
pub(super) fn build_sleep_screen_with_chat(
    res: ScaledResolution,
    mouse_x: f32,
    mouse_y: f32,
    chat_input: &str,
    cursor_blink: bool,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    // 1. Bottom `GuiChat` input box (`GuiChat.java:203`: drawRect(2, height - 14, width - 2, height - 2, 0x80000000))
    let bar_w = (gui_width - 4).max(1) as f32;
    out.batch_mut(ScreenTexture::Solid).push_rect(
        2.0 * gui_scale,
        ((gui_height - 14) as f32) * gui_scale,
        bar_w * gui_scale,
        12.0 * gui_scale,
        crate::screens::CHAT_INPUT_BG_COLOR,
    );

    // 2. Typed chat text at (4, sh - 12) + blinking `_` cursor (`GuiChat.java:39, 204`)
    let text_x = 4.0 * gui_scale;
    let text_y = ((gui_height - 12) as f32) * gui_scale;
    if !chat_input.is_empty() {
        push_screen_text(
            &mut out,
            text_x,
            text_y,
            gui_scale,
            chat_input,
            BUTTON_TEXT_NORMAL,
            true,
        );
    }
    if cursor_blink {
        let text_w = measure_unicode_text(gui_scale, chat_input);
        out.batch_mut(ScreenTexture::FontAscii).push_text(
            text_x + text_w,
            text_y,
            gui_scale,
            "_",
            BUTTON_TEXT_NORMAL,
            true,
        );
    }

    // 3. Vanilla `"Leave Bed"` button (`GuiSleepMP.java:11`)
    let (bx, by, bw, bh) = sleep_leave_bed_rect(res);
    let hovered = sleep_click_at(res, mouse_x, mouse_y) == Some(SleepScreenAction::LeaveBed);
    push_vanilla_button_bg(
        out.batch_mut(ScreenTexture::GuiWidgets),
        bx,
        by,
        bw,
        bh,
        button_uv(true, hovered),
        gui_scale,
    );

    let leave_bed_label = tr("multiplayer.stopSleeping", "Leave Bed");
    push_centered_button_label(
        &mut out,
        bx,
        by,
        bw,
        bh,
        &leave_bed_label,
        button_text_color(true, hovered),
        gui_scale,
    );

    out.prune_empty();
    out
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiSleepMP` (`extends GuiChat`, `GuiSleepMP.java:7-44`)
/// using the full [`crate::screens::ChatInputState`] (mid-line vertical `|` cursor, Left/Right/
/// Home/End navigation, Unicode routing) plus the centered `"Leave Bed"` button.
pub fn build_sleep_screen_with_chat_state(
    res: ScaledResolution,
    mouse_x: f32,
    mouse_y: f32,
    chat: &crate::screens::ChatInputState,
    time_secs: f64,
) -> ScreenDrawBatches {
    if !is_valid_resolution(res) {
        return ScreenDrawBatches::new();
    }
    let mut out = crate::screens::build_chat_screen(res, chat, time_secs);
    let gui_scale = res.scale_factor as f32;
    let (bx, by, bw, bh) = sleep_leave_bed_rect(res);
    let hovered = sleep_click_at(res, mouse_x, mouse_y) == Some(SleepScreenAction::LeaveBed);
    push_vanilla_button_bg(
        out.batch_mut(ScreenTexture::GuiWidgets),
        bx,
        by,
        bw,
        bh,
        button_uv(true, hovered),
        gui_scale,
    );
    let leave_bed_label = tr("multiplayer.stopSleeping", "Leave Bed");
    push_centered_button_label(
        &mut out,
        bx,
        by,
        bw,
        bh,
        &leave_bed_label,
        button_text_color(true, hovered),
        gui_scale,
    );
    out.prune_empty();
    out
}
