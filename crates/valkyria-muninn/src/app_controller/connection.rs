//! Launch singleplayer, join a server and manage discovery and server rows.

use super::{AppMode, ValkyriaAppController, apply_video_settings_to_session};
use crate::session::GameSession;
use crate::singleplayer_sim::{PersistentSingleplayerProvider, ensure_world_on_disk_full, ui_icon_key};
use valkyria_assets::reload_snapshot::decode_png_rgba;
use valkyria_launcher::game_profile::parse_server_address;
use valkyria_protocol::server_pinger::ServerPingState;
use valkyria_server::{IntegratedServer, IntegratedServerConfig};
use valkyria_ui::menus::MultiplayerServerRow;
use valkyria_ui::world_and_server_screens::{
    ConnectingPhase, ConnectingState, DisconnectedState, ServerResourcePackMode,
};
use valkyria_world::ClientWorld;
use std::path::PathBuf;
use std::sync::Arc;

/// World creation parameters carried cleanly from `CreateWorld` into `launch_native_singleplayer`.
#[derive(Clone, Debug)]
pub(crate) struct WorldLaunchParams {
    pub(crate) world_dir: PathBuf,
    pub(crate) world_name: String,
    pub(crate) seed: i64,
    pub(crate) gamemode: u8,
    pub(crate) hardcore: bool,
    pub(crate) superflat: bool,
    pub(crate) world_type: String,
    pub(crate) generator_options: String,
    pub(crate) generate_structures: bool,
    pub(crate) bonus_chest: bool,
    pub(crate) allow_cheats: bool,
}

impl ValkyriaAppController {
    pub(crate) fn shutdown_integrated_server(&mut self) {
        if let Some(server) = self.integrated_server.take() {
            server.shutdown();
        }
    }

    pub(crate) fn world_io_error(&mut self, operation: &str, error: impl std::fmt::Display) {
        log::error!("Could not {operation}: {error}");
        let mut state = DisconnectedState::connect_failed(format!("Could not {operation}: {error}"));
        state.button_label = "Back to title screen".to_owned();
        self.mode = AppMode::Disconnected { state, from_singleplayer: true };
    }

    pub(crate) fn launch_native_singleplayer(&mut self, world: &mut ClientWorld, params: WorldLaunchParams) {
        self.shutdown_integrated_server();
        let WorldLaunchParams {
            world_dir,
            world_name,
            seed,
            gamemode,
            hardcore,
            superflat,
            world_type,
            generator_options,
            generate_structures,
            bonus_chest,
            allow_cheats,
        } = params;

        let difficulty = if hardcore { 3 } else { 2 };
        let effective_cheats = allow_cheats && !hardcore;
        if let Err(error) = ensure_world_on_disk_full(
            &world_dir,
            &world_name,
            seed,
            gamemode,
            superflat,
            &world_type,
            &generator_options,
            effective_cheats,
            hardcore,
            generate_structures,
            bonus_chest,
        ) {
            self.world_io_error("open world", error);
            return;
        }
        // Record full world creation metadata alongside level.dat for inspection & re-creation.
        let meta_path = world_dir.join("valkyria_world_options.txt");
        if !meta_path.is_file() {
            let meta = format!(
                "worldType:{world_type}\nhardcore:{hardcore}\nbonusChest:{bonus_chest}\ngenerateStructures:{generate_structures}\nallowCheats:{allow_cheats}\ngeneratorOptions:{generator_options}\n"
            );
            let _ = std::fs::write(&meta_path, meta);
        }

        let server_config = IntegratedServerConfig {
            world_name: world_name.clone(),
            seed,
            gamemode,
            difficulty,
            view_distance: 6,
            superflat,
            allow_cheats: effective_cheats,
            paused: false,
        };
        let provider = Arc::new(PersistentSingleplayerProvider::new_full(
            world_dir.clone(),
            seed,
            superflat,
            &world_type,
            &generator_options,
            generate_structures,
        ));
        match IntegratedServer::start_with_save_dir(server_config, provider, world_dir.clone()) {
            Ok(handle) => {
                let port = handle.port();
                log::info!(
                    "Started native Rust 1.8.9 IntegratedServer '{}' ({:?}) on 127.0.0.1:{} (seed={}, type={}, hardcore={}, structures={}, bonus_chest={}, cheats={}, opts='{}')",
                    world_name,
                    world_dir,
                    port,
                    seed,
                    world_type,
                    hardcore,
                    generate_structures,
                    bonus_chest,
                    effective_cheats,
                    generator_options
                );
                self.integrated_server = Some(handle);
                self.active_singleplayer_world_dir = Some(world_dir);
                self.connect_and_enter_with_mode(world, "127.0.0.1", port, true, ServerResourcePackMode::Enabled, None);
            }
            Err(e) => {
                log::error!("Failed to start native IntegratedServer: {}", e);
                let mut disconnect_screen =
                    DisconnectedState::connect_failed(format!("Failed to start native singleplayer server: {e}"));
                disconnect_screen.button_label = "Back to title screen".to_owned();
                self.mode = AppMode::Disconnected {
                    state: disconnect_screen,
                    from_singleplayer: true,
                };
            }
        }
    }

