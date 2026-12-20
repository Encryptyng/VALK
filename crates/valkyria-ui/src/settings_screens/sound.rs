//! Music & Sounds (`GuiScreenOptionsSounds.java` + `SoundCategory.java`)

use super::{OPTION_BUTTON_WIDTH, SOUND_CATEGORY_COUNT, SOUND_MASTER_SLIDER_WIDTH, slider_ratio_at};
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::background::push_scrolled_background;
use crate::components::buttons::{button_text_color, button_uv, clamp_unit_ratio, push_vanilla_button_bg, push_vanilla_slider};
use crate::components::text::{push_centered_button_label, push_centered_title_screen};
use crate::i18n_bridge::tr;
use crate::screens::{BUTTON_HEIGHT, BUTTON_WIDTH, ScreenDrawBatches, ScreenTexture, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;

pub use valkyria_core::SoundCategory;

/// Live volume levels (`0.0..=1.0`) for all 9 vanilla 1.8.9 sound categories.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundSettingsValues {
    pub volumes: [f32; SOUND_CATEGORY_COUNT],
}

impl Default for SoundSettingsValues {
    fn default() -> Self {
        Self {
            volumes: [1.0; SOUND_CATEGORY_COUNT],
        }
    }
}

/// Interactive action returned by [`sounds_click_at`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundSettingsAction {
    SetVolume(SoundCategory, f32),
    Done,
}

impl SoundSettingsValues {
    /// Returns the clamped `0.0..=1.0` volume for `category`.
    #[inline]
    pub fn volume(&self, category: SoundCategory) -> f32 {
        clamp_unit_ratio(self.volumes[category.index()])
    }

    /// Sets the volume for `category` (clamped to `0.0..=1.0`).
    #[inline]
    pub fn set_volume(&mut self, category: SoundCategory, value: f32) {
        if value.is_finite() {
            self.volumes[category.index()] = value.clamp(0.0, 1.0);
        }
    }

    /// Applies a [`SoundSettingsAction`] to `self`. Returns `true` when `Done`.
    pub fn apply(&mut self, action: SoundSettingsAction) -> bool {
        match action {
            SoundSettingsAction::SetVolume(cat, vol) => {
                self.set_volume(cat, vol);
                false
            }
            SoundSettingsAction::Done => true,
        }
    }
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a sound category slider
/// (`GuiScreenOptionsSounds.java:26-47`).
///
/// - `Master`: `(sw/2 - 155, sh/6 - 12, 310, 20)` (full width across both columns)
/// - Other 8 categories (`idx = 2..=9`):
///   `(sw/2 - 155 + (idx % 2) * 160, sh/6 - 12 + 24 * (idx / 2), 150, 20)`
#[inline]
pub const fn sound_slider_rect(
    res: ScaledResolution,
    category: SoundCategory,
) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let base_y = (res.scaled_height as i32) / 6 - 12;
    match category {
        SoundCategory::Master => (gui_width / 2 - 155, base_y, SOUND_MASTER_SLIDER_WIDTH, BUTTON_HEIGHT),
        _ => {
            // `Master` takes slot 0..=1 (`var1 += 2`), so non-master categories start at slot 2.
            let slot = (category as i32) + 1;
            let x = gui_width / 2 - 155 + (slot % 2) * 160;
            let y = base_y + 24 * (slot / 2);
            (x, y, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
        }
    }
}

/// Returns `(x, y, width, height)` for the Music & Sounds `"Done"` button
/// Ten GUI pixels below the last slider.
#[inline]
pub const fn sounds_done_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 - BUTTON_WIDTH / 2, gui_height / 6 + 114, BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Formats a vanilla 1.8.9 localized sound slider label (`"{Category}: OFF"` at `0%`, `"{Category}: {pct}%"` otherwise).
pub fn format_sound_label(category: SoundCategory, volume: f32) -> String {
    let prefix = tr(category.lang_key(), category.label());
    let v = clamp_unit_ratio(volume);
    if v <= 0.0001 {
        format!("{prefix}: {}", tr("options.off", "OFF"))
    } else {
        let pct = (v * 100.0).round() as i32;
        format!("{prefix}: {pct}%")
    }
}

/// Hit-tests the Music & Sounds screen at physical display pixel `(mouse_x_px, mouse_y_px)`.
pub fn sounds_click_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<SoundSettingsAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let slider_gui_x = mouse_x_px / (res.scale_factor as f32);

