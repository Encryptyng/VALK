//! Options Screen (`GuiOptions.java` + `GuiOptionSlider.java`)

use super::{
    FOV_MAX_DEG, FOV_MIN_DEG, OPTION_BUTTON_WIDTH, WHITE, lock_icon_uv,
    push_centered_button_label, slider_ratio_at,
};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_textured_rect};
use crate::components::background::push_options_bg_tiled_region;
use crate::components::buttons::{button_uv, push_vanilla_button_bg, push_vanilla_slider};
use crate::i18n_bridge::tr;
use crate::screens::{
    BUTTON_HEIGHT, BUTTON_TEXT_DISABLED, BUTTON_TEXT_HOVERED, BUTTON_TEXT_NORMAL, BUTTON_WIDTH, ScreenDrawBatches,
    ScreenTexture, UV_BUTTON_DISABLED, mouse_to_gui,
};
use crate::vanilla_hud::ScaledResolution;

/// Live option values displayed and edited by the vanilla 1.8.9 Options menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OptionsSliderValues {
    /// Field of View in degrees (`30.0..=110.0`, vanilla default `70.0`).
    pub fov_deg: f32,
    /// Mouse sensitivity in vanilla normalized range (`0.0..=1.0`, displayed as `0%..=200%`).
    pub sensitivity: f32,
    /// Render distance in chunks (`2..=32`, vanilla default `12`).
    pub render_distance: u8,
    /// GUI scale (`0` = Auto, `1` = Small, `2` = Normal, `3` = Large).
    pub gui_scale: u8,
    /// Vertical sync enabled.
    pub vsync: bool,
    /// View bobbing enabled.
    pub bob_view: bool,
    /// Smooth lighting / per-vertex ambient occlusion enabled.
    pub vertex_ao: bool,
    /// World difficulty (`0` = Peaceful, `1` = Easy, `2` = Normal, `3` = Hard; vanilla default `2`).
    pub difficulty: u8,
    /// Vanilla `options.realmsNotifications` (`Realms Notifications: ON/OFF`, shown on Main Menu Options).
    pub realms_notifications: bool,
    /// Vanilla `snooperEnabled` (`Allow Snooper: ON/OFF`).
    pub snooper_enabled: bool,
}

impl Default for OptionsSliderValues {
    fn default() -> Self {
        Self {
            fov_deg: 70.0,
            sensitivity: 0.5,
            render_distance: 12,
            gui_scale: 0,
            vsync: true,
            bob_view: true,
            vertex_ao: true,
            difficulty: 2,
            realms_notifications: true,
            snooper_enabled: true,
        }
    }
}

impl OptionsSliderValues {
    /// Applies an [`OptionsAction`] directly to `self`. Returns `true` if `OptionsAction::Done`.
    pub fn apply(&mut self, action: OptionsAction) -> bool {
        match action {
            OptionsAction::SetFov(fov) => {
                if fov.is_finite() {
                    self.fov_deg = fov.clamp(FOV_MIN_DEG, FOV_MAX_DEG);
                }
                false
            }
            OptionsAction::ToggleRealmsNotifications(v) => {
                self.realms_notifications = v;
                false
            }
            OptionsAction::CycleDifficulty(diff) => {
                self.difficulty = diff % 4;
                false
            }
            OptionsAction::ToggleSnooper(v) => {
                self.snooper_enabled = v;
                false
            }
            OptionsAction::LockDifficulty
            | OptionsAction::SuperSecretSettings
            | OptionsAction::OpenSounds
            | OptionsAction::OpenVideoSettings
            | OptionsAction::OpenControls
            | OptionsAction::OpenLanguage
            | OptionsAction::OpenResourcePacks
            | OptionsAction::OpenSkinCustomization
            | OptionsAction::OpenChatSettings => false,
            OptionsAction::Done => true,
        }
    }
}