    pub(crate) fn connect_and_enter(&mut self, world: &mut ClientWorld, host: &str, port: u16) {
        self.connect_and_enter_for_server(world, host, port, ServerResourcePackMode::Prompt, None);
    }

    pub(crate) fn connect_and_enter_for_server(
        &mut self,
        world: &mut ClientWorld,
        host: &str,
        port: u16,
        server_resource_pack_mode: ServerResourcePackMode,
        server_list_index: Option<usize>,
    ) {
        self.shutdown_integrated_server();
        self.active_singleplayer_world_dir = None;
        self.connect_and_enter_with_mode(world, host, port, false, server_resource_pack_mode, server_list_index);
    }

    pub(crate) fn server_pack_mode_for_saved_index(&self, idx: usize) -> (ServerResourcePackMode, Option<usize>) {
        if let Some(entry) = self.server_list.entries().get(idx) {
            let mode = match entry.accept_textures {
                Some(true) => ServerResourcePackMode::Enabled,
                Some(false) => ServerResourcePackMode::Disabled,
                None => ServerResourcePackMode::Prompt,
            };
            (mode, Some(idx))
        } else {
            (ServerResourcePackMode::Prompt, None)
        }
    }

    pub(crate) fn connect_and_enter_with_mode(
        &mut self,
        world: &mut ClientWorld,
        host: &str,
        port: u16,
        is_singleplayer: bool,
        server_resource_pack_mode: ServerResourcePackMode,
        server_list_index: Option<usize>,
    ) {
        let host = host.trim();
        self.active_drag = None;
        self.menu_music_ticker.stop_music(&mut self.menu_audio);
        // Keep the title scene visible while the connection worker runs.
        let world = self.night_menu.game_world(world);
        world.unload_all_chunks();
        let initial_settings = self.current_client_settings();
        if !is_singleplayer {
            let host_owned = host.to_owned();
            let username_owned = self.username.clone();
            let online_opt = self.online_session.clone();
            let settings_opt = Some(initial_settings);
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::Builder::new()
                .name("mc-connect".to_owned())
                .spawn(move || {
                    let connection_result = if let Some(online) = online_opt {
                        log::info!(
                            "Connecting to {}:{} with online-mode AccountSession '{}' ({})",
                            host_owned,
                            port,
                            online.username,
                            online.uuid
                        );
                        let session_clone = online.clone();
                        valkyria_protocol::connect_online_with_settings(
                            &host_owned,
                            port,
                            &online.username,
                            settings_opt,
                            move |server_hash| {
                                use valkyria_auth::live_oauth::{
                                    HttpTransport, PowerShellHttpTransport, build_join_server_http_request,
                                    parse_join_server_response,
                                };
                                let payload = session_clone
                                    .build_session_join_request(server_hash.to_owned())
                                    .map_err(|e| format!("{e}"))?;
                                let request = build_join_server_http_request(&payload).map_err(|e| format!("{e}"))?;
                                let transport = PowerShellHttpTransport::default();
                                let response = transport.execute(&request).map_err(|e| format!("{e}"))?;
                                parse_join_server_response(&response).map_err(|e| format!("{e}"))
                            },
                        )
                        .map(|(handle, info)| (handle.into_protocol_client(), info))
                        .map_err(|e| format!("failed to connect online to {host_owned}:{port}: {e}"))
                    } else {
                        valkyria_protocol::ProtocolClient::connect_offline_with_settings(
                            &host_owned,
                            port,
                            &username_owned,
                            settings_opt,
                        )
                        .map_err(|e| format!("failed to connect to {host_owned}:{port}: {e}"))
                    };
                    let _ = tx.send(connection_result);
                })
                .ok();
            self.mode = AppMode::Connecting {
                state: ConnectingState::new(ConnectingPhase::Connecting),
                host: host.to_owned(),
                port,
                is_singleplayer: false,
                server_resource_pack_mode,
                server_list_index,
                rx,
            };
            return;
        }
        let connect_result = GameSession::connect_with_settings(
            host,
            port,
            &self.username,
            Some(initial_settings),
            Arc::clone(&self.block_atlas),
            Arc::clone(&self.item_atlas),
            Arc::clone(&self.block_icon_atlas),
        );
        match connect_result {
            Ok(mut session) => {
                session.is_singleplayer = is_singleplayer;
                session.connected_server_host = if is_singleplayer {
                    String::new()
                } else {
                    host.to_owned()
                };
                session.server_resource_pack_mode = server_resource_pack_mode;
                self.active_server_list_index = server_list_index;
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
                log::error!("Failed to connect to {}:{}: {}", host, port, e);
                self.shutdown_integrated_server();
                self.status_banner = Some(e.clone());
                let mut disconnect_screen = DisconnectedState::connect_failed(e);
                if is_singleplayer {
                    disconnect_screen.button_label = "Back to title screen".to_owned();
                }
                self.mode = AppMode::Disconnected {
                    state: disconnect_screen,
                    from_singleplayer: is_singleplayer,
                };
            }
        }
    }

