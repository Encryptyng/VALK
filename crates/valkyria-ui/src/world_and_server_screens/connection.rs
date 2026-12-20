//! Connecting Screen (`GuiConnecting.java`)

use super::{DISCONNECT_TITLE_GRAY_COLOR, FONT_LINE_HEIGHT, WHITE, wrap_text_to_width};
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::background::push_options_bg_tiled_region;
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::components::text::{push_centered_button_label, push_centered_text};
use crate::i18n_bridge::tr;
use crate::screens::{BUTTON_HEIGHT, BUTTON_WIDTH, ScreenDrawBatches, ScreenTexture, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;

/// Connection stage displayed on the vanilla 1.8.9 `GuiConnecting` screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ConnectingPhase {
    /// TCP socket lookup / handshake (`connect.connecting`).
    #[default]
    Connecting,
    /// Login handshake & encryption / authentication (`connect.authorizing`).
    LoggingIn,
}

impl ConnectingPhase {
    /// Exact vanilla 1.8.9 status string (`GuiConnecting.java:137-139`).
    #[inline]
    pub const fn status_text(self) -> &'static str {
        match self {
            Self::Connecting => "Connecting to the server...",
            Self::LoggingIn => "Logging in...",
        }
    }
}

/// State rendered by the vanilla 1.8.9 `GuiConnecting` screen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConnectingState {
    pub phase: ConnectingPhase,
    /// Optional status override (e.g. `"Encrypting..."`); falls back to `phase.status_text()`.
    pub custom_status: Option<String>,
}

impl ConnectingState {
    #[inline]
    pub fn new(phase: ConnectingPhase) -> Self {
        Self {
            phase,
            custom_status: None,
        }
    }

    #[inline]
    pub fn display_status(&self) -> &str {
        self.custom_status
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.phase.status_text())
    }
}

/// Interactive action on `GuiConnecting`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnectingAction {
    Cancel,
}

/// Returns `(x, y, width, height)` for the `GuiConnecting` `"Cancel"` button
/// (`GuiConnecting.java:118`: `(sw / 2 - 100, sh / 4 + 120 + 12, 200, 20)`).
#[inline]
pub const fn connecting_cancel_button_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    (
        (res.scaled_width as i32) / 2 - 100,
        (res.scaled_height as i32) / 4 + 120 + 12,
        BUTTON_WIDTH,
        BUTTON_HEIGHT,
    )
}

/// Hit-tests the `GuiConnecting` `"Cancel"` button at physical pixel `(mouse_x_px, mouse_y_px)`.
pub fn connecting_action_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<ConnectingAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (bx, by, bw, bh) = connecting_cancel_button_rect(res);
    if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
        Some(ConnectingAction::Cancel)
    } else {
        None
    }
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiConnecting` draw batches.
pub fn build_connecting_screen(
    res: ScaledResolution,
    state: &ConnectingState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_connecting_screen_into(&mut out, res, state, mouse_x_px, mouse_y_px);
    out
}

/// Appends 1-to-1 vanilla 1.8.9 `GuiConnecting` draw batches into `out`.
pub fn build_connecting_screen_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    state: &ConnectingState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) {
    if !is_valid_resolution(res) {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;
    let hovered = connecting_action_at(res, mouse_x_px, mouse_y_px).is_some();
    let (bx, by, bw, bh) = connecting_cancel_button_rect(res);

    // 1. Real tiled `options_background.png` backdrop
    push_options_bg_tiled_region(
        out.batch_mut(ScreenTexture::OptionsBackground),
        0,
        0,
        gui_width,
        gui_height,
        gui_scale,
        false,
    );

    // 2. `"Cancel"` button (`widgets.png`)
    push_vanilla_button_bg(
        out.batch_mut(ScreenTexture::GuiWidgets),
        bx,
        by,
        bw,
        bh,
        button_uv(true, hovered),
        gui_scale,
    );

    // 3. Centered status text at `(sw/2, sh/2 - 50)` + `"Cancel"` label (`GuiConnecting.java:136-140`)
    let status = if state.custom_status.as_deref().is_some_and(|status| !status.is_empty()) {
        std::borrow::Cow::Borrowed(state.display_status())
    } else {
        match state.phase {
            ConnectingPhase::Connecting => tr("connect.connecting", "Connecting to the server..."),
            ConnectingPhase::LoggingIn => tr("connect.authorizing", "Logging in..."),
        }
    };
    let cancel_label = tr("gui.cancel", "Cancel");
    push_centered_text(out, gui_width / 2, gui_height / 2 - 50, &status, WHITE, gui_scale);
    push_centered_button_label(
        out,
        bx,
        by,
        bw,
        bh,
        &cancel_label,
        button_text_color(true, hovered),
        gui_scale,
    );

    out.prune_empty();
}

// ============================================================================
// 4B. Downloading Terrain Screen (`GuiDownloadTerrain.java`)
// ============================================================================

/// State rendered by the vanilla 1.8.9 `GuiDownloadTerrain` screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadingTerrainState {
    /// Status string (vanilla default: `"Downloading terrain"`).
    pub message: String,
}

impl Default for DownloadingTerrainState {
    fn default() -> Self {
        Self {
            message: "Downloading terrain".to_string(),
        }
    }
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiDownloadTerrain` draw batches.
pub fn build_downloading_terrain_screen(
    res: ScaledResolution,
    state: &DownloadingTerrainState,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_downloading_terrain_screen_into(&mut out, res, state);
    out
}

