//! Per-frame dispatch, frame pacing and game updates behind an open menu.

use crate::session::SessionScreen;
use super::{AppMode, ValkyriaAppController, apply_video_settings_to_session, preferences, resources};
use crate::singleplayer_sim::{delete_world_folder, discover_saved_worlds, save_options};
use valkyria_audio::MusicType;
use valkyria_render::{CameraState, FrameExtras, FrameInput, LiveController};
use valkyria_settings::CloudMode;
use valkyria_ui::menus::ShareToLanState;
use valkyria_launcher::servers_dat::ServerEdit;
use valkyria_ui::ScaledResolution;
use valkyria_world::ClientWorld;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Computes the remaining sleep budget for vanilla 1.8.9 `maxFps` pacing.
/// Returns `None` when uncapped (`max_fps == 0` or `max_fps >= 260`, where `260` = Unlimited)
/// or when the frame has already exceeded the target budget (e.g. VSync or heavy frame).
pub(crate) fn frame_cap_sleep_duration(max_fps: u32, elapsed: Duration) -> Option<Duration> {
    if max_fps == 0 || max_fps >= 260 {
        return None;
    }
    let target = Duration::from_secs_f64(1.0 / (max_fps as f64));
    target.checked_sub(elapsed).filter(|d| !d.is_zero())
}

impl ValkyriaAppController {
    /// Enforces the vanilla 1.8.9 `maxFps` frame-rate cap (`1..260`; `260` = Unlimited).
    /// Sleeps only the remaining frame budget so VSync or slower frames never stall.
    pub(crate) fn pace_frame_rate(&mut self) {
        if self.vanilla_options.max_fps >= 260 {
            return;
        }
        if let Some(remaining) = frame_cap_sleep_duration(self.vanilla_options.max_fps, self.last_frame_paced.elapsed())
        {
            std::thread::sleep(remaining);
        }
        self.last_frame_paced = Instant::now();
    }

    /// Returns true when the session already rendered the live world behind the menu.
    #[allow(clippy::too_many_arguments)]
    fn pump_return_session(
        &mut self,
        world: &mut ClientWorld,
        camera: &CameraState,
        input: &FrameInput,
        delta_secs: f32,
        fps: f32,
        unicode: bool,
        frame_extras: &mut FrameExtras,
    ) -> bool {
        let Some(session) = self.mode.background_session() else {
            return false;
        };
        let paused = session.is_singleplayer && !session.lan_open;
        if let Some(server) = &self.integrated_server {
            server.set_paused(paused);
        }
        if paused {
            let _ = session.pump_packets(world);
            session.audio.pause_all();
        } else {
            session.audio.resume_all();
            apply_video_settings_to_session(session, self.fov_deg, &self.video_settings, &self.vanilla_options);
            session.shaders_active = self.shaders.enabled();
            session.shader_time_counter = self.elapsed_secs as f32;
            session.update_frame_into(
                world,
                camera,
                input,
                delta_secs,
                fps,
                &mut self.session_input,
                &self.live_keybinds,
                self.controls_state.invert_mouse,
                unicode,
                self.vanilla_options.reduced_debug_info,
                self.vanilla_options.render_distance,
                self.vanilla_options.entity_shadows,
                true,
                frame_extras,
            );
        }
        if session.quit_requested || session.disconnect_reason.is_some() || !session.is_connected() {
            let from_singleplayer = session.is_singleplayer;
            let reason = session
                .disconnect_reason
                .take()
                .or_else(|| (!session.is_connected() && !session.quit_requested).then(|| "Connection Lost".to_owned()));
            world.unload_all_chunks();
            self.shutdown_integrated_server();
            self.active_drag = None;
            self.mode = AppMode::after_disconnect(reason, from_singleplayer);
            return false;
        }
        !paused
    }
}
impl LiveController for ValkyriaAppController {
    fn update(
        &mut self,
        world: &mut ClientWorld,
        camera: &CameraState,
        input: &FrameInput,
        delta_secs: f32,
        fps: f32,
    ) -> FrameExtras {
        let mut frame_extras = FrameExtras::default();
        self.update_into(world, camera, input, delta_secs, fps, &mut frame_extras);
        frame_extras
    }

