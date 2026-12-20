//! Direct connect, connection progress, disconnect and LAN sharing.

use crate::session::SessionScreen;
use super::input::{copy_field, form_characters, form_keys};
use crate::app_controller::{AppMode, ValkyriaAppController, apply_video_settings_to_session};
use crate::session::GameSession;
use valkyria_launcher::game_profile::parse_server_address;
use valkyria_render::FrameInput;
use valkyria_ui::debug_and_widgets::TextFieldKey;
use valkyria_ui::menus::{ShareToLanAction, build_share_to_lan_screen, share_to_lan_click_at};
use valkyria_ui::world_and_server_screens::{
    ConnectingAction, DirectConnectAction, DisconnectedAction, DisconnectedState, build_connecting_screen,
    build_direct_connect_screen, build_disconnected_screen, connecting_action_at, disconnected_action_at,
};
use valkyria_ui::{ScaledResolution, ScreenDrawBatches};
use valkyria_world::ClientWorld;
use std::sync::Arc;

impl ValkyriaAppController {
    pub(super) fn update_direct_connect(
        &mut self,
        world: &mut ClientWorld,
        input: &FrameInput,
        res: ScaledResolution,
        pending_clipboard: &mut Option<String>,
    ) -> ScreenDrawBatches {
        let AppMode::DirectConnect(state) = &mut self.mode else {
            unreachable!("expected DirectConnect")
        };
        let mut action: Option<DirectConnectAction> = None;
        if input.escape_pressed {
            self.menu_audio.play_ui_click();
            action = Some(DirectConnectAction::Cancel);
        } else {
            if input.select_all_pressed {
                state.handle_key(TextFieldKey::SelectAll, false, true);
            }
            if input.copy_pressed {
                copy_field(&state.server_ip_field, pending_clipboard);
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
                && let Some(menu_action) = state.handle_mouse_click(res, input.mouse_x_px, input.mouse_y_px)
            {
                self.menu_audio.play_ui_click();
                action = Some(menu_action);
            }
        }
        let batches = build_direct_connect_screen(res, state, input.mouse_x_px, input.mouse_y_px, self.elapsed_secs);
        match action {
            Some(DirectConnectAction::Cancel) => {
                // Exact vanilla `GuiScreenServerList.onGuiClosed` (`GuiScreenServerList.java:38-39`):
                // saves `lastServer` to `options.txt` even on Cancel/ESC.
                let entered = state.server_ip_field.text().to_owned();
                if entered != self.vanilla_options.last_server {
                    self.vanilla_options.last_server = entered;
                    self.persist_options();
                }
                self.mode = AppMode::Multiplayer;
            }
            Some(DirectConnectAction::JoinServer(addr)) => {
                self.vanilla_options.last_server = addr.clone();
                self.persist_options();
                match parse_server_address(&addr) {
                    Ok((h, p)) => {
                        self.default_host = h.clone();
                        self.default_port = p;
                        self.connect_and_enter(world, &h, p);
                    }
                    Err(e) => {
                        self.mode = AppMode::Disconnected {
                            state: DisconnectedState::connect_failed(format!("Invalid server address '{addr}': {e}")),
                            from_singleplayer: false,
                        };
                    }
                }
            }
            None => {}
        }
        batches
    }

    pub(super) fn update_connecting(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let AppMode::Connecting {
            state,
            host,
            port,
            is_singleplayer,
            server_resource_pack_mode,
            server_list_index,
            rx,
        } = &mut self.mode
        else {
            unreachable!("expected Connecting")
        };
        let mut cancel = input.escape_pressed;
        if input.left_click_pressed
            && connecting_action_at(res, input.mouse_x_px, input.mouse_y_px) == Some(ConnectingAction::Cancel)
        {
            self.menu_audio.play_ui_click();
            cancel = true;
        }
        let batches = build_connecting_screen(res, state, input.mouse_x_px, input.mouse_y_px);
        let conn_done = if cancel {
            None
        } else {
            match rx.try_recv() {
                Ok(res_val) => Some(res_val),
                Err(std::sync::mpsc::TryRecvError::Empty) => None,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    Some(Err("Connection thread exited unexpectedly".to_owned()))
                }
            }
        };
        let target_host = host.clone();
        let target_port = *port;
        let from_sp = *is_singleplayer;
        let rp_mode = *server_resource_pack_mode;
        let srv_idx = *server_list_index;
        if cancel {
            self.shutdown_integrated_server();
            if from_sp {
                self.open_select_world();
            } else {
                self.mode = AppMode::Multiplayer;
                self.refresh_server_pings();
            }
        } else if let Some(res_val) = conn_done {
            let session_res = res_val.and_then(|(client, info)| {
                GameSession::connect_with_client(
                    &target_host,
                    target_port,
                    client,
                    info,
                    Arc::clone(&self.block_atlas),
                    Arc::clone(&self.item_atlas),
                    Arc::clone(&self.block_icon_atlas),
                )
            });
            match session_res {
                Ok(mut session) => {
                    session.is_singleplayer = from_sp;
                    session.connected_server_host = if from_sp { String::new() } else { target_host.clone() };
                    session.join_client_settings_configured = true;
                    session.server_resource_pack_mode = rp_mode;
                    self.active_server_list_index = srv_idx;
                    session.client_jar_path = self.client_jar_path.clone();
                    session.advanced_tooltips = self.vanilla_options.advanced_item_tooltips;
                    let pack_paths = self.build_active_pack_stack_paths();
                    if !pack_paths.is_empty() {
                        session.audio.reload_resource_pack_sounds(&pack_paths);
                    }
                    session.apply_cached_pack_overlays(self.pack_overlays.clone());
                    apply_video_settings_to_session(
                        &mut session,
                        self.fov_deg,
                        &self.video_settings,
                        &self.vanilla_options,
                    );
                    Self::apply_sound_volumes(&self.sound_settings, &mut self.menu_audio, Some(&mut session));
                    self.session_input.reset_on_session_start();
                    self.status_banner = None;
                    self.mode = AppMode::InGame(Box::new(session));
                }
                Err(e) => {
                    log::error!("Failed to connect to {}:{}: {}", target_host, target_port, e);
                    self.shutdown_integrated_server();
                    self.status_banner = Some(e.clone());
                    let mut state = DisconnectedState::connect_failed(e);
                    if from_sp {
                        state.button_label = "Back to title screen".to_owned();
                    }
                    self.mode = AppMode::Disconnected {
                        state: state,
                        from_singleplayer: from_sp,
                    };
                }
            }
        }
        batches
    }

