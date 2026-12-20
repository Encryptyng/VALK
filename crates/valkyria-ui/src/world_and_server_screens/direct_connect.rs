//! Direct Connect (`GuiScreenServerList.java`)

use super::{LABEL_GRAY_COLOR, SERVER_IP_MAX_LEN, WHITE, is_valid_server_address, push_label_text};
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::background::push_options_bg_tiled_region;
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::components::text::{push_centered_button_label, push_centered_text};
use crate::debug_and_widgets::{GuiTextField, TextFieldKey};
use crate::i18n_bridge::tr;
use crate::screens::{BUTTON_HEIGHT, BUTTON_WIDTH, ScreenDrawBatches, ScreenTexture, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;

/// Exact vanilla 1.8.9 `GuiScreenServerList` (Direct Connect) buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DirectConnectButton {
    /// `id = 0` — `"Join Server"` (`(sw/2 - 100, sh/4 + 96 + 12, 200, 20)`).
    JoinServer,
    /// `id = 1` — `"Cancel"` (`(sw/2 - 100, sh/4 + 120 + 12, 200, 20)`).
    Cancel,
}

const DIRECT_CONNECT_BUTTONS: [DirectConnectButton; 2] = [
    DirectConnectButton::JoinServer,
    DirectConnectButton::Cancel,
];

impl DirectConnectButton {
    #[inline]
    pub const fn button_id(self) -> i32 {
        match self {
            Self::JoinServer => 0,
            Self::Cancel => 1,
        }
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::JoinServer => "Join Server",
            Self::Cancel => "Cancel",
        }
    }
}

/// Interactive actions returned by Direct Connect screen clicks / Enter key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DirectConnectAction {
    JoinServer(String),
    Cancel,
}

/// Interactive state for the vanilla 1.8.9 Direct Connect (`GuiScreenServerList`) screen.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectConnectState {
    pub server_ip_field: GuiTextField,
}

impl Default for DirectConnectState {
    fn default() -> Self {
        Self::new("")
    }
}

impl DirectConnectState {
    /// Creates a Direct Connect state pre-filled with `last_server` (matching `GuiScreenServerList.java:28-31`).
    pub fn new(last_server: &str) -> Self {
        let mut server_ip_field = GuiTextField::new(2, 0, 116, 200, 20);
        server_ip_field.set_max_string_length(SERVER_IP_MAX_LEN);
        server_ip_field.set_focused(true);
        server_ip_field.set_text(last_server);
        Self { server_ip_field }
    }

    /// Synchronizes `server_ip_field` coordinates to `res` (`GuiScreenServerList.java:28`).
    pub fn sync_layout(&mut self, res: ScaledResolution) {
        self.server_ip_field.set_gui_rect(direct_connect_field_rect(res));
    }

    /// Exact vanilla `GuiScreenServerList.java:32, 57` Join button enable check.
    #[inline]
    pub fn is_join_enabled(&self) -> bool {
        is_valid_server_address(self.server_ip_field.text())
    }

    /// Returns whether `button` is currently enabled.
    #[inline]
    pub fn is_button_enabled(&self, button: DirectConnectButton) -> bool {
        match button {
            DirectConnectButton::JoinServer => self.is_join_enabled(),
            DirectConnectButton::Cancel => true,
        }
    }

    /// Handles a typed character into the server address field.
    pub fn handle_char(&mut self, ch: char) -> bool {
        self.server_ip_field.handle_char(ch)
    }

    /// Handles a navigation/editing key in the server address field.
    pub fn handle_key(&mut self, key: TextFieldKey, shift: bool, ctrl: bool) -> bool {
        self.server_ip_field.handle_key(key, shift, ctrl)
    }

    /// Handles pressing Enter (`GuiScreenServerList.java:58-60`).
    pub fn handle_enter(&self) -> Option<DirectConnectAction> {
        if self.is_join_enabled() {
            Some(DirectConnectAction::JoinServer(
                self.server_ip_field.text().to_string(),
            ))
        } else {
            None
        }
    }

    /// Handles a left mouse click at physical display pixel `(mouse_x_px, mouse_y_px)`.
    pub fn handle_mouse_click(
        &mut self,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
    ) -> Option<DirectConnectAction> {
        self.sync_layout(res);
        self.server_ip_field
            .mouse_clicked(res, mouse_x_px, mouse_y_px, 0);

        let btn = direct_connect_button_at(res, mouse_x_px, mouse_y_px)?;
        if !self.is_button_enabled(btn) {
            return None;
        }
        match btn {
            DirectConnectButton::JoinServer => Some(DirectConnectAction::JoinServer(
                self.server_ip_field.text().to_string(),
            )),
            DirectConnectButton::Cancel => Some(DirectConnectAction::Cancel),
        }
    }
}