/// Appends 1-to-1 vanilla 1.8.9 `GuiDownloadTerrain` draw batches into `out`.
pub fn build_downloading_terrain_screen_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    state: &DownloadingTerrainState,
) {
    if !is_valid_resolution(res) {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    // 1. Real tiled `options_background.png` backdrop (`GuiDownloadTerrain.java:34`)
    push_options_bg_tiled_region(
        out.batch_mut(ScreenTexture::OptionsBackground),
        0,
        0,
        gui_width,
        gui_height,
        gui_scale,
        false,
    );

    // 2. Centered `"Downloading terrain"` at `(sw/2, sh/2 - 50)` (`GuiDownloadTerrain.java:35`)
    let msg = if state.message.is_empty() || state.message == "Downloading terrain" {
        tr("multiplayer.downloadingTerrain", "Downloading terrain")
    } else {
        std::borrow::Cow::Borrowed(state.message.as_str())
    };
    push_centered_text(out, gui_width / 2, gui_height / 2 - 50, &msg, WHITE, gui_scale);

    out.prune_empty();
}

// ============================================================================
// 4C. Disconnected Screen (`GuiDisconnected.java`)
// ============================================================================

/// State rendered by the vanilla 1.8.9 `GuiDisconnected` screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisconnectedState {
    /// Header title in `#AAAAAA` (vanilla default: `"Connection Lost"`, or `"Failed to connect to the server"`).
    pub title: String,
    /// Full kick / disconnect message (wrapped to `sw - 50`, supports Minecraft `§` codes & `\n`).
    pub reason: String,
    /// Bottom button label (vanilla default: `"Back to server list"`).
    pub button_label: String,
}

impl Default for DisconnectedState {
    fn default() -> Self {
        Self::connection_lost("")
    }
}

impl DisconnectedState {
    /// Creates a `"Connection Lost"` screen with the given kick reason.
    pub fn connection_lost(reason: impl Into<String>) -> Self {
        Self {
            title: "Connection Lost".to_string(),
            reason: reason.into(),
            button_label: "Back to server list".to_string(),
        }
    }

    /// Creates a `"Failed to connect to the server"` screen with the given error reason.
    pub fn connect_failed(reason: impl Into<String>) -> Self {
        Self {
            title: "Failed to connect to the server".to_string(),
            reason: reason.into(),
            button_label: "Back to server list".to_string(),
        }
    }
}

/// Interactive action on `GuiDisconnected`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DisconnectedAction {
    BackToServerList,
}

/// Wraps `reason` to vanilla `GuiDisconnected.java:27` line width (`max(sw - 50, 50)`).
pub fn disconnected_wrapped_lines(res: ScaledResolution, reason: &str) -> Vec<String> {
    let max_w = ((res.scaled_width as i32) - 50).max(50);
    wrap_text_to_width(reason, max_w)
}