    fn update_into(
        &mut self,
        world: &mut ClientWorld,
        camera: &CameraState,
        input: &FrameInput,
        delta_secs: f32,
        fps: f32,
        frame_extras: &mut FrameExtras,
    ) {
        self.elapsed_secs += delta_secs as f64;
        if let Some(presence) = &mut self.presence {
            use valkyria_launcher::presence::Activity;
            presence.sample(self.elapsed_secs, || {
                if let Some(session) = self.mode.live_session() {
                    if session.is_singleplayer {
                        return Activity::Singleplayer;
                    }
                    let title = session.scoreboard.sidebar_title_for_player(&session.username)
                        .map(valkyria_chat::strip_formatting).unwrap_or_default();
                    Activity::multiplayer(&session.connected_server_host, &title)
                } else if matches!(self.mode, AppMode::Connecting { .. }) {
                    Activity::Connecting
                } else {
                    Activity::Menu
                }
            });
        }
        let settings = self.mode.settings();
        if settings.is_none() {
            self.settings_view.motion.leave();
        }
        if !matches!(self.mode, AppMode::MainMenu) && !matches!(settings, Some((_, None))) {
            self.night_menu.leave(world);
        }
        if !input.left_mouse_down {
            self.active_drag = None;
        }

        let effective_unicode = self.vanilla_options.force_unicode_font || self.i18n.check_unicode();
        let live_settings =
            self.pump_return_session(world, camera, input, delta_secs, fps, effective_unicode, frame_extras);

        // Drive vanilla 1.8.9 Main Menu music (`music.menu`) while in pre-game menu modes.
        if !self.has_live_session() {
            self.menu_tick_accum += delta_secs;
            let mut ticks = 0;
            while self.menu_tick_accum >= 0.05 && ticks < 5 {
                self.menu_tick_accum -= 0.05;
                ticks += 1;
                valkyria_ui::quad::advance_obfuscation_tick();
                self.menu_music_ticker.tick(&mut self.menu_audio, MusicType::Menu);
            }
        } else {
            self.menu_tick_accum = 0.0;
        }

        let res = if !effective_unicode {
            valkyria_ui::vanilla_hud::calc_gui_scale(
                input.display_width.max(1),
                input.display_height.max(1),
                self.video_settings.gui_scale.into(),
            )
        } else {
            ScaledResolution::new(
                input.display_width.max(1),
                input.display_height.max(1),
                self.video_settings.gui_scale.into(),
                true,
            )
        };
        let mut pending_clipboard: Option<String> = None;
        let is_in_game_before = matches!(self.mode, AppMode::InGame(_));

        if let AppMode::InGame(session) = &mut self.mode {
            if input.focus_lost
                && self.vanilla_options.pause_on_lost_focus
                && session.is_spawned()
                && !session.any_screen_open()
            {
                session.set_screen(SessionScreen::PauseMenu);
            }
            apply_video_settings_to_session(session, self.fov_deg, &self.video_settings, &self.vanilla_options);
            let mut scripted_input_owned: Option<FrameInput> = None;
            let mut scripted_shot: Option<PathBuf> = None;
            let mut scripted_quit = false;

            if let Some(script) = self.capture_script.as_mut() {
                let scripted_input = scripted_input_owned.insert(input.clone());
                (scripted_shot, scripted_quit) = script.step(session, world, res, scripted_input);
            }

            session.chat_visibility = self.chat_options.visibility as u8;
            session.chat_colors = self.chat_options.colors;
            session.chat_links = self.chat_options.web_links;
            session.chat_links_prompt = self.chat_options.prompt_links;
            session.chat_opacity = self.chat_options.opacity;
            session.chat_scale = self.chat_options.scale;
            session.chat_width = self.chat_options.width;
            session.chat_height_focused = self.chat_options.focused_height;
            session.chat_height_unfocused = self.chat_options.unfocused_height;
            session.shaders_active = self.shaders.enabled();
            session.shader_time_counter = self.elapsed_secs as f32;
            let prev_adv_tooltips = session.advanced_tooltips;

            let effective_input = scripted_input_owned.as_ref().unwrap_or(input);
            if effective_input.escape_pressed || session.is_pause_menu_open() {
                let accent = self.session_input.overlay.store.accent_rgba(1.);
                session.pause_style = self.night_menu.style_for(self.session_input.overlay.store.prefs.menu_style, accent);
            }
            session.update_with_app_state_into(
                world,
                camera,
                effective_input,
                delta_secs,
                fps,
                &mut self.session_input,
                &self.live_keybinds,
                self.controls_state.invert_mouse,
                effective_unicode,
                self.vanilla_options.reduced_debug_info,
                self.vanilla_options.render_distance,
                self.vanilla_options.entity_shadows,
                frame_extras,
            );
            if session.advanced_tooltips != prev_adv_tooltips {
                self.vanilla_options.advanced_item_tooltips = session.advanced_tooltips;
                save_options(&self.vanilla_options);
            }
            let distance_delta = std::mem::take(&mut self.session_input.f3_render_distance_delta);
            if distance_delta != 0
                && let Some(render_distance) = preferences::adjust_render_distance(
                    &mut self.video_settings,
                    &mut self.vanilla_options,
                    distance_delta,
                )
            {
                save_options(&self.vanilla_options);
                let settings = preferences::live_settings_packet(
                    &self.vanilla_options,
                    &self.video_settings,
                    &self.chat_options,
                    &self.skin_state,
                );
                session.join_client_settings_configured = true;
                Self::publish_client_settings(session, settings);
                session.chat.push_json(
                    &format!("{{\"text\":\"Render Distance: {render_distance} chunks\"}}"),
                    session.tick_count,
                );
            }
            if self.session_input.f3_toggle_pause_on_lost_focus {
                self.session_input.f3_toggle_pause_on_lost_focus = false;
                self.vanilla_options.pause_on_lost_focus = !self.vanilla_options.pause_on_lost_focus;
                save_options(&self.vanilla_options);
                let state_lbl = if self.vanilla_options.pause_on_lost_focus {
                    "enabled"
                } else {
                    "disabled"
                };
                session.chat.push_json(
                    &format!("{{\"text\":\"Pause on lost focus: {state_lbl}\"}}"),
                    session.tick_count,
                );
            }
            if self.session_input.f3_reload_sounds || self.session_input.f3_reload_resources {
                // Exact vanilla `Minecraft.java:1462-1464, 1481-1483`: both `F3+S` and `F3+T`
                // call `refreshResources()`, reloading BOTH resource pack assets/chunks AND sounds!
                self.session_input.f3_reload_sounds = false;
                self.session_input.f3_reload_resources = false;
                let pack_paths = resources::pack_paths(self.active_server_pack.as_ref(), &self.selected_resource_packs);
                self.menu_audio.reload_resource_pack_sounds(&pack_paths);
                session.audio.reload_resource_pack_sounds(&pack_paths);
                self.pending_reload_packs = Some(pack_paths);
                self.pending_reload_all_chunks = true;
            }
            let mut shader_reload_dimension: Option<i8> = None;
            if self.session_input.f3_reload_shaders {
                self.session_input.f3_reload_shaders = false;
                shader_reload_dimension = Some(session.dimension as i8);
            }
            if let Some(shot_path) = scripted_shot {
                frame_extras.take_screenshot = true;
                frame_extras.screenshot_path = Some(shot_path);
            }
            if scripted_quit {
                frame_extras.quit_requested = true;
            }
            if session.pending_send_client_settings {
                session.pending_send_client_settings = false;
                let settings = preferences::live_settings_packet(
                    &self.vanilla_options,
                    &self.video_settings,
                    &self.chat_options,
                    &self.skin_state,
                );
                session.self_skin_parts = settings.displayed_skin_parts;
                session.advanced_tooltips = self.vanilla_options.advanced_item_tooltips;
                session.chat_links = self.chat_options.web_links;
                session.chat_links_prompt = self.chat_options.prompt_links;
                session.client.set_join_client_settings(Some(settings.clone()));
                if !session.join_client_settings_configured {
                    session.join_client_settings_configured = true;
                    let _ = session.client.send(settings.to_packet());
                }
            }
            if let Some(updated_mode) = session.pending_server_pack_mode_update.take()
                && let Some(idx) = self.active_server_list_index
                && let Err(error) = self.server_list.apply(ServerEdit::PackPolicy {
                    index: idx,
                    accept_textures: Self::saved_pack_policy(updated_mode),
                })
            {
                log::error!("Could not save server resource pack preference: {error}");
                session.push_chat_json_vanilla(
                    r#"{"text":"Resource pack preference not saved. Check servers.dat.","color":"gold"}"#,
                );
            }
            if let Some(server_pack) = session.take_pending_server_pack_apply() {
                self.active_server_pack = Some(server_pack);
                let paths = resources::pack_paths(self.active_server_pack.as_ref(), &self.selected_resource_packs);
                self.pending_reload_packs = Some(paths);
                self.pending_reload_all_chunks = true;
            }
            if let Some(server) = &self.integrated_server {
                let paused = session.is_pause_menu_open() && !session.lan_open;
                server.set_paused(paused);
                if paused {
                    session.audio.pause_all();
                } else {
                    session.audio.resume_all();
                }
            }
            if session.open_share_to_lan_requested {
                session.open_share_to_lan_requested = false;
                self.settings_view.capture(frame_extras);
                let old_mode = std::mem::replace(&mut self.mode, AppMode::MainMenu);
                if let AppMode::InGame(session) = old_mode {
                    self.mode = AppMode::ShareToLan {
                        state: ShareToLanState::default(),
                        return_session: session,
                    };
                }
                frame_extras.screen_open = true;
            } else if session.open_options_requested {
                session.open_options_requested = false;
                self.settings_view.capture(frame_extras);
                let old_mode = std::mem::replace(&mut self.mode, AppMode::Options { return_session: None });
                if let AppMode::InGame(session) = old_mode {
                    self.mode = AppMode::Options {
                        return_session: Some(session),
                    };
                }
                frame_extras.screen_open = true;
            } else if (frame_extras.quit_requested || !session.is_connected()) && !scripted_quit {
                // Return cleanly to Disconnect screen (on S40 or abrupt TCP drop) or Main Menu
                // WITHOUT flashing the dead session's 3D world/entities/HUD for 1 frame!
                let disc_reason = session.disconnect_reason.take().or_else(|| {
                    if !session.is_connected() && !frame_extras.quit_requested {
                        Some("Connection Lost".to_owned())
                    } else {
                        None
                    }
                });
                if session.self_has_custom_skin {
                    self.night_menu.remember_player(&session.self_uuid, &session.skin_cache);
                }
                let from_singleplayer = session.is_singleplayer;
                let delete_world = session.delete_world_requested;
                session.delete_world_requested = false;
                world.unload_all_chunks();
                self.shutdown_integrated_server();
                if delete_world {
                    if let Some(world_dir) = self.active_singleplayer_world_dir.take() {
                        delete_world_folder(&world_dir);
                        self.discovered_worlds = discover_saved_worlds();
                    }
                } else {
                    self.active_singleplayer_world_dir = None;
                }
                self.mode = AppMode::after_disconnect(disc_reason, from_singleplayer);
                *frame_extras = if matches!(self.mode, AppMode::Disconnected { .. }) {
                    // Ignore the click that closed the session on the first frame.
                    self.settings_frame(
                        world,
                        &FrameInput::default(),
                        res,
                        camera,
                        valkyria_ui::options_view::Page::Disconnected,
                        &mut pending_clipboard,
                    )
                } else {
                    self.night_title(world, res, input)
                };
            }
            if let Some(dimension) = shader_reload_dimension {
                self.reload_shader_pack(dimension);
            }
        } else if let Some((page, _)) = self.mode.settings() {
            if live_settings {
                self.paint_settings(world, input, res, page, &mut pending_clipboard, frame_extras);
            } else {
                *frame_extras = self.settings_frame(world, input, res, camera, page, &mut pending_clipboard);
            }
        } else {
            *frame_extras = self.update_menu_mode_into(world, input, res, &mut pending_clipboard);
        }

        // Shared renderer controls applied cleanly across ALL modes (both menus AND InGame!)
        frame_extras.vsync = Some(self.video_settings.enable_vsync);
        frame_extras.set_world_fxaa(self.video_settings.anti_aliasing && !matches!(self.mode, AppMode::MainMenu));
        frame_extras.exclusive_fullscreen = self
            .session_input
            .overlay
            .store
            .profile()
            .get(valkyria_ui::overlay_state::ModId::Exclusive)
            .enabled;
        frame_extras.gui_scale = Some(self.video_settings.gui_scale);
        let zoom_divisor = self.session_input.overlay.zoom_current.max(1.0).sqrt();
        let zoom_sensitivity = if zoom_divisor > 1. {
            self.session_input
                .overlay
                .store
                .profile()
                .get(valkyria_ui::overlay_state::ModId::Zoom)
                .val(valkyria_ui::details::Field::Sensitivity) as f32
                * 0.01
        } else {
            1.
        };
        frame_extras.mouse_sensitivity =
            Some((self.controls_state.sensitivity * zoom_sensitivity / zoom_divisor).clamp(0.02, 1.0));
        frame_extras.fancy_leaves = Some(self.video_settings.fancy_graphics);
        frame_extras.ao_enabled = Some(self.video_settings.ambient_occlusion > 0);
        frame_extras.mipmap_levels = Some(self.vanilla_options.mipmap_levels as u32);
        frame_extras.block_alternatives = Some(self.vanilla_options.allow_block_alternatives);
        if frame_extras.reload_resource_packs.is_some() || self.pending_reload_packs.is_some() {
            frame_extras.active_lang = Some(self.vanilla_options.lang.clone());
        }
        frame_extras.clouds_off = self.vanilla_options.effective_cloud_mode() == CloudMode::Off;
        frame_extras.max_fps = Some(self.vanilla_options.max_fps);
        if frame_extras.set_clipboard.is_none() {
            frame_extras.set_clipboard = pending_clipboard;
        }
        if frame_extras.keybind_overrides.is_none() {
            frame_extras.keybind_overrides = self.pending_keybinds.take();
        }
        // Unload any active `S48` server resource pack cleanly once disconnected from the server
        if self.active_server_pack.is_some() && !self.has_live_session() {
            self.active_server_pack = None;
            self.pending_reload_packs = Some(self.resolve_user_pack_paths());
        }
        if frame_extras.reload_resource_packs.is_none() {
            frame_extras.reload_resource_packs = self.pending_reload_packs.take();
        }
        self.night_menu.prepare_pack_reload(frame_extras);
        if frame_extras.reload_resource_packs.is_some()
            && let AppMode::InGame(ref session) = self.mode
        {
            session.invalidate_gpu_nametags();
        }
        self.send_pending_shaders(frame_extras);
        let overlay=&self.session_input.overlay;
        if let Some(scene) = valkyria_ui::overlay_ui::native_preview_scene(overlay) {
            let key=valkyria_ui::overlay_ui::NATIVE_SCENES[scene];
            if self.uploaded_ui_icon_keys.insert(key) {
                frame_extras.keyed_ui_icon_uploads.push(crate::night_menu::native_backdrop(scene));
            }
        }
        if !self.pending_ui_icon_uploads.is_empty() {
            frame_extras
                .keyed_ui_icon_uploads
                .extend(std::mem::take(&mut self.pending_ui_icon_uploads));
        }
        if matches!(self.mode, AppMode::InGame(_)) && self.pending_reload_all_chunks {
            frame_extras.reload_all_chunks = true;
            self.pending_reload_all_chunks = false;
        }
        // F11 Fullscreen toggle + VideoSettings Fullscreen toggle (works in menus & InGame!)
        if input.f11_pressed {
            self.window_fullscreen = !self.window_fullscreen;
            self.video_settings.fullscreen = self.window_fullscreen;
            self.persist_options();
            frame_extras.toggle_fullscreen = true;
        } else if self.video_settings.fullscreen != self.window_fullscreen {
            self.window_fullscreen = self.video_settings.fullscreen;
            frame_extras.toggle_fullscreen = true;
        } else {
            frame_extras.toggle_fullscreen = false;
        }
        // In-game F2 requests are queued by the session and receive a render-thread reply.
        if !is_in_game_before && input.f2_pressed && !frame_extras.take_screenshot {
            let shot_path = valkyria_render::client_extras::vanilla_screenshot_filename(&crate::paths().screenshots);
            frame_extras.take_screenshot = true;
            frame_extras.screenshot_path = Some(shot_path);
        }

        // Time inside a menu is independent of the session clock. Finish
        // pending profile writes before the next connection resets that clock.
        if is_in_game_before && !matches!(self.mode, AppMode::InGame(_)) {
            let state = &mut self.session_input;
            state.overlay.maybe_flush_save(&state.overlay_path, self.elapsed_secs, true);
        }

        if !frame_extras.quit_requested {
            self.pace_frame_rate();
        }
    }