/// Returns `(x, y, width, height)` for the Direct Connect `GuiTextField`
/// (`GuiScreenServerList.java:28`: `(sw / 2 - 100, 116, 200, 20)`).
#[inline]
pub const fn direct_connect_field_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    ((res.scaled_width as i32) / 2 - 100, 116, 200, 20)
}

/// Returns `(x, y, width, height)` for a Direct Connect button (`GuiScreenServerList.java:26-27`).
#[inline]
pub const fn direct_connect_button_rect(
    res: ScaledResolution,
    button: DirectConnectButton,
) -> (i32, i32, i32, i32) {
    let x = (res.scaled_width as i32) / 2 - 100;
    let base_y = (res.scaled_height as i32) / 4;
    match button {
        DirectConnectButton::JoinServer => (x, base_y + 96 + 12, BUTTON_WIDTH, BUTTON_HEIGHT),
        DirectConnectButton::Cancel => (x, base_y + 120 + 12, BUTTON_WIDTH, BUTTON_HEIGHT),
    }
}

/// Hit-tests the Direct Connect buttons at physical pixel `(mouse_x_px, mouse_y_px)`.
pub fn direct_connect_button_at(
    res: ScaledResolution,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<DirectConnectButton> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for button in DIRECT_CONNECT_BUTTONS {
        let (bx, by, bw, bh) = direct_connect_button_rect(res, button);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(button);
        }
    }
    None
}

/// Builds 1-to-1 vanilla 1.8.9 Direct Connect (`GuiScreenServerList`) draw batches.
pub fn build_direct_connect_screen(
    res: ScaledResolution,
    state: &DirectConnectState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    elapsed_secs: f64,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_direct_connect_screen_into(&mut out, res, state, mouse_x_px, mouse_y_px, elapsed_secs);
    out
}

/// Appends 1-to-1 vanilla 1.8.9 Direct Connect (`GuiScreenServerList`) draw batches into `out`.
pub fn build_direct_connect_screen_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    state: &DirectConnectState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    elapsed_secs: f64,
) {
    if !is_valid_resolution(res) {
        return;
    }

    let gui_width = res.scaled_width as i32;
    let gui_height = res.scaled_height as i32;
    let half_w = gui_width / 2;
    let gui_scale = res.scale_factor as f32;
    let hovered_btn = direct_connect_button_at(res, mouse_x_px, mouse_y_px);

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

    // 2. Server Address `GuiTextField` at `(sw/2 - 100, 116, 200, 20)`
    let address_rect = direct_connect_field_rect(res);
    state.server_ip_field.render_at(out, res, address_rect, elapsed_secs);

    // 3. Vanilla `widgets.png` buttons
    {
        let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
        for button in DIRECT_CONNECT_BUTTONS {
            let (bx, by, bw, bh) = direct_connect_button_rect(res, button);
            let enabled = state.is_button_enabled(button);
            let hovered = hovered_btn == Some(button);
            push_vanilla_button_bg(widgets, bx, by, bw, bh, button_uv(enabled, hovered), gui_scale);
        }
    }

    // 4. Title, `"Server Address"` label, and button labels (`GuiScreenServerList.java:72-74`)
    let title = tr("selectServer.direct", "Direct Connect");
    let addr_label = tr("addServer.enterIp", "Server Address");
    push_centered_text(out, half_w, address_rect.1 - 40, &title, WHITE, gui_scale);
    push_label_text(out, half_w - 100, 100, &addr_label, LABEL_GRAY_COLOR, gui_scale);
    for button in DIRECT_CONNECT_BUTTONS {
        let (bx, by, bw, bh) = direct_connect_button_rect(res, button);
        let enabled = state.is_button_enabled(button);
        let hovered = hovered_btn == Some(button);
        let label = match button {
            DirectConnectButton::JoinServer => tr("selectServer.select", button.label()),
            DirectConnectButton::Cancel => tr("gui.cancel", button.label()),
        };
        push_centered_button_label(
            out,
            bx,
            by,
            bw,
            bh,
            &label,
            button_text_color(enabled, hovered),
            gui_scale,
        );
    }

    out.prune_empty();
}
