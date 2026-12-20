//! Chat Settings (`ScreenChatOptions.java`)

use super::{
    CHAT_HEIGHT_MAX_PX, CHAT_HEIGHT_MIN_PX, CHAT_WIDTH_MAX_PX, CHAT_WIDTH_MIN_PX, DEFAULT_CHAT_HEIGHT_UNFOCUSED,
};
use crate::components::buttons::clamp_unit_ratio;
#[cfg(test)]
use super::{OPTION_BUTTON_WIDTH, slider_ratio_at};
#[cfg(test)]
use crate::{
    components::background::push_scrolled_background,
    components::buttons::{button_text_color, button_uv, on_off_label, push_vanilla_button_bg, push_vanilla_slider},
    components::text::{push_centered_button_label, push_centered_title_screen},
    components::{is_valid_resolution, point_in_rect},
    i18n_bridge::tr,
    screens::{BUTTON_HEIGHT, BUTTON_WIDTH, ScreenDrawBatches, ScreenTexture, mouse_to_gui},
    vanilla_hud::ScaledResolution,
};

/// Vanilla 1.8.9 `EntityPlayer.EnumChatVisibility`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum ChatVisibility {
    #[default]
    Full = 0,
    System = 1,
    Hidden = 2,
}

impl ChatVisibility {
    /// Cycles `Shown -> Commands Only -> Hidden -> Shown`.
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Full => Self::System,
            Self::System => Self::Hidden,
            Self::Hidden => Self::Full,
        }
    }

    /// Exact vanilla 1.8.9 `en_US.lang` label (`options.chat.visibility.*`).
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Full => "Shown",
            Self::System => "Commands Only",
            Self::Hidden => "Hidden",
        }
    }
}

/// Exact 10 vanilla 1.8.9 controls in `ScreenChatOptions.java:7-18`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChatSettingsOption {
    Visibility,
    Color,
    Links,
    Opacity,
    LinksPrompt,
    Scale,
    HeightFocused,
    HeightUnfocused,
    Width,
    ReducedDebugInfo,
}

pub const CHAT_SETTINGS_OPTIONS: [ChatSettingsOption; 10] = [
    ChatSettingsOption::Visibility,
    ChatSettingsOption::Color,
    ChatSettingsOption::Links,
    ChatSettingsOption::Opacity,
    ChatSettingsOption::LinksPrompt,
    ChatSettingsOption::Scale,
    ChatSettingsOption::HeightFocused,
    ChatSettingsOption::HeightUnfocused,
    ChatSettingsOption::Width,
    ChatSettingsOption::ReducedDebugInfo,
];

impl ChatSettingsOption {
    #[inline]
    pub const fn is_slider(self) -> bool {
        matches!(
            self,
            Self::Opacity | Self::Scale | Self::HeightFocused | Self::HeightUnfocused | Self::Width
        )
    }
}

/// Live values displayed and edited by the vanilla 1.8.9 Chat Settings screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChatSettingsValues {
    pub visibility: ChatVisibility,
    pub colors: bool,
    pub web_links: bool,
    /// `0.0..=1.0`, displayed as `10%..=100%` (`GameSettings.java:574`).
    pub opacity: f32,
    pub prompt_on_links: bool,
    /// `0.0..=1.0`, displayed as `OFF` / `1%..=100%`.
    pub scale: f32,
    /// `0.0..=1.0`, displayed as `20px..=180px` (`GuiNewChat.calculateChatboxHeight`).
    pub height_focused: f32,
    /// `0.0..=1.0`, default `0.44366196` (`90px`).
    pub height_unfocused: f32,
    /// `0.0..=1.0`, displayed as `40px..=320px` (`GuiNewChat.calculateChatboxWidth`).
    pub width: f32,
    pub reduced_debug_info: bool,
}

impl Default for ChatSettingsValues {
    fn default() -> Self {
        Self {
            visibility: ChatVisibility::Full,
            colors: true,
            web_links: true,
            opacity: 1.0,
            prompt_on_links: true,
            scale: 1.0,
            height_focused: 1.0,
            height_unfocused: DEFAULT_CHAT_HEIGHT_UNFOCUSED,
            width: 1.0,
            reduced_debug_info: false,
        }
    }
}

/// Interactive action for the chat settings screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChatSettingsAction {
    CycleVisibility(ChatVisibility),
    ToggleColors(bool),
    ToggleWebLinks(bool),
    SetOpacity(f32),
    ToggleLinksPrompt(bool),
    SetScale(f32),
    SetHeightFocused(f32),
    SetHeightUnfocused(f32),
    SetWidth(f32),
    ToggleReducedDebugInfo(bool),
    Done,
}

