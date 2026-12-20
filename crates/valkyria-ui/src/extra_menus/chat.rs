//! ScreenChatOptions

use super::{
    CHAT_HEIGHT_MAX_PX, CHAT_HEIGHT_MIN_PX, CHAT_WIDTH_MAX_PX, CHAT_WIDTH_MIN_PX, DEFAULT_CHAT_UNFOCUSED_HEIGHT,
    OPTION_BUTTON_WIDTH,
};
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::background::push_scrolled_background;
use crate::components::buttons::{
    button_text_color, button_uv, clamp_unit_ratio, on_off_label, push_vanilla_button_bg, push_vanilla_slider,
    slider_ratio_at,
};
use crate::components::text::{push_centered_button_label, push_centered_title_screen};
use crate::i18n_bridge::tr;
use crate::screens::{BUTTON_HEIGHT, BUTTON_WIDTH, ScreenDrawBatches, ScreenTexture, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;

pub use crate::settings_screens::ChatVisibility;

/// All 10 vanilla 1.8.9 `ScreenChatOptions` controls in exact grid order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChatOptionControl {
    Visibility,
    Colors,
    WebLinks,
    Opacity,
    PromptLinks,
    Scale,
    FocusedHeight,
    UnfocusedHeight,
    Width,
    ReducedDebugInfo,
}

pub const CHAT_OPTION_CONTROLS: [ChatOptionControl; 10] = [
    ChatOptionControl::Visibility,
    ChatOptionControl::Colors,
    ChatOptionControl::WebLinks,
    ChatOptionControl::Opacity,
    ChatOptionControl::PromptLinks,
    ChatOptionControl::Scale,
    ChatOptionControl::FocusedHeight,
    ChatOptionControl::UnfocusedHeight,
    ChatOptionControl::Width,
    ChatOptionControl::ReducedDebugInfo,
];

impl ChatOptionControl {
    /// Returns `true` if this control renders as a `GuiOptionSlider`.
    #[inline]
    pub const fn is_slider(self) -> bool {
        matches!(
            self,
            Self::Opacity
                | Self::Scale
                | Self::FocusedHeight
                | Self::UnfocusedHeight
                | Self::Width
        )
    }
}

/// Vanilla 1.8.9 `ScreenChatOptions` state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChatOptionsState {
    pub visibility: ChatVisibility,
    pub colors: bool,
    pub web_links: bool,
    /// `0.0..=1.0`, rendered as `10%..=100%`.
    pub opacity: f32,
    pub prompt_links: bool,
    /// `0.0..=1.0`, rendered as `OFF` / `1%..=100%`.
    pub scale: f32,
    /// `0.0..=1.0`, rendered as `20px..=180px` (default `0.44366196` = `90px`).
    pub unfocused_height: f32,
    /// `0.0..=1.0`, rendered as `20px..=180px` (default `1.0` = `180px`).
    pub focused_height: f32,
    /// `0.0..=1.0`, rendered as `40px..=320px` (default `1.0` = `320px`).
    pub width: f32,
    pub reduced_debug_info: bool,
}

impl Default for ChatOptionsState {
    fn default() -> Self {
        Self {
            visibility: ChatVisibility::Full,
            colors: true,
            web_links: true,
            opacity: 1.0,
            prompt_links: true,
            scale: 1.0,
            unfocused_height: DEFAULT_CHAT_UNFOCUSED_HEIGHT,
            focused_height: 1.0,
            width: 1.0,
            reduced_debug_info: false,
        }
    }
}

/// Interactive action emitted by [`chat_options_click_at`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChatOptionsAction {
    CycleVisibility(ChatVisibility),
    ToggleColors(bool),
    ToggleWebLinks(bool),
    SetOpacity(f32),
    TogglePromptLinks(bool),
    SetScale(f32),
    SetFocusedHeight(f32),
    SetUnfocusedHeight(f32),
    SetWidth(f32),
    ToggleReducedDebugInfo(bool),
    Done,
}

impl ChatOptionsState {
    /// Applies a [`ChatOptionsAction`] to `self`. Returns `true` on `Done`.
    pub fn apply(&mut self, action: ChatOptionsAction) -> bool {
        match action {
            ChatOptionsAction::CycleVisibility(v) => {
                self.visibility = v;
                false
            }
            ChatOptionsAction::ToggleColors(v) => {
                self.colors = v;
                false
            }
            ChatOptionsAction::ToggleWebLinks(v) => {
                self.web_links = v;
                false
            }
            ChatOptionsAction::SetOpacity(v) => {
                if v.is_finite() {
                    self.opacity = v.clamp(0.0, 1.0);
                }
                false
            }
            ChatOptionsAction::TogglePromptLinks(v) => {
                self.prompt_links = v;
                false
            }
            ChatOptionsAction::SetScale(v) => {
                if v.is_finite() {
                    self.scale = v.clamp(0.0, 1.0);
                }
                false
            }
            ChatOptionsAction::SetFocusedHeight(v) => {
                if v.is_finite() {
                    self.focused_height = v.clamp(0.0, 1.0);
                }
                false
            }
            ChatOptionsAction::SetUnfocusedHeight(v) => {
                if v.is_finite() {
                    self.unfocused_height = v.clamp(0.0, 1.0);
                }
                false
            }
            ChatOptionsAction::SetWidth(v) => {
                if v.is_finite() {
                    self.width = v.clamp(0.0, 1.0);
                }
                false
            }
            ChatOptionsAction::ToggleReducedDebugInfo(v) => {
                self.reduced_debug_info = v;
                false
            }
            ChatOptionsAction::Done => true,
        }
    }

