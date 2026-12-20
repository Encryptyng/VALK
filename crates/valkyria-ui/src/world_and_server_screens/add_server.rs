//! Add / Edit Server (`GuiScreenAddServer.java` + `ServerData.java`)

use super::{LABEL_GRAY_COLOR, SERVER_IP_MAX_LEN, WHITE, is_valid_server_address, push_label_text};
use crate::components::{is_valid_resolution, point_in_rect};
use crate::components::background::push_options_bg_tiled_region;
use crate::components::buttons::{button_text_color, button_uv, push_vanilla_button_bg};
use crate::components::text::{push_centered_button_label, push_centered_text};
use crate::debug_and_widgets::{GuiTextField, TextFieldKey};
use crate::i18n_bridge::tr;
use crate::screens::{BUTTON_HEIGHT, BUTTON_WIDTH, ScreenDrawBatches, ScreenTexture, mouse_to_gui};
use crate::vanilla_hud::ScaledResolution;

/// Exact vanilla `ServerData.ServerResourceMode` toggle states (`ServerData.java:91-105`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ServerResourcePackMode {
    #[default]
    Prompt,
    Enabled,
    Disabled,
}

impl ServerResourcePackMode {
    /// Cycles `Prompt -> Enabled -> Disabled -> Prompt` (exact `ServerData.ServerResourceMode` enum order).
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Prompt => Self::Enabled,
            Self::Enabled => Self::Disabled,
            Self::Disabled => Self::Prompt,
        }
    }

    /// Exact vanilla button label (`GuiScreenAddServer.java:58, 86-88`).
    #[inline]
    pub const fn button_label(self) -> &'static str {
        match self {
            Self::Prompt => "Server Resource Packs: Prompt",
            Self::Enabled => "Server Resource Packs: Enabled",
            Self::Disabled => "Server Resource Packs: Disabled",
        }
    }
}

/// Exact vanilla 1.8.9 `GuiScreenAddServer` buttons (`GuiScreenAddServer.java:50-60`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AddServerButton {
    /// `id = 2` — `"Server Resource Packs: ..."` (`(sw/2 - 100, sh/4 + 72, 200, 20)`).
    ResourcePacks,
    /// `id = 0` — `"Done"` (`(sw/2 - 100, sh/4 + 96 + 18, 200, 20)`).
    Done,
    /// `id = 1` — `"Cancel"` (`(sw/2 - 100, sh/4 + 120 + 18, 200, 20)`).
    Cancel,
}

const ADD_SERVER_BUTTONS: [AddServerButton; 3] =
    [AddServerButton::ResourcePacks, AddServerButton::Done, AddServerButton::Cancel];

impl AddServerButton {
    #[inline]
    pub const fn button_id(self) -> i32 {
        match self {
            Self::Done => 0,
            Self::Cancel => 1,
            Self::ResourcePacks => 2,
        }
    }
}

/// Interactive actions returned by Add/Edit Server screen clicks / Enter key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddServerAction {
    Save { name: String, address: String, resource_packs: ServerResourcePackMode },
    CycleResourcePacks(ServerResourcePackMode),
    Cancel,
}

/// Interactive state for the vanilla 1.8.9 `GuiScreenAddServer` (Add/Edit Server) screen.
#[derive(Clone, Debug, PartialEq)]
pub struct AddServerState {
    pub server_name_field: GuiTextField,
    pub server_ip_field: GuiTextField,
    pub resource_packs: ServerResourcePackMode,
}

impl Default for AddServerState {
    fn default() -> Self {
        Self::new("Minecraft Server", "", ServerResourcePackMode::Prompt)
    }
}

impl AddServerState {
    /// Creates an Add/Edit Server state (`GuiScreenAddServer.java:61-67`).
    pub fn new(name: &str, address: &str, resource_packs: ServerResourcePackMode) -> Self {
        let mut server_name_field = GuiTextField::new(0, 0, 66, 200, 20);
        server_name_field.set_focused(true);
        server_name_field.set_text(name);

        let mut server_ip_field = GuiTextField::new(1, 0, 106, 200, 20);
        server_ip_field.set_max_string_length(SERVER_IP_MAX_LEN);
        server_ip_field.set_text(address);

        Self { server_name_field, server_ip_field, resource_packs }
    }

    /// Synchronizes both `GuiTextField` screen coordinates to `res` (`GuiScreenAddServer.java:61, 64`).
    pub fn sync_layout(&mut self, res: ScaledResolution) {
        self.server_name_field.set_gui_rect(add_server_name_field_rect(res));
        self.server_ip_field.set_gui_rect(add_server_ip_field_rect(res));
    }

    /// Exact vanilla `GuiScreenAddServer.java:68-70, 112-114` Done button enable check.
    #[inline]
    pub fn is_done_enabled(&self) -> bool {
        !self.server_name_field.text().is_empty() && is_valid_server_address(self.server_ip_field.text())
    }