impl ChatSettingsValues {
    /// Applies a [`ChatSettingsAction`] directly to `self`. Returns `true` when `Done`.
    pub fn apply(&mut self, action: ChatSettingsAction) -> bool {
        match action {
            ChatSettingsAction::CycleVisibility(v) => {
                self.visibility = v;
                false
            }
            ChatSettingsAction::ToggleColors(v) => {
                self.colors = v;
                false
            }
            ChatSettingsAction::ToggleWebLinks(v) => {
                self.web_links = v;
                false
            }
            ChatSettingsAction::SetOpacity(v) => {
                if v.is_finite() {
                    self.opacity = v.clamp(0.0, 1.0);
                }
                false
            }
            ChatSettingsAction::ToggleLinksPrompt(v) => {
                self.prompt_on_links = v;
                false
            }
            ChatSettingsAction::SetScale(v) => {
                if v.is_finite() {
                    self.scale = v.clamp(0.0, 1.0);
                }
                false
            }
            ChatSettingsAction::SetHeightFocused(v) => {
                if v.is_finite() {
                    self.height_focused = v.clamp(0.0, 1.0);
                }
                false
            }
            ChatSettingsAction::SetHeightUnfocused(v) => {
                if v.is_finite() {
                    self.height_unfocused = v.clamp(0.0, 1.0);
                }
                false
            }
            ChatSettingsAction::SetWidth(v) => {
                if v.is_finite() {
                    self.width = v.clamp(0.0, 1.0);
                }
                false
            }
            ChatSettingsAction::ToggleReducedDebugInfo(v) => {
                self.reduced_debug_info = v;
                false
            }
            ChatSettingsAction::Done => true,
        }
    }
}

/// Exact vanilla `GuiNewChat.calculateChatboxWidth(float)` (`40..=320` px).
#[inline]
pub fn calculate_chatbox_width(ratio: f32) -> i32 {
    let r = clamp_unit_ratio(ratio);
    (r * ((CHAT_WIDTH_MAX_PX - CHAT_WIDTH_MIN_PX) as f32) + (CHAT_WIDTH_MIN_PX as f32)).floor()
        as i32
}

/// Exact vanilla `GuiNewChat.calculateChatboxHeight(float)` (`20..=180` px).
#[inline]
pub fn calculate_chatbox_height(ratio: f32) -> i32 {
    let r = clamp_unit_ratio(ratio);
    (r * ((CHAT_HEIGHT_MAX_PX - CHAT_HEIGHT_MIN_PX) as f32) + (CHAT_HEIGHT_MIN_PX as f32)).floor()
        as i32
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a Chat Settings control
/// (`ScreenChatOptions.java:33-50`).
#[cfg(test)]
#[inline]
pub(super) const fn chat_settings_control_rect(
    res: ScaledResolution,
    option: ChatSettingsOption,
) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let base_y = (res.scaled_height as i32) / 6;
    let idx = match option {
        ChatSettingsOption::Visibility => 0,
        ChatSettingsOption::Color => 1,
        ChatSettingsOption::Links => 2,
        ChatSettingsOption::Opacity => 3,
        ChatSettingsOption::LinksPrompt => 4,
        ChatSettingsOption::Scale => 5,
        ChatSettingsOption::HeightFocused => 6,
        ChatSettingsOption::HeightUnfocused => 7,
        ChatSettingsOption::Width => 8,
        ChatSettingsOption::ReducedDebugInfo => 9,
    };
    let x = gui_width / 2 - 155 + (idx % 2) * 160;
    let y = base_y + 24 * (idx / 2);
    (x, y, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Returns `(x, y, width, height)` for the Chat Settings `"Done"` button
/// (`ScreenChatOptions.java:52`: `width / 2 - 100, height / 6 + 120, 200, 20`).
#[cfg(test)]
#[inline]
pub(super) const fn chat_settings_done_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 - BUTTON_WIDTH / 2, gui_height / 6 + 120, BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Formats the exact vanilla 1.8.9 localized display label for a [`ChatSettingsOption`].
#[cfg(test)]
pub(super) fn format_chat_option_label(option: ChatSettingsOption, vals: &ChatSettingsValues) -> String {
    match option {
        ChatSettingsOption::Visibility => {
            let prefix = tr("options.chat.visibility", "Chat");
            let val = match vals.visibility {
                ChatVisibility::Full => tr("options.chat.visibility.full", "Shown"),
                ChatVisibility::System => tr("options.chat.visibility.system", "Commands Only"),
                ChatVisibility::Hidden => tr("options.chat.visibility.hidden", "Hidden"),
            };
            format!("{prefix}: {val}")
        }
        ChatSettingsOption::Color => {
            let prefix = tr("options.chat.color", "Colors");
            on_off_label(&prefix, vals.colors)
        }
        ChatSettingsOption::Links => {
            let prefix = tr("options.chat.links", "Web Links");
            on_off_label(&prefix, vals.web_links)
        }
        ChatSettingsOption::Opacity => {
            let prefix = tr("options.chat.opacity", "Opacity");
            let pct = (clamp_unit_ratio(vals.opacity) * 90.0 + 10.0).round() as i32;
            format!("{prefix}: {pct}%")
        }
        ChatSettingsOption::LinksPrompt => {
            let prefix = tr("options.chat.links.prompt", "Prompt on Links");
            on_off_label(&prefix, vals.prompt_on_links)
        }
        ChatSettingsOption::Scale => {
            let prefix = tr("options.chat.scale", "Scale");
            let chat_scale = clamp_unit_ratio(vals.scale);
            if chat_scale <= 0.0001 {
                format!("{prefix}: {}", tr("options.off", "OFF"))
            } else {
                let pct = (chat_scale * 100.0).round() as i32;
                format!("{prefix}: {pct}%")
            }
        }
        ChatSettingsOption::HeightFocused => {
            let prefix = tr("options.chat.height.focused", "Focused Height");
            format!("{prefix}: {}px", calculate_chatbox_height(vals.height_focused))
        }
        ChatSettingsOption::HeightUnfocused => {
            let prefix = tr("options.chat.height.unfocused", "Unfocused Height");
            format!("{prefix}: {}px", calculate_chatbox_height(vals.height_unfocused))
        }
        ChatSettingsOption::Width => {
            let prefix = tr("options.chat.width", "Width");
            format!("{prefix}: {}px", calculate_chatbox_width(vals.width))
        }
        ChatSettingsOption::ReducedDebugInfo => {
            let prefix = tr("options.reducedDebugInfo", "Reduced Debug Info");
            on_off_label(&prefix, vals.reduced_debug_info)
        }
    }
}

/// Hit-tests the Chat Settings screen at display pixel `(mouse_x_px, mouse_y_px)`.
#[cfg(test)]
pub(super) fn chat_settings_click_at(
    res: ScaledResolution,
    vals: &ChatSettingsValues,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<ChatSettingsAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let slider_gui_x = mouse_x_px / (res.scale_factor as f32);

    for opt in CHAT_SETTINGS_OPTIONS {
        let (bx, by, bw, bh) = chat_settings_control_rect(res, opt);
        if !point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            continue;
        }
        return Some(match opt {
            ChatSettingsOption::Visibility => {
                ChatSettingsAction::CycleVisibility(vals.visibility.next())
            }
            ChatSettingsOption::Color => ChatSettingsAction::ToggleColors(!vals.colors),
            ChatSettingsOption::Links => ChatSettingsAction::ToggleWebLinks(!vals.web_links),
            ChatSettingsOption::Opacity => {
                ChatSettingsAction::SetOpacity(slider_ratio_at(slider_gui_x, bx, bw))
            }
            ChatSettingsOption::LinksPrompt => {
                ChatSettingsAction::ToggleLinksPrompt(!vals.prompt_on_links)
            }
            ChatSettingsOption::Scale => {
                ChatSettingsAction::SetScale(slider_ratio_at(slider_gui_x, bx, bw))
            }
            ChatSettingsOption::HeightFocused => {
                ChatSettingsAction::SetHeightFocused(slider_ratio_at(slider_gui_x, bx, bw))
            }
            ChatSettingsOption::HeightUnfocused => {
                ChatSettingsAction::SetHeightUnfocused(slider_ratio_at(slider_gui_x, bx, bw))
            }
            ChatSettingsOption::Width => {
                ChatSettingsAction::SetWidth(slider_ratio_at(slider_gui_x, bx, bw))
            }
            ChatSettingsOption::ReducedDebugInfo => {
                ChatSettingsAction::ToggleReducedDebugInfo(!vals.reduced_debug_info)
            }
        });
    }

    let (dx, dy, dw, dh) = chat_settings_done_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, dx, dy, dw, dh) {
        return Some(ChatSettingsAction::Done);
    }

    None
}

