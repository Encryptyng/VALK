//! Saved servers, list actions and server editing.

use super::input::{copy_field, form_characters, form_keys};
use crate::app_controller::{AppMode, ValkyriaAppController};
use valkyria_launcher::game_profile::parse_server_address;
use valkyria_launcher::servers_dat::{ServerEdit, ServerListWarning};
use valkyria_render::FrameInput;
use valkyria_ui::debug_and_widgets::{DOUBLE_CLICK_WINDOW_SECS, TextFieldKey};
use valkyria_ui::menus::{
    MultiplayerAction, build_multiplayer_menu_with_lan_scan, multiplayer_action_at_scrolled_ex,
    multiplayer_list_bounds, multiplayer_max_scroll,
};
use valkyria_ui::resource_pack_and_lang_screens::{
    YesNoAction, YesNoDialogState, build_yes_no_screen, yes_no_click_at,
};
use valkyria_ui::world_and_server_screens::{
    AddServerAction, AddServerState, DirectConnectState, DisconnectedState, ServerResourcePackMode,
    build_add_server_screen,
};
use valkyria_ui::{ScaledResolution, ScreenDrawBatches, mouse_to_gui};
use valkyria_world::ClientWorld;

/// Returns `Some(row_idx)` if `(mouse_x_px, mouse_y_px)` lies over the 32×32 hovered server icon's
/// Play triangle (`ServerListEntryNormal.java:152-158, 227-232`; aligned with
/// `build_multiplayer_menu_scrolled_ex` icon hover highlight at `icon_x = list_left + 2`).
pub(crate) fn multiplayer_row_icon_play_hit(
    res: ScaledResolution,
    row_count: usize,
    scroll_px: i32,
    mouse_x_px: f32,
    mouse_y_px: f32,
) -> Option<usize> {
    let (mouse_gui_x, mouse_gui_y) = mouse_to_gui(res, mouse_x_px, mouse_y_px)?;
    let (list_left, top, _list_w, bottom) = multiplayer_list_bounds(res);
    if mouse_gui_y < top || mouse_gui_y >= bottom {
        return None;
    }
    let max_scroll = multiplayer_max_scroll(res, row_count);
    let scroll = scroll_px.clamp(0, max_scroll);
    let icon_x = list_left + 2;
    for idx in 0..row_count {
        let row_y = top + 4 + (idx as i32) * 36 - scroll;
        let row_height = 32;
        if row_y < top || row_y + row_height > bottom {
            continue;
        }
        if mouse_gui_x >= icon_x && mouse_gui_x < icon_x + 32 && mouse_gui_y >= row_y && mouse_gui_y < row_y + 32 {
            return Some(idx);
        }
    }
    None
}

/// Keep notices above the title so even an empty or read-only list explains itself.
fn server_notice(out: &mut ScreenDrawBatches, res: ScaledResolution, warning: Option<ServerListWarning>) {
    let Some(warning) = warning else { return };
    let text = match warning {
        ServerListWarning::UsingBackup => "Read only. Restore servers.dat.bak, then press F5.",
        ServerListWarning::Unreadable => "Cannot read servers.dat. Repair it, then press F5.",
        ServerListWarning::Changed => "Not saved. Press F5 on the server list to reload.",
        ServerListWarning::SaveFailed => "Server edit not saved. Check file permissions.",
    };
    let gui_scale = res.scale_factor as f32;
    let width = res.scaled_width as f32 * gui_scale;
    let scale = gui_scale.min((width - 8.).max(1.) / valkyria_ui::quad::measure_unicode_text(1., text).max(1.));
    let x = (width - valkyria_ui::quad::measure_unicode_text(scale, text)) * 0.5;
    valkyria_ui::screens::push_screen_text(out, x, 5. * gui_scale, scale, text, [1., 0.74, 0.32, 1.], true);
}

impl ValkyriaAppController {
    pub(crate) fn saved_pack_policy(mode: ServerResourcePackMode) -> Option<bool> {
        match mode {
            ServerResourcePackMode::Enabled => Some(true),
            ServerResourcePackMode::Disabled => Some(false),
            ServerResourcePackMode::Prompt => None,
        }
    }

    fn edit_server_list(&mut self, edit: ServerEdit) -> bool {
        match self.server_list.apply(edit) {
            Ok(selection) => {
                self.selected_server = selection;
                self.mp_last_click_row = None;
                self.refresh_server_pings();
                true
            }
            Err(error) => {
                log::error!("Failed to save servers.dat: {error}");
                false
            }
        }
    }