/// Returns `(x, y, width, height)` for the `GuiDisconnected` `"Back to server list"` button
/// (`GuiDisconnected.java:28-30`: `(sw / 2 - 100, min(sh / 2 + text_height / 2 + 9, sh - 30), 200, 20)`).
pub fn disconnected_button_rect(
    res: ScaledResolution,
    state: &DisconnectedState,
) -> (i32, i32, i32, i32) {
    let lines = disconnected_wrapped_lines(res, &state.reason);
    let text_height = (lines.len() as i32) * FONT_LINE_HEIGHT;
    let gui_height = res.scaled_height as i32;
    (
        (res.scaled_width as i32) / 2 - 100,
        (gui_height / 2 + text_height / 2 + FONT_LINE_HEIGHT).min(gui_height - 30),
        BUTTON_WIDTH,
        BUTTON_HEIGHT,
    )
}

/// Hit-tests the `GuiDisconnected` `"Back to server list"` button at physical pixel `(mouse_x_px, mouse_y_px)`.
pub fn disconnected_action_at(
    res: ScaledResolution,
    state: &DisconnectedState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<DisconnectedAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (bx, by, bw, bh) = disconnected_button_rect(res, state);
    if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
        Some(DisconnectedAction::BackToServerList)
    } else {
        None
    }
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiDisconnected` draw batches.
pub fn build_disconnected_screen(
    res: ScaledResolution,
    state: &DisconnectedState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_disconnected_screen_into(&mut out, res, state, mouse_x_px, mouse_y_px);
    out
}

/// Appends 1-to-1 vanilla 1.8.9 `GuiDisconnected` draw batches into `out`.
pub fn build_disconnected_screen_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    state: &DisconnectedState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) {
    if !is_valid_resolution(res) {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let gui_scale = res.scale_factor as f32;

    let lines = disconnected_wrapped_lines(res, &state.reason);
    let text_height = (lines.len() as i32) * FONT_LINE_HEIGHT;
    let bx = gui_width / 2 - 100;
    let by = (gui_height / 2 + text_height / 2 + FONT_LINE_HEIGHT).min(gui_height - 30);
    let hovered = mouse_to_gui(res, mouse_x_px, mouse_y_px)
        .is_some_and(|(mx, my)| point_in_rect(mx, my, bx, by, BUTTON_WIDTH, BUTTON_HEIGHT));

    // 1. Real tiled `options_background.png` backdrop
    push_options_bg_tiled_region(
        out.batch_mut(ScreenTexture::OptionsBackground),
        0,
        0,
        gui_width,
        gui_height,
        gui_scale,
        false,
    );

    // 2. `"Back to server list"` button (`widgets.png`)
    push_vanilla_button_bg(
        out.batch_mut(ScreenTexture::GuiWidgets),
        bx,
        by,
        BUTTON_WIDTH,
        BUTTON_HEIGHT,
        button_uv(true, hovered),
        gui_scale,
    );

    // 3. Title (`#AAAAAA`), wrapped kick reason lines (`#FFFFFF`), and button label
    //    (`GuiDisconnected.java:43-52`, full ASCII + Cyrillic support)
    let title = if state.title.is_empty() || state.title == "Connection Lost" {
        tr("disconnect.lost", "Connection Lost")
    } else if state.title == "Failed to connect to the server" {
        tr("connect.failed", "Failed to connect to the server")
    } else {
        std::borrow::Cow::Borrowed(state.title.as_str())
    };
    let title_y = gui_height / 2 - text_height / 2 - FONT_LINE_HEIGHT * 2;
    push_centered_text(out, gui_width / 2, title_y, &title, DISCONNECT_TITLE_GRAY_COLOR, gui_scale);

    let mut line_y = gui_height / 2 - text_height / 2;
    for line in &lines {
        push_centered_text(out, gui_width / 2, line_y, line, WHITE, gui_scale);
        line_y += FONT_LINE_HEIGHT;
    }

    let btn_label = if state.button_label.is_empty() || state.button_label == "Back to server list" {
        tr("gui.toMenu", "Back to server list")
    } else {
        std::borrow::Cow::Borrowed(state.button_label.as_str())
    };
    push_centered_button_label(
        out,
        bx,
        by,
        BUTTON_WIDTH,
        BUTTON_HEIGHT,
        &btn_label,
        button_text_color(true, hovered),
        gui_scale,
    );

    out.prune_empty();
}