    pub(super) fn update_disconnected(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let AppMode::Disconnected {
            state,
            from_singleplayer,
        } = &mut self.mode
        else {
            unreachable!("expected Disconnected")
        };
        let mut back = input.escape_pressed;
        if input.left_click_pressed
            && disconnected_action_at(res, state, input.mouse_x_px, input.mouse_y_px)
                == Some(DisconnectedAction::BackToServerList)
        {
            self.menu_audio.play_ui_click();
            back = true;
        }
        let from_sp = *from_singleplayer;
        let batches = build_disconnected_screen(res, state, input.mouse_x_px, input.mouse_y_px);
        if back {
            if from_sp {
                self.open_select_world();
            } else {
                self.mode = AppMode::Multiplayer;
                self.refresh_server_pings();
            }
        }
        batches
    }

    pub(super) fn update_share_to_lan(&mut self, input: &FrameInput, res: ScaledResolution) -> ScreenDrawBatches {
        let AppMode::ShareToLan { state, .. } = &mut self.mode else {
            unreachable!("expected ShareToLan")
        };
        let mut menu_action: Option<ShareToLanAction> = None;
        if input.escape_pressed {
            self.menu_audio.play_ui_click();
            menu_action = Some(ShareToLanAction::Cancel);
        } else if input.left_click_pressed
            && let Some(clicked_action) = share_to_lan_click_at(res, state, input.mouse_x_px, input.mouse_y_px)
        {
            self.menu_audio.play_ui_click();
            state.apply(clicked_action);
            menu_action = Some(clicked_action);
        }
        let batches = build_share_to_lan_screen(res, state, input.mouse_x_px, input.mouse_y_px);
        if matches!(
            menu_action,
            Some(ShareToLanAction::Cancel | ShareToLanAction::StartLanWorld { .. })
        ) {
            let prev = std::mem::replace(&mut self.mode, AppMode::MainMenu);
            if let AppMode::ShareToLan { mut return_session, .. } = prev {
                if let Some(ShareToLanAction::StartLanWorld {
                    game_mode,
                    allow_cheats,
                }) = menu_action
                {
                    let game_mode_id = match game_mode {
                        valkyria_ui::menus::LanGameMode::Survival => 0,
                        valkyria_ui::menus::LanGameMode::Creative => 1,
                        valkyria_ui::menus::LanGameMode::Adventure => 2,
                        valkyria_ui::menus::LanGameMode::Spectator => 3,
                    };
                    let lan_port = self
                        .integrated_server
                        .as_ref()
                        .and_then(|s| s.open_to_lan(game_mode_id, allow_cheats).ok())
                        .or_else(|| self.integrated_server.as_ref().map(|s| s.port()))
                        .unwrap_or(25565);
                    return_session.lan_open = true;
                    return_session.set_screen(SessionScreen::None);
                    self.session_input.arm_click_through_suppression();
                    let msg = format!(
                        "Local game hosted on port {} ({}, cheats {})",
                        lan_port,
                        game_mode.label(),
                        if allow_cheats { "ON" } else { "OFF" }
                    );
                    return_session
                        .chat
                        .push_json(&format!("{{\"text\":\"{msg}\"}}"), return_session.tick_count);
                }
                self.mode = AppMode::InGame(return_session);
            }
        }
        batches
    }
}