    /// Returns whether `button` is currently enabled.
    #[inline]
    pub fn is_button_enabled(&self, button: AddServerButton) -> bool {
        match button {
            AddServerButton::Done => self.is_done_enabled(),
            AddServerButton::ResourcePacks | AddServerButton::Cancel => true,
        }
    }

    /// Returns the exact vanilla 1.8.9 label for `button`.
    #[inline]
    pub const fn button_label(&self, button: AddServerButton) -> &'static str {
        match button {
            AddServerButton::ResourcePacks => self.resource_packs.button_label(),
            AddServerButton::Done => "Done",
            AddServerButton::Cancel => "Cancel",
        }
    }

    /// Toggles focus between Server Name and Server Address fields (`GuiScreenAddServer.java:103-106`).
    pub fn handle_tab(&mut self) {
        let name_focused = self.server_name_field.is_focused;
        let ip_focused = self.server_ip_field.is_focused;
        if name_focused == ip_focused {
            self.server_name_field.set_focused(true);
            self.server_ip_field.set_focused(false);
        } else {
            self.server_name_field.set_focused(!name_focused);
            self.server_ip_field.set_focused(!ip_focused);
        }
    }

    /// Handles a typed character into whichever field is currently focused.
    pub fn handle_char(&mut self, ch: char) -> bool {
        let a = self.server_name_field.handle_char(ch);
        let b = self.server_ip_field.handle_char(ch);
        a || b
    }

    /// Handles a navigation/editing key in whichever field is currently focused.
    pub fn handle_key(&mut self, key: TextFieldKey, shift: bool, ctrl: bool) -> bool {
        let a = self.server_name_field.handle_key(key, shift, ctrl);
        let b = self.server_ip_field.handle_key(key, shift, ctrl);
        a || b
    }

    /// Handles pressing Enter (`GuiScreenAddServer.java:108-110`).
    pub fn handle_enter(&self) -> Option<AddServerAction> {
        if self.is_done_enabled() {
            Some(AddServerAction::Save {
                name: self.server_name_field.text().to_string(),
                address: self.server_ip_field.text().to_string(),
                resource_packs: self.resource_packs,
            })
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
    ) -> Option<AddServerAction> {
        self.sync_layout(res);
        self.server_ip_field.mouse_clicked(res, mouse_x_px, mouse_y_px, 0);
        self.server_name_field.mouse_clicked(res, mouse_x_px, mouse_y_px, 0);

        let btn = add_server_button_at(res, mouse_x_px, mouse_y_px)?;
        if !self.is_button_enabled(btn) {
            return None;
        }
        match btn {
            AddServerButton::ResourcePacks => {
                self.resource_packs = self.resource_packs.next();
                Some(AddServerAction::CycleResourcePacks(self.resource_packs))
            }
            AddServerButton::Done => Some(AddServerAction::Save {
                name: self.server_name_field.text().to_string(),
                address: self.server_ip_field.text().to_string(),
                resource_packs: self.resource_packs,
            }),
            AddServerButton::Cancel => Some(AddServerAction::Cancel),
        }
    }
}

/// Returns `(x, y, width, height)` for the Server Name `GuiTextField`
/// (`GuiScreenAddServer.java:61`: `(sw / 2 - 100, 66, 200, 20)`).
#[inline]
pub const fn add_server_name_field_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    ((res.scaled_width as i32) / 2 - 100, 66, 200, 20)
}

/// Returns `(x, y, width, height)` for the Server Address `GuiTextField`
/// (`GuiScreenAddServer.java:64`: `(sw / 2 - 100, 106, 200, 20)`).
#[inline]
pub const fn add_server_ip_field_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    ((res.scaled_width as i32) / 2 - 100, 106, 200, 20)
}

/// Returns `(x, y, width, height)` for an Add/Edit Server button (`GuiScreenAddServer.java:50-57`).
#[inline]
pub const fn add_server_button_rect(res: ScaledResolution, button: AddServerButton) -> (i32, i32, i32, i32) {
    let x = (res.scaled_width as i32) / 2 - 100;
    let base_y = (res.scaled_height as i32) / 4;
    match button {
        AddServerButton::ResourcePacks => (x, base_y + 72, BUTTON_WIDTH, BUTTON_HEIGHT),
        AddServerButton::Done => (x, base_y + 96 + 18, BUTTON_WIDTH, BUTTON_HEIGHT),
        AddServerButton::Cancel => (x, base_y + 120 + 18, BUTTON_WIDTH, BUTTON_HEIGHT),
    }
}

/// Hit-tests the Add/Edit Server buttons at physical pixel `(mouse_x_px, mouse_y_px)`.
pub fn add_server_button_at(res: ScaledResolution, mouse_x_px: f32, mouse_y_px: f32) -> Option<AddServerButton> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    for button in ADD_SERVER_BUTTONS {
        let (bx, by, bw, bh) = add_server_button_rect(res, button);
        if point_in_rect(mouse_gui_x, mouse_gui_y, bx, by, bw, bh) {
            return Some(button);
        }
    }
    None
}

