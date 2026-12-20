//! Confirmation Dialog (`GuiYesNo.java`)

use super::{FONT_LINE_HEIGHT, OPTION_BUTTON_WIDTH, VANILLA_189_PACK_FORMAT, WHITE};
use crate::components::{is_valid_resolution, point_in_rect, push_scaled_gradient_rect};
use crate::components::background::push_options_bg_tiled_region;
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::components::text::{push_centered_button_label, push_centered_text, wrap_text_to_width};
use crate::i18n_bridge::tr;
use crate::screens::{
    BUTTON_HEIGHT, SCREEN_BACKDROP_BOTTOM_COLOR, SCREEN_BACKDROP_COLOR, ScreenDrawBatches, ScreenTexture,
    mouse_to_gui,
};
use crate::vanilla_hud::ScaledResolution;

/// Interactive choice returned by [`yes_no_click_at`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum YesNoAction {
    /// Confirm button (`id = 0`, left button at `sw/2 - 155, sh/6 + 96`).
    Yes,
    /// Cancel button (`id = 1`, right button at `sw/2 + 5, sh/6 + 96`).
    No,
}

const YES_NO_ACTIONS: [YesNoAction; 2] = [YesNoAction::Yes, YesNoAction::No];

impl YesNoAction {
    /// Exact vanilla 1.8.9 `GuiYesNo` button ID (`GuiYesNo.java:37-38`).
    #[inline]
    pub const fn button_id(self) -> i32 {
        match self {
            Self::Yes => 0,
            Self::No => 1,
        }
    }
}

/// Interactive state for the vanilla 1.8.9 `GuiYesNo` confirmation dialog.
///
/// Used across vanilla 1.8.9 for Delete World confirmation, Chat URL confirmation,
/// Server Resource Pack prompt, and Incompatible Resource Pack confirmation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YesNoDialogState {
    /// Primary prompt line centered at `y = 70` (`GuiYesNo.messageLine1`).
    pub message_line1: String,
    /// Secondary detail text wrapped to `sw - 50` starting at `y = 90` (`GuiYesNo.messageLine2`).
    pub message_line2: String,
    /// Confirm button text (vanilla default `"Yes"`).
    pub confirm_text: String,
    /// Cancel button text (vanilla default `"No"`).
    pub cancel_text: String,
    /// Remaining game ticks (`20 TPS`) during which both buttons remain disabled
    /// (`GuiYesNo.ticksUntilEnable` via `setButtonDelay` / `updateScreen`).
    pub disable_ticks_remaining: u32,
    /// When `true`, renders the translucent in-world dark gradient (`drawWorldBackground`);
    /// when `false` (default), renders tiled `options_background.png` (`drawBackground(0)`).
    pub in_world: bool,
}

impl Default for YesNoDialogState {
    fn default() -> Self {
        Self::new("", "")
    }
}

impl YesNoDialogState {
    /// Creates a standard `"Yes"` / `"No"` `GuiYesNo` dialog (`GuiYesNo.java:17-24`).
    pub fn new(message_line1: impl Into<String>, message_line2: impl Into<String>) -> Self {
        Self {
            message_line1: message_line1.into(),
            message_line2: message_line2.into(),
            confirm_text: tr("gui.yes", "Yes").into_owned(),
            cancel_text: tr("gui.no", "No").into_owned(),
            disable_ticks_remaining: 0,
            in_world: false,
        }
    }

    /// Creates a `GuiYesNo` dialog with custom confirm and cancel button labels (`GuiYesNo.java:26-33`).
    pub fn with_labels(
        message_line1: impl Into<String>,
        message_line2: impl Into<String>,
        confirm_text: impl Into<String>,
        cancel_text: impl Into<String>,
    ) -> Self {
        Self {
            message_line1: message_line1.into(),
            message_line2: message_line2.into(),
            confirm_text: confirm_text.into(),
            cancel_text: cancel_text.into(),
            disable_ticks_remaining: 0,
            in_world: false,
        }
    }

    /// Builder helper setting an initial button-enable tick delay (`GuiYesNo.setButtonDelay`).
    #[inline]
    pub fn with_delay(mut self, ticks: u32) -> Self {
        self.disable_ticks_remaining = ticks;
        self
    }

