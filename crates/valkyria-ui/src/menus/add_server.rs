//! Add / Edit Server Screen (`GuiScreenAddServer.java`)

use super::{LABEL_GRAY, WHITE, measure_menu_text, push_centered_button_label, push_menu_text};
use crate::components::is_valid_resolution;
use crate::debug_and_widgets::GuiTextField;
use crate::i18n_bridge::tr;
use crate::screens::{BUTTON_HEIGHT, BUTTON_WIDTH, ScreenDrawBatches};
use crate::vanilla_hud::ScaledResolution;
#[cfg(test)]
use crate::components::point_in_rect;
#[cfg(test)]
use crate::screens::mouse_to_gui;
use crate::world_and_server_screens::{self as servers, AddServerButton, ServerResourcePackMode};

/// Interactive action for the Add Server form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddServerAction {
    /// Clicked inside the `"Server Name"` text box.
    FocusNameField,
    /// Clicked inside the `"Server Address"` text box.
    FocusAddressField,
    /// Clicked the `"Server Resource Packs"` mode cycle button (`0` = Prompt, `1` = Enabled, `2` = Disabled).
    CycleResourcePackMode(u8),
    /// Clicked the enabled `"Done"` button with non-empty name & address.
    Done { name: String, address: String, editing_index: Option<usize> },
    /// Clicked the `"Cancel"` button.
    Cancel,
}

/// Interactive state for the vanilla 1.8.9 Add / Edit Server screen (`GuiScreenAddServer.java`).
#[derive(Clone, Debug, PartialEq)]
pub struct AddServerState {
    /// `"Server Name"` `GuiTextField` (`(sw/2 - 100, 66, 200, 20)`).
    pub name_field: GuiTextField,
    /// `"Server Address"` `GuiTextField` (`(sw/2 - 100, 106, 200, 20)`).
    pub address_field: GuiTextField,
    /// Optional index into the server list when editing an existing entry (`None` = adding a new server).
    pub editing_index: Option<usize>,
    /// Server resource pack preference (`0` = Prompt, `1` = Enabled, `2` = Disabled).
    pub resource_pack_mode: u8,
}

impl Default for AddServerState {
    fn default() -> Self {
        Self::new_server()
    }
}

impl AddServerState {
    /// Creates a blank `"Add Server"` state with default name `"Minecraft Server"`.
    pub fn new_server() -> Self {
        let mut name_field = GuiTextField::new(0, 0, 66, BUTTON_WIDTH, BUTTON_HEIGHT);
        name_field.set_max_string_length(128);
        name_field.set_text("Minecraft Server");
        name_field.set_focused(true);

        let mut address_field = GuiTextField::new(1, 0, 106, BUTTON_WIDTH, BUTTON_HEIGHT);
        address_field.set_max_string_length(128);
        address_field.set_focused(false);

        Self { name_field, address_field, editing_index: None, resource_pack_mode: 0 }
    }

    /// Creates an `"Edit Server"` state pre-populated from an existing row at `index`.
    pub fn edit_server(index: usize, name: &str, address: &str) -> Self {
        let mut state = Self::new_server();
        state.name_field.set_text(name);
        state.address_field.set_text(address);
        state.editing_index = Some(index);
        state
    }

    /// Returns `true` when both server name and server address are valid (`GuiScreenAddServer.java:68-70`:
    /// non-empty name, non-empty address, and `split(":").length > 0`).
    #[inline]
    pub fn can_submit(&self) -> bool {
        !self.name_field.text().trim().is_empty() && servers::is_valid_server_address(self.address_field.text().trim())
    }

    const fn resource_packs(&self) -> ServerResourcePackMode {
        match self.resource_pack_mode % 3 {
            0 => ServerResourcePackMode::Prompt,
            1 => ServerResourcePackMode::Enabled,
            _ => ServerResourcePackMode::Disabled,
        }
    }

    pub const fn resource_pack_label(&self) -> &'static str {
        self.resource_packs().button_label()
    }

    /// Cycles keyboard focus between `name_field` and `address_field` (`Tab` key).
    pub fn handle_tab(&mut self) {
        let focus_addr = self.name_field.is_focused;
        self.name_field.set_focused(!focus_addr);
        self.address_field.set_focused(focus_addr);
    }
}