/// Builds 1-to-1 vanilla 1.8.9 `ScreenChatOptions` draw batches.
#[cfg(test)]
pub(super) fn build_chat_settings_screen(
    res: ScaledResolution,
    vals: &ChatSettingsValues,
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

    // 2. All 10 chat option widgets + `"Done"` button in `widgets.png`
    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    for opt in CHAT_SETTINGS_OPTIONS {
        let (bx, by, bw, bh) = chat_settings_control_rect(res, opt);
        if opt.is_slider() {
            let ratio = match opt {
                ChatSettingsOption::Opacity => clamp_unit_ratio(vals.opacity),
                ChatSettingsOption::Scale => clamp_unit_ratio(vals.scale),
                ChatSettingsOption::HeightFocused => clamp_unit_ratio(vals.height_focused),
                ChatSettingsOption::HeightUnfocused => clamp_unit_ratio(vals.height_unfocused),
                ChatSettingsOption::Width => clamp_unit_ratio(vals.width),
                _ => 0.0,
            };
            push_vanilla_slider(widgets, bx, by, bw, bh, ratio, gui_scale);
        } else {
            let hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, bx, by, bw, bh));
            push_vanilla_button_bg(
                widgets,
                bx,
                by,
                bw,
                bh,
                button_uv(true, hovered),
                gui_scale,
            );
        }
    }

    let (dx, dy, dw, dh) = chat_settings_done_button_rect(res);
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

    // 3. Title `"Chat Settings..."` at `y = 20` (`ScreenChatOptions.java:73`) + labels
    let title = tr("options.chat.title", "Chat Settings...");
    push_centered_title_screen(&mut out, gui_width, 20, &title, gui_scale);

    for opt in CHAT_SETTINGS_OPTIONS {
        let (bx, by, bw, bh) = chat_settings_control_rect(res, opt);
        let hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, bx, by, bw, bh));
        let label = format_chat_option_label(opt, vals);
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