    /// Builder helper setting whether this dialog overlays an active world (`GuiScreen.drawDefaultBackground`).
    #[inline]
    pub fn with_in_world(mut self, in_world: bool) -> Self {
        self.in_world = in_world;
        self
    }

    /// Sets the tick delay before buttons become clickable (`GuiYesNo.setButtonDelay`).
    #[inline]
    pub fn set_button_delay(&mut self, ticks: u32) {
        self.disable_ticks_remaining = ticks;
    }

    /// Advances the dialog by one 20-TPS client tick (`GuiYesNo.updateScreen`).
    #[inline]
    pub fn tick(&mut self) {
        self.disable_ticks_remaining = self.disable_ticks_remaining.saturating_sub(1);
    }

    /// Returns `true` when both buttons are enabled (`disable_ticks_remaining == 0`).
    #[inline]
    pub const fn buttons_enabled(&self) -> bool {
        self.disable_ticks_remaining == 0
    }

    /// Exact vanilla 1.8.9 Delete World confirmation dialog (`GuiSelectWorld.java:162-167`).
    pub fn delete_world(world_name: &str) -> Self {
        let q = tr(
            "selectWorld.deleteQuestion",
            "Are you sure you want to delete this world?",
        );
        let warn_suffix = tr(
            "selectWorld.deleteWarning",
            "will be lost forever! (A long time!)",
        );
        Self::with_labels(
            q,
            format!("'{world_name}' {warn_suffix}"),
            tr("selectWorld.deleteButton", "Delete"),
            tr("gui.cancel", "Cancel"),
        )
    }

    /// Exact vanilla 1.8.9 Chat URL confirmation dialog (`GuiConfirmOpenLink`).
    pub fn open_chat_url(url: &str) -> Self {
        Self::new(
            tr(
                "chat.link.confirm",
                "Are you sure you want to open the following website?",
            ),
            url,
        )
        .with_in_world(true)
    }

    /// Exact vanilla 1.8.9 Server Resource Pack confirmation prompt (`NetHandlerPlayClient.java`).
    pub fn server_resource_pack() -> Self {
        Self::new(
            tr(
                "multiplayer.texturePrompt.line1",
                "Do you want to download and install the automagical resource pack?",
            ),
            tr(
                "multiplayer.texturePrompt.line2",
                "This server recommends the use of a custom resource pack. Would you like to install it automagically?",
            ),
        )
        .with_in_world(true)
    }

    /// Exact vanilla 1.8.9 Incompatible Resource Pack confirmation dialog
    /// (`ResourcePackListEntry.java:139-152`).
    pub fn incompatible_resource_pack(pack_format: i32) -> Self {
        let line2 = if pack_format > VANILLA_189_PACK_FORMAT {
            tr(
                "resourcePack.incompatible.confirm.new",
                "This resource pack was made for a newer version of Minecraft and may no longer work correctly.",
            )
        } else {
            tr(
                "resourcePack.incompatible.confirm.old",
                "This resource pack was made for an older version of Minecraft and may no longer work correctly.",
            )
        };
        Self::new(
            tr(
                "resourcePack.incompatible.confirm.title",
                "Are you sure you want to load this resource pack?",
            ),
            line2,
        )
    }
}

/// Returns `(x, y, width, height)` in scaled GUI pixels for a `GuiYesNo` button.
///
/// Exact `GuiYesNo.java:37-38`:
/// - `Yes` (`id = 0`): `(sw / 2 - 155, sh / 6 + 96, 150, 20)`
/// - `No` (`id = 1`): `(sw / 2 + 5, sh / 6 + 96, 150, 20)`
#[inline]
pub const fn yes_no_button_rect(
    res: ScaledResolution,
    action: YesNoAction,
) -> (i32, i32, i32, i32) {
    let gui_center_x = (res.scaled_width as i32) / 2;
    let y = (res.scaled_height as i32) / 6 + 96;
    match action {
        YesNoAction::Yes => (gui_center_x - 155, y, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT),
        YesNoAction::No => (gui_center_x - 155 + 160, y, OPTION_BUTTON_WIDTH, BUTTON_HEIGHT),
    }
}