    /// Exact vanilla `GuiNewChat.calculateChatboxWidth` (`40..=320` px).
    #[inline]
    pub fn width_px(&self) -> i32 {
        chatbox_width_px(self.width)
    }

    /// Exact vanilla `GuiNewChat.calculateChatboxHeight` for focused height (`20..=180` px).
    #[inline]
    pub fn focused_height_px(&self) -> i32 {
        chatbox_height_px(self.focused_height)
    }

    /// Exact vanilla `GuiNewChat.calculateChatboxHeight` for unfocused height (`20..=180` px).
    #[inline]
    pub fn unfocused_height_px(&self) -> i32 {
        chatbox_height_px(self.unfocused_height)
    }
}

/// Converts normalized `0.0..=1.0` chat width ratio into vanilla `40..=320` scaled pixels.
#[inline]
pub fn chatbox_width_px(ratio: f32) -> i32 {
    let r = clamp_unit_ratio(ratio);
    (r * ((CHAT_WIDTH_MAX_PX - CHAT_WIDTH_MIN_PX) as f32) + (CHAT_WIDTH_MIN_PX as f32)).floor()
        as i32
}

/// Converts normalized `0.0..=1.0` chat height ratio into vanilla `20..=180` scaled pixels.
#[inline]
pub fn chatbox_height_px(ratio: f32) -> i32 {
    let r = clamp_unit_ratio(ratio);
    (r * ((CHAT_HEIGHT_MAX_PX - CHAT_HEIGHT_MIN_PX) as f32) + (CHAT_HEIGHT_MIN_PX as f32)).floor()
        as i32
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a `ScreenChatOptions` control.
#[inline]
pub const fn chat_option_rect(
    res: ScaledResolution,
    control: ChatOptionControl,
) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let base_y = (res.scaled_height as i32) / 6;
    let idx = match control {
        ChatOptionControl::Visibility => 0,
        ChatOptionControl::Colors => 1,
        ChatOptionControl::WebLinks => 2,
        ChatOptionControl::Opacity => 3,
        ChatOptionControl::PromptLinks => 4,
        ChatOptionControl::Scale => 5,
        ChatOptionControl::FocusedHeight => 6,
        ChatOptionControl::UnfocusedHeight => 7,
        ChatOptionControl::Width => 8,
        ChatOptionControl::ReducedDebugInfo => 9,
    };
    let x = gui_width / 2 - 155 + (idx % 2) * 160;
    let y = base_y + 24 * (idx / 2);
    (x, y, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Returns `(x, y, width, height)` for the `ScreenChatOptions` `"Done"` button.
#[inline]
pub const fn chat_options_done_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    (gui_width / 2 - BUTTON_WIDTH / 2, gui_height / 6 + 120, BUTTON_WIDTH, BUTTON_HEIGHT)
}

/// Formats the exact vanilla 1.8.9 localized label for a [`ChatOptionControl`].
pub fn format_chat_option_text(control: ChatOptionControl, state: &ChatOptionsState) -> String {
    match control {
        ChatOptionControl::Visibility => {
            let prefix = tr("options.chat.visibility", "Chat");
            let val = match state.visibility {
                ChatVisibility::Full => tr("options.chat.visibility.full", "Shown"),
                ChatVisibility::System => tr("options.chat.visibility.system", "Commands Only"),
                ChatVisibility::Hidden => tr("options.chat.visibility.hidden", "Hidden"),
            };
            format!("{prefix}: {val}")
        }
        ChatOptionControl::Colors => {
            let prefix = tr("options.chat.color", "Colors");
            on_off_label(&prefix, state.colors)
        }
        ChatOptionControl::WebLinks => {
            let prefix = tr("options.chat.links", "Web Links");
            on_off_label(&prefix, state.web_links)
        }
        ChatOptionControl::Opacity => {
            let prefix = tr("options.chat.opacity", "Opacity");
            let pct = (clamp_unit_ratio(state.opacity) * 90.0 + 10.0).round() as i32;
            format!("{prefix}: {pct}%")
        }
        ChatOptionControl::PromptLinks => {
            let prefix = tr("options.chat.links.prompt", "Prompt on Links");
            on_off_label(&prefix, state.prompt_links)
        }
        ChatOptionControl::Scale => {
            let prefix = tr("options.chat.scale", "Scale");
            let chat_scale = clamp_unit_ratio(state.scale);
            if chat_scale <= 0.0001 {
                format!("{prefix}: {}", tr("options.off", "OFF"))
            } else {
                let pct = (chat_scale * 100.0).round() as i32;
                format!("{prefix}: {pct}%")
            }
        }
        ChatOptionControl::FocusedHeight => {
            let prefix = tr("options.chat.height.focused", "Focused Height");
            format!("{prefix}: {}px", state.focused_height_px())
        }
        ChatOptionControl::UnfocusedHeight => {
            let prefix = tr("options.chat.height.unfocused", "Unfocused Height");
            format!("{prefix}: {}px", state.unfocused_height_px())
        }
        ChatOptionControl::Width => {
            let prefix = tr("options.chat.width", "Width");
            format!("{prefix}: {}px", state.width_px())
        }
        ChatOptionControl::ReducedDebugInfo => {
            let prefix = tr("options.reducedDebugInfo", "Reduced Debug Info");
            on_off_label(&prefix, state.reduced_debug_info)
        }
    }
}

/// Hit-tests `ScreenChatOptions` at physical display pixel `(mouse_x_px, mouse_y_px)`.
pub fn chat_options_click_at(
    res: ScaledResolution,
    state: &ChatOptionsState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<ChatOptionsAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let slider_gui_x = mouse_x_px / (res.scale_factor as f32);

    for control in CHAT_OPTION_CONTROLS {
        let (bx, by, bw, bh) = chat_option_rect(res, control);
        if !point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            continue;
        }
        return Some(match control {
            ChatOptionControl::Visibility => {
                ChatOptionsAction::CycleVisibility(state.visibility.next())
            }
            ChatOptionControl::Colors => ChatOptionsAction::ToggleColors(!state.colors),
            ChatOptionControl::WebLinks => ChatOptionsAction::ToggleWebLinks(!state.web_links),
            ChatOptionControl::Opacity => {
                ChatOptionsAction::SetOpacity(slider_ratio_at(slider_gui_x, bx, bw))
            }
            ChatOptionControl::PromptLinks => {
                ChatOptionsAction::TogglePromptLinks(!state.prompt_links)
            }
            ChatOptionControl::Scale => {
                ChatOptionsAction::SetScale(slider_ratio_at(slider_gui_x, bx, bw))
            }
            ChatOptionControl::FocusedHeight => {
                ChatOptionsAction::SetFocusedHeight(slider_ratio_at(slider_gui_x, bx, bw))
            }
            ChatOptionControl::UnfocusedHeight => {
                ChatOptionsAction::SetUnfocusedHeight(slider_ratio_at(slider_gui_x, bx, bw))
            }
            ChatOptionControl::Width => {
                ChatOptionsAction::SetWidth(slider_ratio_at(slider_gui_x, bx, bw))
            }
            ChatOptionControl::ReducedDebugInfo => {
                ChatOptionsAction::ToggleReducedDebugInfo(!state.reduced_debug_info)
            }
        });
    }

    let (dx, dy, dw, dh) = chat_options_done_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, dx, dy, dw, dh) {
        return Some(ChatOptionsAction::Done);
    }

    None
}