pub use servers::{add_server_ip_field_rect as add_server_address_field_rect, add_server_name_field_rect};

pub const fn add_server_resource_pack_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    servers::add_server_button_rect(res, AddServerButton::ResourcePacks)
}

pub const fn add_server_done_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    servers::add_server_button_rect(res, AddServerButton::Done)
}

pub const fn add_server_cancel_rect(res: ScaledResolution) -> (i32, i32, i32, i32) {
    servers::add_server_button_rect(res, AddServerButton::Cancel)
}

/// Hit-tests `GuiScreenAddServer` fields and buttons, updating `name_field`/`address_field` focus
/// and cursor placement on click.
#[cfg(test)]
pub(super) fn add_server_click_at(
    res: ScaledResolution,
    state: &mut AddServerState,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<AddServerAction> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;

    let (nx, ny, nw, nh) = add_server_name_field_rect(res);
    let (ax, ay, aw, ah) = add_server_address_field_rect(res);
    state.name_field.set_gui_rect((nx, ny, nw, nh));
    state.address_field.set_gui_rect((ax, ay, aw, ah));
    let in_name = point_in_rect(mouse_gui_x, mouse_gui_y, nx, ny, nw, nh);
    let in_addr = point_in_rect(mouse_gui_x, mouse_gui_y, ax, ay, aw, ah);
    state.name_field.set_focused(in_name);
    state.address_field.set_focused(in_addr);
    if in_name {
        state.name_field.mouse_clicked_gui(mouse_gui_x, mouse_gui_y, 0);
        return Some(AddServerAction::FocusNameField);
    }
    if in_addr {
        state.address_field.mouse_clicked_gui(mouse_gui_x, mouse_gui_y, 0);
        return Some(AddServerAction::FocusAddressField);
    }

    match servers::add_server_button_at(res, mouse_x_px, mouse_y_px)? {
        AddServerButton::ResourcePacks => {
            state.resource_pack_mode = state.resource_packs().next() as u8;
            Some(AddServerAction::CycleResourcePackMode(state.resource_pack_mode))
        }
        AddServerButton::Done => state.can_submit().then(|| AddServerAction::Done {
            name: state.name_field.text().trim().to_owned(),
            address: state.address_field.text().trim().to_owned(),
            editing_index: state.editing_index,
        }),
        AddServerButton::Cancel => Some(AddServerAction::Cancel),
    }
}

/// Builds 1-to-1 vanilla 1.8.9 `GuiScreenAddServer` draw batches.
pub fn build_add_server_screen(
    res: ScaledResolution,
    state: &AddServerState,
    mouse_x_px: f32,
    mouse_y_px: f32,
    time_secs: f64,
) -> ScreenDrawBatches {
    let mut out = ScreenDrawBatches::new();
    if !is_valid_resolution(res) {
        return out;
    }

    let gui_width = res.scaled_width as i32;

    let gui_scale = res.scale_factor as f32;
    let form = servers::ServerForm {
        name: &state.name_field,
        address: &state.address_field,
        resource_packs: state.resource_packs(),
        can_submit: state.can_submit(),
    };
    let buttons = form.paint(&mut out, res, mouse_x_px, mouse_y_px, time_secs);
    for servers::ServerButtonLabel { rect: (bx, by, bw, bh), text, color } in buttons {
        push_centered_button_label(&mut out, bx, by, bw, bh, &text, color, gui_scale);
    }

    // 4. Title & field labels (`GuiScreenAddServer.java:122-124`)
    let title = tr("addServer.title", "Edit Server Info");
    let title_w = measure_menu_text(1.0, &title);
    push_menu_text(
        &mut out,
        ((gui_width as f32) * 0.5 - title_w * 0.5) * gui_scale,
        17.0 * gui_scale,
        gui_scale,
        &title,
        WHITE,
        true,
    );
    let label_x = ((gui_width / 2 - 100) as f32) * gui_scale;
    let name_label = tr("addServer.enterName", "Server Name");
    let addr_label = tr("addServer.enterIp", "Server Address");
    push_menu_text(&mut out, label_x, 53.0 * gui_scale, gui_scale, &name_label, LABEL_GRAY, true);
    push_menu_text(&mut out, label_x, 94.0 * gui_scale, gui_scale, &addr_label, LABEL_GRAY, true);

    out.prune_empty();
    out
}