/// Vanilla 1.8.9 `GuiOptions.java:52-79` difficulty slot state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OptionsDifficultyMode {
    /// Main menu (`mc.theWorld == null`): NO Difficulty button; shows `Realms Notifications` instead.
    Hidden,
    /// In-game singleplayer (non-Hardcore, unlocked): `130×20` Difficulty + `20×20` unlocked lock icon.
    SingleplayerUnlocked,
    /// In-game singleplayer (locked): `130×20` disabled Difficulty + `20×20` disabled locked icon.
    SingleplayerLocked,
    /// In-game multiplayer or Hardcore: `150×20` disabled Difficulty, no lock icon.
    DisabledNoLock,
}

/// Interactive controls rendered on the exact vanilla 1.8.9 `GuiOptions` screen (`GuiOptions.java:30-105`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OptionsControl {
    FovSlider,
    RealmsNotificationsButton,
    DifficultyButton,
    DifficultyLockButton,
    SkinCustomizationButton,
    SuperSecretButton,
    SoundsButton,
    BroadcastSettingsButton,
    VideoSettingsButton,
    ControlsButton,
    LanguageButton,
    ChatSettingsButton,
    ResourcePacksButton,
    SnooperButton,
    DoneButton,
}

const OPTIONS_COMMON_CONTROLS: [OptionsControl; 12] = [
    OptionsControl::FovSlider,
    OptionsControl::SkinCustomizationButton,
    OptionsControl::SuperSecretButton,
    OptionsControl::SoundsButton,
    OptionsControl::BroadcastSettingsButton,
    OptionsControl::VideoSettingsButton,
    OptionsControl::ControlsButton,
    OptionsControl::LanguageButton,
    OptionsControl::ChatSettingsButton,
    OptionsControl::ResourcePacksButton,
    OptionsControl::SnooperButton,
    OptionsControl::DoneButton,
];

/// Action returned when clicking or dragging a control on the Options screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OptionsAction {
    /// FOV slider value in degrees (`30.0..=110.0`), snapped to 1° step.
    SetFov(f32),
    /// Toggled `Realms Notifications` on Main Menu Options (`GuiOptions.java:71-78`).
    ToggleRealmsNotifications(bool),
    /// Next cycled world difficulty (`(vals.difficulty + 1) % 4`: Peaceful -> Easy -> Normal -> Hard).
    CycleDifficulty(u8),
    /// Clicked the `20×20` Difficulty Lock button (`GuiOptions.java:60-63, 140-153`).
    LockDifficulty,
    /// `"Super Secret Settings..."` button clicked (`GuiOptions.java:84, 160-162`).
    SuperSecretSettings,
    /// `"Music & Sounds..."` sub-screen button clicked.
    OpenSounds,
    /// `"Video Settings..."` sub-screen button clicked.
    OpenVideoSettings,
    /// `"Controls..."` sub-screen button clicked.
    OpenControls,
    /// `"Language..."` sub-screen button clicked.
    OpenLanguage,
    /// `"Resource Packs..."` sub-screen button clicked.
    OpenResourcePacks,
    /// `"Skin Customization..."` sub-screen button clicked (`GuiCustomizeSkin`).
    OpenSkinCustomization,
    /// `"Chat Settings..."` sub-screen button clicked (`ScreenChatOptions`).
    OpenChatSettings,
    /// `"Snooper Settings..."` button clicked (`GuiOptions.java:103`).
    ToggleSnooper(bool),
    /// `"Done"` button clicked.
    Done,
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for an Options screen control.
///
/// Vertically centered version of the 1.8.9 two-column grid.
/// - Left column: `sw / 2 - 155`, width `150`
/// - Right column: `sw / 2 + 5`, width `150` (Difficulty is `130` + `20` lock in singleplayer)
/// - Done button at `sw / 2 - 100`, `sh / 2 + 80`, width `200`
#[inline]
pub const fn options_control_rect(
    res: ScaledResolution,
    control: OptionsControl,
) -> (i32, i32, i32, i32) {
    options_control_rect_for_mode(res, control, OptionsDifficultyMode::SingleplayerUnlocked)
}