/// Pure geometric hit-test of the `GuiYesNo` buttons (ignores `disable_ticks_remaining`).
pub fn yes_no_button_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<YesNoAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for action in YES_NO_ACTIONS {
        let (bx, by, bw, bh) = yes_no_button_rect(res, action);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(action);
        }
    }
    None
}

/// Hit-tests `GuiYesNo` at physical pixel `(mouse_x_px, mouse_y_px)`, respecting
/// `state.disable_ticks_remaining` (`None` while buttons are delayed/disabled).
pub fn yes_no_click_at(
    res: ScaledResolution,
    state: &YesNoDialogState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<YesNoAction> {
    if !state.buttons_enabled() {
        return None;
    }
    yes_no_button_at(res, mouse_x_px, mouse_y_px)
}

/// Wraps `message_line2` to vanilla `GuiYesNo.java:40` width (`max(sw - 50, 50)`).
pub fn yes_no_wrapped_line2(res: ScaledResolution, message_line2: &str) -> Vec<String> {
    let max_w = ((res.scaled_width as i32) - 50).max(50);
    wrap_text_to_width(message_line2, max_w)
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiYesNo` draw batches.
pub fn build_yes_no_screen(
    res: ScaledResolution,
    state: &YesNoDialogState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_yes_no_screen_into(&mut out, res, state, mouse_x_px, mouse_y_px);
    out
}

/// Appends 1-to-1 vanilla 1.8.9 `GuiYesNo` draw batches into `out`.
pub fn build_yes_no_screen_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    state: &YesNoDialogState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) {
    if !is_valid_resolution(res) {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let enabled = state.buttons_enabled();
    let hovered_action = yes_no_button_at(res, mouse_x_px, mouse_y_px);

    // 1. Default background (`GuiScreen.drawDefaultBackground`)
    if state.in_world {
        push_scaled_gradient_rect(
            out.batch_mut(ScreenTexture::Solid),
            0,
            0,
            gui_width,
            gui_height,
            SCREEN_BACKDROP_COLOR,
            SCREEN_BACKDROP_BOTTOM_COLOR,
            gui_scale,
        );
    } else {
        push_options_bg_tiled_region(
            out.batch_mut(ScreenTexture::OptionsBackground),
            0,
            0,
            gui_width,
            gui_height,
            gui_scale,
            false,
        );
    }

    // 2. Confirm & Cancel buttons (`widgets.png`, `GuiYesNo.java:37-38`)
    {
        let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
        for action in YES_NO_ACTIONS {
            let (bx, by, bw, bh) = yes_no_button_rect(res, action);
            let hovered = enabled && hovered_action == Some(action);
            push_vanilla_button_bg(widgets, bx, by, bw, bh, button_uv(enabled, hovered), gui_scale);
        }
    }

    // 3. Prompt line 1 (`y = 70`), wrapped line 2 (`y = 90 + 9 * i`), and button labels
    //    (`GuiYesNo.java:51-59`)
    {
        push_centered_text(out, gui_width / 2, 70, &state.message_line1, WHITE, gui_scale);

        let wrapped = yes_no_wrapped_line2(res, &state.message_line2);
        let mut line_y = 90;
        for line in &wrapped {
            push_centered_text(out, gui_width / 2, line_y, line, WHITE, gui_scale);
            line_y += FONT_LINE_HEIGHT;
        }

        let confirm_label = if state.confirm_text.is_empty() {
            "Yes"
        } else {
            state.confirm_text.as_str()
        };
        let cancel_label = if state.cancel_text.is_empty() {
            "No"
        } else {
            state.cancel_text.as_str()
        };

        for action in YES_NO_ACTIONS {
            let (bx, by, bw, bh) = yes_no_button_rect(res, action);
            let hovered = enabled && hovered_action == Some(action);
            let label = match action {
                YesNoAction::Yes => confirm_label,
                YesNoAction::No => cancel_label,
            };
            push_centered_button_label(
                out,
                bx,
                by,
                bw,
                bh,
                label,
                button_text_color(enabled, hovered),
                gui_scale,
            );
        }
    }

    out.prune_empty();
}