    fn reload_server_list(&mut self) {
        let selected = self.selected_server.and_then(|index| {
            self.server_list.entries().get(index).map(|entry| (index, entry.clone()))
        });
        self.server_list.reload();
        self.mp_last_click_row = None;
        self.selected_server = selected.and_then(|(index, previous)| {
            let entries = self.server_list.entries();
            if entries.get(index) == Some(&previous) {
                Some(index)
            } else {
                entries.iter().position(|entry| entry == &previous)
            }
        });
        self.status_banner = None;
        self.refresh_server_pings();
    }

    fn selected_server_editable(&self) -> bool {
        self.server_list.can_edit() && self.selected_server.is_some_and(|idx| idx < self.server_list.entries().len())
    }

    pub(super) fn update_multiplayer(
        &mut self,
        world: &mut ClientWorld,
        input: &FrameInput,
        res: ScaledResolution,
    ) -> ScreenDrawBatches {
        let mut rows = self.server_rows();
        let saved_count = self.server_list.entries().len();
        let max_scroll = multiplayer_max_scroll(res, rows.len());
        self.multiplayer_scroll = self.multiplayer_scroll.clamp(0, max_scroll);
        if input.scroll_delta != 0 && max_scroll > 0 {
            self.multiplayer_scroll = (self.multiplayer_scroll - input.scroll_delta * 18).clamp(0, max_scroll);
        }
        let selected_is_editable = self.selected_server_editable();
        if input.escape_pressed {
            self.menu_audio.play_ui_click();
            self.mode = AppMode::MainMenu;
        } else if input.was_key_pressed("F5") {
            // Exact `GuiMultiplayer.java:244-247`: `Keyboard.KEY_F5` (63) refreshes server list pings.
            self.reload_server_list();
            rows = self.server_rows();
        } else if input.up_pressed {
            if input.shift_down {
                // Exact `GuiMultiplayer.java:203-210`: Shift+Up swaps selected saved server up and saves `servers.dat`
                if let Some(idx) = self.selected_server
                    && selected_is_editable
                    && idx > 0
                    && idx < saved_count
                {
                    if self.edit_server_list(ServerEdit::Move { from: idx, to: idx - 1 }) {
                        self.multiplayer_scroll = (self.multiplayer_scroll - 36).clamp(0, max_scroll);
                        rows = self.server_rows();
                    }
                }
            } else if let Some(idx) = self.selected_server {
                if idx > 0 {
                    self.selected_server = Some(idx - 1);
                    self.multiplayer_scroll = (self.multiplayer_scroll - 36).clamp(0, max_scroll);
                } else {
                    self.selected_server = None;
                }
            } else if !rows.is_empty() {
                self.selected_server = Some(0);
            }
        } else if input.down_pressed {
            if input.shift_down {
                // Exact `GuiMultiplayer.java:225-232`: Shift+Down swaps selected saved server down and saves `servers.dat`
                if let Some(idx) = self.selected_server
                    && selected_is_editable
                    && idx + 1 < saved_count
                {
                    if self.edit_server_list(ServerEdit::Move { from: idx, to: idx + 1 }) {
                        self.multiplayer_scroll = (self.multiplayer_scroll + 36).clamp(0, max_scroll);
                        rows = self.server_rows();
                    }
                }
            } else if let Some(idx) = self.selected_server {
                if idx + 1 < rows.len() {
                    self.selected_server = Some(idx + 1);
                    self.multiplayer_scroll = (self.multiplayer_scroll + 36).clamp(0, max_scroll);
                } else {
                    self.selected_server = None;
                }
            } else if !rows.is_empty() {
                self.selected_server = Some(0);
            }
        } else if input.enter_pressed
            && let Some(idx) = self.selected_server
            && let Some(row) = rows.get(idx)
        {
            self.menu_audio.play_ui_click();
            let (rp_mode, srv_idx) = self.server_pack_mode_for_saved_index(idx);
            match parse_server_address(&row.ip) {
                Ok((h, p)) => self.connect_and_enter_for_server(world, &h, p, rp_mode, srv_idx),
                Err(e) => {
                    self.mode = AppMode::Disconnected {
                        state: DisconnectedState::connect_failed(format!("Invalid server address '{}': {e}", row.ip)),
                        from_singleplayer: false,
                    };
                }
            }
        } else if input.left_click_pressed
            && let Some(action) = multiplayer_action_at_scrolled_ex(
                res,
                &rows,
                self.selected_server,
                selected_is_editable,
                self.multiplayer_scroll,
                input.mouse_x_px,
                input.mouse_y_px,
            )
        {
            let selected_is_lan = self.selected_server.is_some_and(|idx| idx >= saved_count);
            match action {
                MultiplayerAction::EditServer | MultiplayerAction::DeleteServer if selected_is_lan => {
                    // LAN rows cannot be edited or deleted (matches vanilla GuiMultiplayer)
                }
                MultiplayerAction::SelectRow(idx) => {
                    self.menu_audio.play_ui_click();
                    let clicked_play_icon = multiplayer_row_icon_play_hit(
                        res,
                        rows.len(),
                        self.multiplayer_scroll,
                        input.mouse_x_px,
                        input.mouse_y_px,
                    ) == Some(idx);
                    let is_double_click = self.mp_last_click_row == Some(idx)
                        && (self.elapsed_secs - self.mp_last_click_time) >= 0.0
                        && (self.elapsed_secs - self.mp_last_click_time) < DOUBLE_CLICK_WINDOW_SECS;
                    self.selected_server = Some(idx);
                    self.mp_last_click_row = Some(idx);
                    self.mp_last_click_time = self.elapsed_secs;
                    if (clicked_play_icon || is_double_click)
                        && let Some(row) = rows.get(idx)
                    {
                        let (rp_mode, srv_idx) = self.server_pack_mode_for_saved_index(idx);
                        match parse_server_address(&row.ip) {
                            Ok((h, p)) => self.connect_and_enter_for_server(world, &h, p, rp_mode, srv_idx),
                            Err(e) => {
                                self.mode = AppMode::Disconnected {
                                    state: DisconnectedState::connect_failed(format!(
                                        "Invalid server address '{}': {e}",
                                        row.ip
                                    )),
                                    from_singleplayer: false,
                                };
                            }
                        }
                    }
                }
                MultiplayerAction::JoinSelected => {
                    self.menu_audio.play_ui_click();
                    if let Some(idx) = self.selected_server
                        && let Some(row) = rows.get(idx)
                    {
                        let (rp_mode, srv_idx) = self.server_pack_mode_for_saved_index(idx);
                        match parse_server_address(&row.ip) {
                            Ok((h, p)) => self.connect_and_enter_for_server(world, &h, p, rp_mode, srv_idx),
                            Err(e) => {
                                self.mode = AppMode::Disconnected {
                                    state: DisconnectedState::connect_failed(format!(
                                        "Invalid server address '{}': {e}",
                                        row.ip
                                    )),
                                    from_singleplayer: false,
                                };
                            }
                        }
                    }
                }
                MultiplayerAction::DirectConnect => {
                    self.menu_audio.play_ui_click();
                    let default_addr = if !self.vanilla_options.last_server.trim().is_empty() {
                        self.vanilla_options.last_server.clone()
                    } else if self.default_port == 25565 {
                        self.default_host.clone()
                    } else {
                        format!("{}:{}", self.default_host, self.default_port)
                    };
                    self.mode = AppMode::DirectConnect(DirectConnectState::new(&default_addr));
                }
                MultiplayerAction::AddServer if !self.server_list.can_edit() => {}
                MultiplayerAction::AddServer => {
                    self.menu_audio.play_ui_click();
                    self.mode = AppMode::AddServer { state: AddServerState::default(), edit_index: None };
                }
                MultiplayerAction::EditServer => {
                    self.menu_audio.play_ui_click();
                    if let Some(idx) = self.selected_server
                        && let Some(entry) = self.server_list.entries().get(idx)
                    {
                        let (rp_mode, _) = self.server_pack_mode_for_saved_index(idx);
                        self.mode = AppMode::AddServer {
                            state: AddServerState::new(&entry.name, &entry.ip, rp_mode),
                            edit_index: Some(idx),
                        };
                    }
                }
                MultiplayerAction::DeleteServer => {
                    self.menu_audio.play_ui_click();
                    if let Some(idx) = self.selected_server
                        && let Some(entry) = self.server_list.entries().get(idx)
                    {
                        let dialog = YesNoDialogState::with_labels(
                            "Are you sure you want to remove this server?",
                            format!("'{}' will be lost forever! (A long time!)", entry.name),
                            "Delete",
                            "Cancel",
                        );
                        self.mode = AppMode::ConfirmDeleteServer { dialog, server_index: idx };
                    }
                }
                MultiplayerAction::Refresh => {
                    self.menu_audio.play_ui_click();
                    self.reload_server_list();
                    rows = self.server_rows();
                }
                MultiplayerAction::Cancel => {
                    self.menu_audio.play_ui_click();
                    self.mode = AppMode::MainMenu;
                }
            }
        }
        let lan_scan_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let mut batches = build_multiplayer_menu_with_lan_scan(
            res,
            &rows,
            self.selected_server,
            self.selected_server_editable(),
            self.multiplayer_scroll,
            input.mouse_x_px,
            input.mouse_y_px,
            Some(lan_scan_ms),
        );
        server_notice(&mut batches, res, self.server_list.warning());
        batches
    }