    pub(crate) fn refresh_server_pings(&self) {
        let targets: Vec<(usize, String, u16)> = self
            .server_list
            .entries()
            .iter()
            .enumerate()
            .filter_map(|(idx, e)| {
                let (h, p) = parse_server_address(&e.ip).ok()?;
                Some((idx, h, p))
            })
            .collect();
        self.server_pinger.ping_entries(targets);
    }

    pub(crate) fn server_rows(&mut self) -> Vec<MultiplayerServerRow> {
        let mut new_favicons: Vec<(u64, valkyria_assets::RgbaTexture)> = Vec::new();
        let mut rows: Vec<MultiplayerServerRow> = self
            .server_list
            .entries()
            .iter()
            .enumerate()
            .map(|(idx, e)| {
                let (motd, players_text, ping_ms, favicon_key) = match self.server_pinger.state(idx) {
                    Some(ServerPingState::Online(status)) => {
                        let fav_key = status.favicon_png_bytes.as_deref().and_then(|bytes| {
                            let key = ui_icon_key(&format!(
                                "favicon:{}:{}:{}",
                                e.ip,
                                bytes.len(),
                                bytes.get(..16).map(|s| format!("{s:x?}")).unwrap_or_default()
                            ));
                            if self.uploaded_ui_icon_keys.contains(&key) {
                                Some(key)
                            } else if let Some(tex) = decode_png_rgba(bytes) {
                                new_favicons.push((key, tex));
                                Some(key)
                            } else {
                                None
                            }
                        });
                        (
                            if !status.motd_formatted.is_empty() {
                                status.motd_formatted
                            } else if !status.motd_plain.is_empty() {
                                status.motd_plain
                            } else {
                                format!(
                                    "Minecraft {} (Protocol {})",
                                    status.version_name, status.protocol_version
                                )
                            },
                            format!("{}/{}", status.players_online, status.players_max),
                            status.ping_ms.max(0),
                            fav_key,
                        )
                    }
                    Some(ServerPingState::Pending) => ("Pinging...".to_owned(), "?/?".to_owned(), -1, None),
                    Some(ServerPingState::Unreachable(msg)) => (msg, "0/0".to_owned(), -1, None),
                    None => (
                        self.status_banner
                            .clone()
                            .unwrap_or_else(|| "Click Refresh to ping server".to_owned()),
                        "?/?".to_owned(),
                        -1,
                        None,
                    ),
                };
                MultiplayerServerRow {
                    name: e.name.clone(),
                    ip: e.ip.clone(),
                    motd,
                    players_text,
                    ping_ms,
                    favicon_key,
                }
            })
            .collect();
        for (key, tex) in new_favicons {
            self.queue_ui_icon_upload(key, tex);
        }
        let lan_title = valkyria_ui::i18n_bridge::tr("lanServer.title", "LAN World");
        let hidden_addr = valkyria_ui::i18n_bridge::tr("selectServer.hiddenAddress", "(Hidden)");
        for lan in self.lan_detector.servers() {
            // Exact vanilla `ServerListEntryLanDetected.drawEntry` (`ServerListEntryLanDetected.java:21-27`):
            // line 0 = `lanServer.title`, line 1 = MOTD, line 2 = IP:port or `selectServer.hiddenAddress`.
            let addr_owned = if self.vanilla_options.hide_server_address {
                hidden_addr.as_ref().to_owned()
            } else {
                lan.address()
            };
            rows.push(MultiplayerServerRow {
                name: lan_title.as_ref().to_owned(),
                ip: lan.address(),
                motd: format!("{}\n§8{}", lan.motd, addr_owned),
                players_text: String::new(),
                ping_ms: 1,
                favicon_key: None,
            });
        }
        rows
    }
}