    fn account_name(&self) -> Option<&str> {
        Some(
            self.online_session
                .as_ref()
                .map_or(self.username.as_str(), |s| s.username.as_str()),
        )
    }

    fn perf_context(&self) -> String {
        match &self.mode {
            AppMode::InGame(session) => session.perf_context(),
            AppMode::MainMenu => "Main Menu | Singleplayer (Native Rust) or Multiplayer".to_owned(),
            AppMode::SelectWorld(_) => "Singleplayer — Select World (saves/ Anvil)".to_owned(),
            AppMode::ConfirmDeleteWorld { .. } => "Confirm Delete World".to_owned(),
            AppMode::CreateWorld(_) => "Singleplayer — Create New World".to_owned(),
            AppMode::RenameWorld { .. } => "Rename World".to_owned(),
            AppMode::CreateFlatWorld { .. } => "Superflat Customization".to_owned(),
            AppMode::CustomizeWorld { .. } => "Customize World Settings".to_owned(),
            AppMode::Multiplayer => "Multiplayer Server List (servers.dat)".to_owned(),
            AppMode::ConfirmDeleteServer { .. } => "Confirm Delete Server".to_owned(),
            AppMode::AddServer { .. } => "Edit Server Info".to_owned(),
            AppMode::DirectConnect(_) => "Direct Connect (Protocol 47)".to_owned(),
            AppMode::Connecting { host, port, .. } => format!("Connecting to {host}:{port}..."),
            AppMode::Disconnected { .. } => "Disconnected".to_owned(),
            AppMode::ShareToLan { .. } => "LAN World Settings".to_owned(),
            AppMode::SkinCustomization { .. } => "Skin Customization".to_owned(),
            AppMode::ChatOptions { .. } => "Chat Settings".to_owned(),
            AppMode::Options { .. } => format!(
                "Options (V=Video K=Controls M=Sounds R=Packs L=Lang S=Skin C=Chat) | FOV: {:.0}°",
                self.fov_deg
            ),
            AppMode::VideoSettings { .. } => "Video Settings (16 Vanilla Options)".to_owned(),
            AppMode::Shaders { .. } => "Shaders (OptiFine / Iris Vulkan)".to_owned(),
            AppMode::ShaderOptions { state, .. } => {
                format!("Shader Options — {}", state.pack_display_name)
            }
            AppMode::Controls { .. } => "Controls (33 Vanilla Keybinds)".to_owned(),
            AppMode::Sounds { .. } => "Music & Sounds".to_owned(),
            AppMode::ResourcePacks { .. } => "Resource Packs (resourcepacks/)".to_owned(),
            AppMode::Language { state, .. } => {
                format!("Language ({} Languages)", state.languages.len())
            }
        }
    }

    fn lightmap_params(&self) -> Option<valkyria_render::LightmapParams> {
        match &self.mode {
            AppMode::MainMenu => Some(self.night_menu.lightmap()),
            AppMode::InGame(session) => Some(session.current_lightmap_params()),
            _ => self.mode.settings().map(|(_, session)| match session {
                Some(session) => session.current_lightmap_params(),
                None => self.night_menu.lightmap(),
            }),
        }
    }

    fn on_shader_pack_result(&mut self, result: valkyria_render::shaderpack::ShaderPackUpdate) {
        self.finish_shader_pack(result);
    }

    fn on_resources_reloaded(&mut self, snapshot: &valkyria_assets::reload_snapshot::ResourceReloadSnapshot) {
        self.reload_resources(snapshot);
    }
}