    pub(super) fn update_confirm_delete_server(
        &mut self,
        input: &FrameInput,
        res: ScaledResolution,
    ) -> ScreenDrawBatches {
        let AppMode::ConfirmDeleteServer { dialog, server_index } = &mut self.mode else {
            unreachable!("expected ConfirmDeleteServer")
        };
        let mut outcome: Option<YesNoAction> = None;
        if input.escape_pressed {
            outcome = Some(YesNoAction::No);
        } else if input.left_click_pressed
            && let Some(clicked_action) = yes_no_click_at(res, dialog, input.mouse_x_px, input.mouse_y_px)
        {
            self.menu_audio.play_ui_click();
            outcome = Some(clicked_action);
        }
        let idx = *server_index;
        let batches = build_yes_no_screen(res, dialog, input.mouse_x_px, input.mouse_y_px);
        if let Some(clicked_action) = outcome {
            if clicked_action == YesNoAction::Yes {
                self.edit_server_list(ServerEdit::Remove(idx));
            }
            self.mode = AppMode::Multiplayer;
        }
        batches
    }

    pub(super) fn update_add_server(
        &mut self,
        input: &FrameInput,
        res: ScaledResolution,
        pending_clipboard: &mut Option<String>,
    ) -> ScreenDrawBatches {
        let AppMode::AddServer { state, edit_index } = &mut self.mode else { unreachable!("expected AddServer") };
        let mut action: Option<AddServerAction> = None;
        if input.escape_pressed {
            self.menu_audio.play_ui_click();
            action = Some(AddServerAction::Cancel);
        } else {
            if input.tab_pressed {
                state.handle_tab();
            }
            if input.select_all_pressed {
                state.handle_key(TextFieldKey::SelectAll, false, true);
            }
            if input.copy_pressed {
                let active_field = if state.server_name_field.is_focused {
                    Some(&state.server_name_field)
                } else if state.server_ip_field.is_focused {
                    Some(&state.server_ip_field)
                } else {
                    None
                };
                if let Some(field) = active_field {
                    copy_field(field, pending_clipboard);
                }
            }
            for key in form_keys(input) {
                state.handle_key(key, input.shift_down, input.ctrl_down);
            }
            for ch in form_characters(input) {
                state.handle_char(ch);
            }
            if input.enter_pressed {
                action = state.handle_enter();
            }
            if input.left_click_pressed
                && let Some(clicked_action) = state.handle_mouse_click(res, input.mouse_x_px, input.mouse_y_px)
            {
                self.menu_audio.play_ui_click();
                action = Some(clicked_action);
            }
        }
        let edit_idx = *edit_index;
        let mut batches = build_add_server_screen(res, state, input.mouse_x_px, input.mouse_y_px, self.elapsed_secs);
        match action {
            Some(AddServerAction::Cancel) => {
                self.mode = AppMode::Multiplayer;
            }
            Some(AddServerAction::Save { name, address, resource_packs }) => {
                let edit = ServerEdit::Save {
                    index: edit_idx,
                    name,
                    ip: address,
                    accept_textures: Self::saved_pack_policy(resource_packs),
                };
                if self.edit_server_list(edit) {
                    self.mode = AppMode::Multiplayer;
                }
            }
            Some(AddServerAction::CycleResourcePacks(_)) | None => {}
        }
        server_notice(&mut batches, res, self.server_list.warning());
        batches
    }
}