/// Builds 1-to-1 vanilla 1.8.9 Add/Edit Server (`GuiScreenAddServer`) draw batches.
pub fn build_add_server_screen(
    res: ScaledResolution,
    state: &AddServerState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    elapsed_secs: f64,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    build_add_server_screen_into(&mut out, res, state, mouse_x_px, mouse_y_px, elapsed_secs);
    out
}

/// Appends 1-to-1 vanilla 1.8.9 Add/Edit Server (`GuiScreenAddServer`) draw batches into `out`.
pub fn build_add_server_screen_into(
    out: &mut ScreenDrawBatches,
    res: ScaledResolution,
    state: &AddServerState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    elapsed_secs: f64,
) {
    if !is_valid_resolution(res) {
        return;
    }

    let half_w = res.scaled_width as i32 / 2;
    let gui_scale = res.scale_factor as f32;
    let form = ServerForm {
        name: &state.server_name_field,
        address: &state.server_ip_field,
        resource_packs: state.resource_packs,
        can_submit: state.is_done_enabled(),
    };
    let buttons = form.paint(out, res, mouse_x_px, mouse_y_px, elapsed_secs);
    // 4. Title, field labels, and button labels (`GuiScreenAddServer.java:127-129`)
    let title = tr("addServer.title", "Edit Server Info");
    let name_label = tr("addServer.enterName", "Server Name");
    let addr_label = tr("addServer.enterIp", "Server Address");
    push_centered_text(out, half_w, 31, &title, WHITE, gui_scale);
    push_label_text(out, half_w - 100, 53, &name_label, LABEL_GRAY_COLOR, gui_scale);
    push_label_text(out, half_w - 100, 94, &addr_label, LABEL_GRAY_COLOR, gui_scale);

    for ServerButtonLabel { rect: (bx, by, bw, bh), text, color } in buttons {
        push_centered_button_label(out, bx, by, bw, bh, &text, color, gui_scale);
    }
    out.prune_empty();
}

/// Both public add-server states use this form. Their callers control field validation,
/// title placement and text rendering, while inputs and buttons share one layout.
pub(crate) struct ServerForm<'a> {
    pub(crate) name: &'a GuiTextField,
    pub(crate) address: &'a GuiTextField,
    pub(crate) resource_packs: ServerResourcePackMode,
    pub(crate) can_submit: bool,
}

pub(crate) struct ServerButtonLabel {
    pub(crate) rect: (i32, i32, i32, i32),
    pub(crate) text: std::borrow::Cow<'static, str>,
    pub(crate) color: [f32; 4],
}

impl ServerForm<'_> {
    pub(crate) fn paint(
        &self,
        out: &mut ScreenDrawBatches,
        res: ScaledResolution,
        mouse_x_px: f32,
        mouse_y_px: f32,
        elapsed_secs: f64,
    ) -> [ServerButtonLabel; 3] {
        let gui_width = res.scaled_width as i32;
        let gui_height = res.scaled_height as i32;
        let gui_scale = res.scale_factor as f32;
        let hovered_btn = add_server_button_at(res, mouse_x_px, mouse_y_px);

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

        self.name.render_at(out, res, add_server_name_field_rect(res), elapsed_secs);
        self.address.render_at(out, res, add_server_ip_field_rect(res), elapsed_secs);

        let widgets = out.batch_mut(ScreenTexture::GuiWidgets);
        ADD_SERVER_BUTTONS.map(|button| {
            let rect = add_server_button_rect(res, button);
            let (bx, by, bw, bh) = rect;
            let enabled = button != AddServerButton::Done || self.can_submit;
            let hovered = hovered_btn == Some(button);
            push_vanilla_button_bg(widgets, bx, by, bw, bh, button_uv(enabled, hovered), gui_scale);
            let label = match button {
                AddServerButton::ResourcePacks => {
                    let rp_mode = match self.resource_packs {
                        ServerResourcePackMode::Prompt => tr("addServer.resourcePack.prompt", "Prompt"),
                        ServerResourcePackMode::Enabled => tr("addServer.resourcePack.enabled", "Enabled"),
                        ServerResourcePackMode::Disabled => tr("addServer.resourcePack.disabled", "Disabled"),
                    };
                    std::borrow::Cow::Owned(format!(
                        "{}: {rp_mode}",
                        tr("addServer.resourcePack", "Server Resource Packs")
                    ))
                }
                AddServerButton::Done => {
                    let done_fb = tr("gui.done", "Done");
                    std::borrow::Cow::Owned(tr("addServer.add", &done_fb).into_owned())
                }
                AddServerButton::Cancel => tr("gui.cancel", "Cancel"),
            };

            ServerButtonLabel { rect, text: label, color: button_text_color(enabled, hovered) }
        })
    }
}