/// Builds 1-to-1 vanilla 1.8.9 `ScreenChatOptions` draw batches.
pub fn build_chat_options_screen(
    res: ScaledResolution,
    state: &ChatOptionsState,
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

    let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
    for control in CHAT_OPTION_CONTROLS {
        let (bx, by, bw, bh) = chat_option_rect(res, control);
        if control.is_slider() {
            let ratio = match control {
                ChatOptionControl::Opacity => clamp_unit_ratio(state.opacity),
                ChatOptionControl::Scale => clamp_unit_ratio(state.scale),
                ChatOptionControl::FocusedHeight => clamp_unit_ratio(state.focused_height),
                ChatOptionControl::UnfocusedHeight => clamp_unit_ratio(state.unfocused_height),
                ChatOptionControl::Width => clamp_unit_ratio(state.width),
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

    let (dx, dy, dw, dh) = chat_options_done_rect(res);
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

    let title = tr("options.chat.title", "Chat Settings...");
    push_centered_title_screen(&mut out, gui_width, 20, &title, gui_scale);

    for control in CHAT_OPTION_CONTROLS {
        let (bx, by, bw, bh) = chat_option_rect(res, control);
        let hovered = mouse_gui.is_some_and(|(mx, my)| point_in_rect(mx, my, bx, by, bw, bh));
        let label = format_chat_option_text(control, state);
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