    for cat in SoundCategory::ALL {
        let (bx, by, bw, bh) = sound_slider_rect(res, cat);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(SoundSettingsAction::SetVolume(
                cat,
                slider_ratio_at(slider_gui_x, bx, bw),
            ));
        }
    }

    let (dx, dy, dw, dh) = sounds_done_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, dx, dy, dw, dh) {
        return Some(SoundSettingsAction::Done);
    }

    None
}

/// Continuous drag helper for Music & Sounds sliders.
///
/// Unlike [`sounds_click_at`], dragging only emits [`SoundSettingsAction::SetVolume`] updates
/// for the 9 sound category sliders and never triggers [`SoundSettingsAction::Done`].
#[cfg(test)]
pub(super) fn sounds_drag_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<SoundSettingsAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let slider_gui_x = mouse_x_px / (res.scale_factor as f32);

    for cat in SoundCategory::ALL {
        let (bx, by, bw, bh) = sound_slider_rect(res, cat);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(SoundSettingsAction::SetVolume(
                cat,
                slider_ratio_at(slider_gui_x, bx, bw),
            ));
        }
    }

    None
}

/// Computes a continuous drag volume update for a locked [`SoundCategory`] slider at horizontal
/// display coordinate `mouse_x_px` (clamped smoothly to `0.0..=1.0` even if dragged past the edges).
pub fn sound_slider_drag_value(
    res: ScaledResolution,
    category: SoundCategory,
    mouse_x_px: f32,
) -> Option<SoundSettingsAction> {
    if !is_valid_resolution(res) || !mouse_x_px.is_finite() {
        return None;
    }
    let mouse_gui_x = mouse_x_px / (res.scale_factor as f32);
    let (bx, _, bw, _) = sound_slider_rect(res, category);
    Some(SoundSettingsAction::SetVolume(
        category,
        slider_ratio_at(mouse_gui_x, bx, bw),
    ))
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiScreenOptionsSounds` draw batches.
pub fn build_sounds_screen(
    res: ScaledResolution,
    vals: &SoundSettingsValues,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let mouse_gui = mouse_to_gui(res, mouse_x_px, mouse_y_px);

    // 1. Full-screen tiled `options_background.png` (`64/255` tint)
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

    // 2. All 9 sound sliders + `"Done"` button in `widgets.png`
    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    for cat in SoundCategory::ALL {
        let (bx, by, bw, bh) = sound_slider_rect(res, cat);
        push_vanilla_slider(widgets, bx, by, bw, bh, vals.volume(cat), gui_scale);
    }
    let (dx, dy, dw, dh) = sounds_done_button_rect(res);
    let done_hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, dx, dy, dw, dh));
    push_vanilla_button_bg(
        widgets,
        dx,
        dy,
        dw,
        dh,
        button_uv(true, done_hovered),
        gui_scale,
    );

    // 3. Title `"Music & Sound Options"` at `y = 15` (`GuiScreenOptionsSounds.java:65`) + labels
    let title = tr("options.sounds.title", "Music & Sound Options");
    push_centered_title_screen(&mut out, gui_width, 15, &title, gui_scale);

    for cat in SoundCategory::ALL {
        let (bx, by, bw, bh) = sound_slider_rect(res, cat);
        let hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, bx, by, bw, bh));
        let label = format_sound_label(cat, vals.volume(cat));
        push_centered_button_label(
            &mut out,
            bx,
            by,
            bw,
            bh,
            &label,
            button_text_color(true, hovered),
            gui_scale,
        );
    }
    let done_label = tr("gui.done", "Done");
    push_centered_button_label(
        &mut out,
        dx,
        dy,
        dw,
        dh,
        &done_label,
        button_text_color(true, done_hovered),
        gui_scale,
    );

    out.prune_empty();
    out
}