#[inline]
const fn options_control_rect_for_mode(
    res: ScaledResolution,
    control: OptionsControl,
    difficulty_mode: OptionsDifficultyMode,
) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let base_y = (res.scaled_height as i32) / 2 - 88;
    let left_x = gui_center_x - 155;
    let right_x = gui_center_x + 5;
    match control {
        OptionsControl::FovSlider => (left_x, base_y + 8, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT),
        OptionsControl::RealmsNotificationsButton => {
            (right_x, base_y + 8, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
        }
        OptionsControl::DifficultyButton => {
            let w = match difficulty_mode {
                OptionsDifficultyMode::SingleplayerUnlocked
                | OptionsDifficultyMode::SingleplayerLocked => OPTION_BUTTON_WIDTH - 20,
                OptionsDifficultyMode::Hidden | OptionsDifficultyMode::DisabledNoLock => {
                    OPTION_BUTTON_WIDTH
                }
            };
            (right_x, base_y + 8, w, BUTTON_HEIGHT)
        }
        OptionsControl::DifficultyLockButton => {
            (right_x + OPTION_BUTTON_WIDTH - 20, base_y + 8, 20, BUTTON_HEIGHT)
        }
        OptionsControl::SkinCustomizationButton => {
            (left_x, base_y + 42, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
        }
        OptionsControl::SuperSecretButton => {
            (right_x, base_y + 42, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
        }
        OptionsControl::SoundsButton => (left_x, base_y + 66, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT),
        OptionsControl::BroadcastSettingsButton => {
            (right_x, base_y + 66, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
        }
        OptionsControl::VideoSettingsButton => {
            (left_x, base_y + 90, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
        }
        OptionsControl::ControlsButton => (right_x, base_y + 90, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT),
        OptionsControl::LanguageButton => (left_x, base_y + 114, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT),
        OptionsControl::ChatSettingsButton => {
            (right_x, base_y + 114, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
        }
        OptionsControl::ResourcePacksButton => {
            (left_x, base_y + 138, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
        }
        OptionsControl::SnooperButton => (right_x, base_y + 138, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT),
        OptionsControl::DoneButton => {
            (gui_center_x - BUTTON_WIDTH / 2, base_y + 168, BUTTON_WIDTH, BUTTON_HEIGHT)
        }
    }
}

/// Top of the eight-pixel title with a 13-pixel gap before the first row.
pub(crate) fn options_title_y(res: ScaledResolution) -> i32 {
    options_control_rect(res, OptionsControl::FovSlider).1 - 21
}

fn active_options_controls(difficulty_mode: OptionsDifficultyMode) -> Vec<OptionsControl> {
    let mut list = Vec::with_capacity(14);
    list.push(OptionsControl::FovSlider);
    match difficulty_mode {
        OptionsDifficultyMode::Hidden => list.push(OptionsControl::RealmsNotificationsButton),
        OptionsDifficultyMode::SingleplayerUnlocked | OptionsDifficultyMode::SingleplayerLocked => {
            list.push(OptionsControl::DifficultyButton);
            list.push(OptionsControl::DifficultyLockButton);
        }
        OptionsDifficultyMode::DisabledNoLock => {
            list.push(OptionsControl::DifficultyButton);
        }
    }
    list.extend_from_slice(&OPTIONS_COMMON_CONTROLS[1..]);
    list
}

/// Normalized slider ratio `0.0..=1.0` for FOV (`30.0..=110.0`).
#[inline]
pub fn fov_to_ratio(fov_deg: f32) -> f32 {
    if !fov_deg.is_finite() {
        return 0.5;
    }
    ((fov_deg.clamp(FOV_MIN_DEG, FOV_MAX_DEG) - FOV_MIN_DEG) / (FOV_MAX_DEG - FOV_MIN_DEG))
        .clamp(0.0, 1.0)
}

/// Denormalizes slider ratio `0.0..=1.0` to FOV degrees (`30.0..=110.0`, 1° step).
#[inline]
pub fn ratio_to_fov(ratio: f32) -> f32 {
    let r = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.5
    };
    (FOV_MIN_DEG + r * (FOV_MAX_DEG - FOV_MIN_DEG))
        .round()
        .clamp(FOV_MIN_DEG, FOV_MAX_DEG)
}

/// Hit-tests the Options screen controls at display pixel `(mouse_x_px, mouse_y_px)` and computes
/// the resulting [`OptionsAction`], including exact `0.0..=1.0` FOV slider drag ratios and toggles.
#[cfg(test)]
pub(crate) fn options_click_at(
    res: ScaledResolution,
    vals: &OptionsSliderValues,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<OptionsAction> {
    options_click_at_ex(
        res,
        vals,
        mouse_x_px,
        mouse_y_px,
        OptionsDifficultyMode::SingleplayerUnlocked,
    )
}

/// Hit-tests the exact vanilla 1.8.9 `GuiOptions` controls (`GuiOptions.java:30-105`) with
/// explicit [`OptionsDifficultyMode`] (Main Menu hides Difficulty and shows Realms Notifications).
pub fn options_click_at_ex(
    res: ScaledResolution,
    vals: &OptionsSliderValues,
    mouse_x_px: f32,
    mouse_y_px: f32,
    difficulty_mode: OptionsDifficultyMode,
) -> Option<OptionsAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let slider_gui_x = mouse_x_px / (res.scale_factor as f32);

    for control in active_options_controls(difficulty_mode) {
        let (bx, by, bw, bh) = options_control_rect_for_mode(res, control, difficulty_mode);
        if !point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            continue;
        }
        return match control {
            OptionsControl::FovSlider => {
                let ratio = slider_ratio_at(slider_gui_x, bx, bw);
                Some(OptionsAction::SetFov(ratio_to_fov(ratio)))
            }
            OptionsControl::RealmsNotificationsButton => {
                Some(OptionsAction::ToggleRealmsNotifications(!vals.realms_notifications))
            }
            OptionsControl::DifficultyButton => {
                if difficulty_mode == OptionsDifficultyMode::SingleplayerUnlocked {
                    Some(OptionsAction::CycleDifficulty(vals.difficulty.wrapping_add(1) % 4))
                } else {
                    None
                }
            }
            OptionsControl::DifficultyLockButton => {
                if difficulty_mode == OptionsDifficultyMode::SingleplayerUnlocked {
                    Some(OptionsAction::LockDifficulty)
                } else {
                    None
                }
            }
            OptionsControl::SkinCustomizationButton => Some(OptionsAction::OpenSkinCustomization),
            OptionsControl::SuperSecretButton => Some(OptionsAction::SuperSecretSettings),
            OptionsControl::SoundsButton => Some(OptionsAction::OpenSounds),
            OptionsControl::BroadcastSettingsButton => None,
            OptionsControl::VideoSettingsButton => Some(OptionsAction::OpenVideoSettings),
            OptionsControl::ControlsButton => Some(OptionsAction::OpenControls),
            OptionsControl::LanguageButton => Some(OptionsAction::OpenLanguage),
            OptionsControl::ChatSettingsButton => Some(OptionsAction::OpenChatSettings),
            OptionsControl::ResourcePacksButton => Some(OptionsAction::OpenResourcePacks),
            OptionsControl::SnooperButton => Some(OptionsAction::ToggleSnooper(!vals.snooper_enabled)),
            OptionsControl::DoneButton => Some(OptionsAction::Done),
        };
    }
    None
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiOptions` draw batches.
#[cfg(test)]
pub(crate) fn build_options_menu(
    res: ScaledResolution,
    vals: &OptionsSliderValues,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    build_options_menu_ex(
        res,
        vals,
        mouse_x_px,
        mouse_y_px,
        OptionsDifficultyMode::SingleplayerUnlocked,
    )
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiOptions` draw batches (`GuiOptions.java:30-105`) with
/// explicit [`OptionsDifficultyMode`].
pub fn build_options_menu_ex(
    res: ScaledResolution,
    vals: &OptionsSliderValues,
    mouse_x_px: f32,
    mouse_y_px: f32,
    difficulty_mode: OptionsDifficultyMode,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let active_controls = active_options_controls(difficulty_mode);
    let hovered_control = options_control_at(res, mouse_x_px, mouse_y_px, difficulty_mode);

    // 1. Real tiled vanilla `options_background.png` backdrop (`GuiScreen.drawBackground`)
    let bg = out.batch_mut(ScreenTexture::OptionsBackground);
    push_options_bg_tiled_region(bg, 0, 0, gui_width, gui_height, gui_scale, false);

    // 2. Vanilla `widgets.png` FOV slider + 2-column buttons (`GuiOptions.java:34-105`)
    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    for &control in &active_controls {
        let (bx, by, bw, bh) = options_control_rect_for_mode(res, control, difficulty_mode);
        let is_hovered = hovered_control == Some(control);
        match control {
            OptionsControl::FovSlider => {
                push_vanilla_slider(widgets, bx, by, bw, bh, fov_to_ratio(vals.fov_deg), gui_scale);
            }
            OptionsControl::DifficultyButton => {
                let enabled = difficulty_mode == OptionsDifficultyMode::SingleplayerUnlocked;
                let uv = button_uv(enabled, is_hovered);
                push_vanilla_button_bg(widgets, bx, by, bw, bh, uv, gui_scale);
            }
            OptionsControl::DifficultyLockButton => {
                let locked = difficulty_mode == OptionsDifficultyMode::SingleplayerLocked;
                let enabled = !locked;
                let lock_uv = lock_icon_uv(locked, enabled, is_hovered);
                push_scaled_textured_rect(widgets, bx, by, bw, bh, lock_uv, WHITE, gui_scale);
            }
            OptionsControl::BroadcastSettingsButton => {
                push_vanilla_button_bg(widgets, bx, by, bw, bh, UV_BUTTON_DISABLED, gui_scale);
            }
            OptionsControl::RealmsNotificationsButton
            | OptionsControl::SkinCustomizationButton
            | OptionsControl::SuperSecretButton
            | OptionsControl::SoundsButton
            | OptionsControl::VideoSettingsButton
            | OptionsControl::ControlsButton
            | OptionsControl::LanguageButton
            | OptionsControl::ChatSettingsButton
            | OptionsControl::ResourcePacksButton
            | OptionsControl::SnooperButton
            | OptionsControl::DoneButton => {
                let uv = button_uv(true, is_hovered);
                push_vanilla_button_bg(widgets, bx, by, bw, bh, uv, gui_scale);
            }
        }
    }

    // 3. Title `"Options"` (`GuiOptions.java:219`) + button labels
    let title = tr("options.title", "Options");
    crate::components::text::push_centered_title_screen(&mut out, gui_width, options_title_y(res), &title, gui_scale);

    let on_text = tr("options.on", "ON");
    let off_text = tr("options.off", "OFF");
    let fov_label = format_fov_label(vals.fov_deg);
    let realms_label = format!(
        "{}: {}",
        tr("options.realmsNotifications", "Realms Notifications"),
        if vals.realms_notifications {
            &on_text
        } else {
            &off_text
        }
    );
    let difficulty_label = format_difficulty_label(vals.difficulty);
    let skin_label = tr("options.skinCustomisation", "Skin Customization...");
    let sounds_label = tr("options.sounds", "Music & Sounds...");
    let stream_label = tr("options.stream", "Broadcast Settings...");
    let video_label = tr("options.video", "Video Settings...");
    let controls_label = tr("options.controls", "Controls...");
    let language_label = tr("options.language", "Language...");
    let chat_label = tr("options.chat.title", "Chat Settings...");
    let resourcepack_label = tr("options.resourcepack", "Resource Packs...");
    let snooper_label = tr("options.snooper.view", "Snooper Settings...");
    let done_label = tr("gui.done", "Done");

    for &control in &active_controls {
        if control == OptionsControl::DifficultyLockButton {
            continue;
        }
        let label: &str = match control {
            OptionsControl::FovSlider => fov_label.as_str(),
            OptionsControl::RealmsNotificationsButton => realms_label.as_str(),
            OptionsControl::DifficultyButton => difficulty_label.as_str(),
            OptionsControl::SkinCustomizationButton => skin_label.as_ref(),
            OptionsControl::SuperSecretButton => "Super Secret Settings...",
            OptionsControl::SoundsButton => sounds_label.as_ref(),
            OptionsControl::BroadcastSettingsButton => stream_label.as_ref(),
            OptionsControl::VideoSettingsButton => video_label.as_ref(),
            OptionsControl::ControlsButton => controls_label.as_ref(),
            OptionsControl::LanguageButton => language_label.as_ref(),
            OptionsControl::ChatSettingsButton => chat_label.as_ref(),
            OptionsControl::ResourcePacksButton => resourcepack_label.as_ref(),
            OptionsControl::SnooperButton => snooper_label.as_ref(),
            OptionsControl::DoneButton => done_label.as_ref(),
            OptionsControl::DifficultyLockButton => continue,
        };
        let (bx, by, bw, bh) = options_control_rect_for_mode(res, control, difficulty_mode);
        let enabled = match control {
            OptionsControl::DifficultyButton => {
                difficulty_mode == OptionsDifficultyMode::SingleplayerUnlocked
            }
            OptionsControl::BroadcastSettingsButton => false,
            _ => true,
        };
        let text_color = if !enabled {
            BUTTON_TEXT_DISABLED
        } else if hovered_control == Some(control) {
            BUTTON_TEXT_HOVERED
        } else {
            BUTTON_TEXT_NORMAL
        };
        push_centered_button_label(&mut out, bx, by, bw, bh, label, text_color, gui_scale);
    }

    out.prune_empty();
    out
}

fn options_control_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
    difficulty_mode: OptionsDifficultyMode,
) -> Option<OptionsControl> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for control in active_options_controls(difficulty_mode) {
        let (bx, by, bw, bh) = options_control_rect_for_mode(res, control, difficulty_mode);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(control);
        }
    }
    None
}

fn format_fov_label(fov_deg: f32) -> String {
    let fov = if fov_deg.is_finite() {
        fov_deg.clamp(FOV_MIN_DEG, FOV_MAX_DEG).round() as i32
    } else {
        70
    };
    let prefix = tr("options.fov", "FOV");
    match fov {
        70 => format!("{prefix}: {}", tr("options.fov.min", "Normal")),
        110 => format!("{prefix}: {}", tr("options.fov.max", "Quake Pro")),
        v => format!("{prefix}: {v}"),
    }
}

/// Formats the vanilla 1.8.9 `GuiOptions` Difficulty button label (`GuiOptions.java:107-113`):
/// `"Difficulty: Peaceful|Easy|Normal|Hard"`.
pub fn format_difficulty_label(difficulty: u8) -> String {
    let prefix = tr("options.difficulty", "Difficulty");
    let value = match difficulty % 4 {
        0 => tr("options.difficulty.peaceful", "Peaceful"),
        1 => tr("options.difficulty.easy", "Easy"),
        2 => tr("options.difficulty.normal", "Normal"),
        _ => tr("options.difficulty.hard", "Hard"),
    };
    format!("{prefix}: {value}")
}
