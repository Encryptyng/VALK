//! Startup settings, account selection and initial controller state.

use super::{
    AppMode, CaptureShotsScript, ValkyriaAppController, SessionInputState, apply_video_settings_to_session,
    client_settings_from_vanilla_options, language_infos_to_ui,
};
use crate::item_icons::set_active_biome_colormaps;
use crate::session::GameSession;
use crate::singleplayer_sim::{discover_saved_worlds, load_or_init_options};
use valkyria_assets::BlockAtlas;
use valkyria_assets::block_icons::BlockIconAtlas;
use valkyria_assets::extra_textures::load_biome_colormaps_from_pack_stack;
use valkyria_assets::i18n::{I18n, discover_languages_with_assets_dir};
use valkyria_audio::MusicTicker;
use valkyria_audio::live_engine::LiveSoundEngine;
use valkyria_auth::AccountSession;
use valkyria_auth::live_oauth::AccountStore;
use valkyria_launcher::game_profile::parse_server_address;
use valkyria_launcher::servers_dat::ServerListFile;
use valkyria_protocol::LanServerDetector;
use valkyria_protocol::server_pinger::AsyncServerPinger;
use valkyria_render::LiveKeyBindings;
use valkyria_settings::CloudMode;
use valkyria_ui::extra_menus::{ChatOptionsState, ChatVisibility, SkinCustomizationState};
use valkyria_ui::menus::is_minceraft_easter_egg;
use valkyria_ui::modern_font::{ModernFontAtlas, PINNED_MODERN_FONT_ATLAS_KEY};
use valkyria_ui::overlay_state::OverlayRuntime;
use valkyria_ui::settings_screens::{ControlsScreenState, VideoSettingsValues};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// Attempts to load an unexpired online Minecraft account from `.local/auth_cache.json`,
/// optionally selecting a specific canonical/dashless UUID (`--account <uuid>`).
/// If the cached token is expired and a refresh token is present, silently refreshes it and
/// persists the updated store back to `.local/auth_cache.json`.
pub(crate) fn load_saved_online_session(account_uuid: Option<&str>) -> Option<AccountSession> {
    let mut store = AccountStore::load_default().ok()?;
    let account = match account_uuid {
        Some(uuid) => store.account_by_uuid(uuid)?.clone(),
        None => store.active_account()?.clone(),
    };
    if !account.is_expired() {
        return account.to_account_session().ok();
    }
    if account.refresh_token.as_deref().is_some_and(|t| !t.is_empty()) {
        log::info!(
            "Cached online account '{}' is expired; attempting silent Microsoft token refresh...",
            account.username
        );
        let client = valkyria_auth::live_oauth::LiveAuthClient::for_provider(
            &account.provider,
            valkyria_auth::live_oauth::CurlHttpTransport::default(),
        );
        match client.refresh_account_at(
            &account,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        ) {
            Ok(refreshed) => {
                let session = refreshed.to_account_session().ok();
                let _ = store.upsert_account(refreshed);
                let _ = store.save_default();
                return session;
            }
            Err(e) => {
                log::warn!(
                    "Silent refresh for '{}' failed ({e}); sign in again",
                    account.username
                );
            }
        }
    } else {
        log::warn!(
            "Cached online account '{}' in .local/auth_cache.json is expired; sign in again",
            account.username
        );
    }
    None
}

impl ValkyriaAppController {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        start_connect: Option<(String, u16)>,
        client_jar_path: PathBuf,
        username: String,
        online_session: Option<AccountSession>,
        block_atlas: Arc<BlockAtlas>,
        item_atlas: Arc<BlockAtlas>,
        block_icon_atlas: Arc<BlockIconAtlas>,
        capture_dir: Option<PathBuf>,
        splash_text: String,
    ) -> Self {
        let mut menu_audio = LiveSoundEngine::from_assets_dir_or_fallback(crate::paths().assets.as_path(), "1.8", 44_100);
        let _ = menu_audio.start_live_output();

        let server_list = ServerListFile::open(&crate::paths().servers);
        let selected_server = if server_list.entries().is_empty() {
            None
        } else {
            Some(0)
        };

        let vanilla_options = load_or_init_options();
        let (fallback_host, fallback_port) = if !vanilla_options.last_server.trim().is_empty() {
            parse_server_address(&vanilla_options.last_server).unwrap_or_else(|_| ("127.0.0.1".to_owned(), 25565))
        } else {
            ("127.0.0.1".to_owned(), 25565)
        };

        let initial_client_settings = client_settings_from_vanilla_options(&vanilla_options);
        let (mode, default_host, default_port, status_banner) = if let Some((host, port)) = start_connect {
            match GameSession::connect_with_settings(
                &host,
                port,
                &username,
                Some(initial_client_settings),
                Arc::clone(&block_atlas),
                Arc::clone(&item_atlas),
                Arc::clone(&block_icon_atlas),
            ) {
                Ok(mut session) => {
                    session.client_jar_path = client_jar_path.clone();
                    session.advanced_tooltips = vanilla_options.advanced_item_tooltips;
                    session.connected_server_host = host.clone();
                    (AppMode::InGame(Box::new(session)), host, port, None)
                }
                Err(e) => {
                    log::error!("Initial connect failed: {}", e);
                    (AppMode::MainMenu, host, port, Some(e))
                }
            }
        } else {
            (AppMode::MainMenu, fallback_host, fallback_port, None)
        };

        let fov_deg = vanilla_options.fov_degrees();
        let video_settings = VideoSettingsValues {
            fancy_graphics: vanilla_options.fancy_graphics,
            render_distance: vanilla_options.render_distance,
            ambient_occlusion: vanilla_options.ao.min(2),
            max_framerate: vanilla_options.max_fps.min(260) as u16,
            anaglyph: vanilla_options.anaglyph_3d,
            view_bobbing: vanilla_options.bob_view,
            gui_scale: vanilla_options.gui_scale,
            gamma: vanilla_options.gamma,
            clouds: match vanilla_options.render_clouds {
                CloudMode::Off => 0,
                CloudMode::Fast => 1,
                CloudMode::Fancy => 2,
            },
            particles: vanilla_options.particles.min(2),
            fullscreen: vanilla_options.fullscreen,
            enable_vsync: vanilla_options.enable_vsync,
            mipmap_levels: vanilla_options.mipmap_levels.min(4),
            block_alternatives: vanilla_options.allow_block_alternatives,
            use_vbo: vanilla_options.use_vbo,
            entity_shadows: vanilla_options.entity_shadows,
            anti_aliasing: vanilla_options.anti_aliasing,
        };

        let mut controls_state = ControlsScreenState::default();
        controls_state.sensitivity = vanilla_options.mouse_sensitivity;
        controls_state.invert_mouse = vanilla_options.invert_y_mouse;
        controls_state.touchscreen = vanilla_options.touchscreen;
        for binding in &mut controls_state.keybinds {
            if let Some(&saved_code) = vanilla_options.key_bindings.get(binding.id) {
                binding.key_code = saved_code;
            }
        }

        let sound_settings = super::preferences::load_sound_settings(&vanilla_options);

        let skin_state = SkinCustomizationState::from_bitmask(vanilla_options.model_parts_bitmask());
        let chat_options = ChatOptionsState {
            visibility: match vanilla_options.chat_visibility {
                1 => ChatVisibility::System,
                2 => ChatVisibility::Hidden,
                _ => ChatVisibility::Full,
            },
            colors: vanilla_options.chat_colors,
            web_links: vanilla_options.chat_links,
            opacity: vanilla_options.chat_opacity,
            prompt_links: vanilla_options.chat_links_prompt,
            scale: vanilla_options.chat_scale,
            focused_height: vanilla_options.chat_height_focused,
            unfocused_height: vanilla_options.chat_height_unfocused,
            width: vanilla_options.chat_width,
            reduced_debug_info: vanilla_options.reduced_debug_info,
        };

        // Restore selected resource packs from options.txt (stored lowest->highest priority, UI uses highest->lowest).
        // Startup already loaded these packs into the unified ResourceReloadSnapshot, so no duplicate frame-1 reload is needed!
        let mut selected_resource_packs = vanilla_options.resource_packs.clone();
        selected_resource_packs.reverse();
        let pending_reload_packs: Option<Vec<PathBuf>> = None;

        let discovered_worlds = discover_saved_worlds();
        let lang_code_init = vanilla_options.lang.clone();
        let assets_dir_init = crate::paths().assets.as_path();
        let assets_opt_init = assets_dir_init.exists().then_some(assets_dir_init);
        let startup_stack = valkyria_assets::resource_packs::ResourcePackSource::open(&client_jar_path)
            .ok()
            .map(|base_src| {
                let mut stack = valkyria_assets::resource_packs::ResourcePackStack::new(base_src);
                let pack_dir = &crate::paths().packs;
                for name in &selected_resource_packs {
                    if let Some(p) = valkyria_settings::options::resolve_resource_pack_path(pack_dir, name)
                        && let Ok(ov) = valkyria_assets::resource_packs::ResourcePackSource::open(&p)
                    {
                        stack.push_lowest_overlay(ov);
                    }
                }
                stack
            });
        let available_languages = startup_stack
            .as_ref()
            .map(|stack| language_infos_to_ui(&discover_languages_with_assets_dir(stack, assets_opt_init)))
            .unwrap_or_default();
        let active_biome_colormaps = startup_stack.as_ref().map(load_biome_colormaps_from_pack_stack);
        if let Some(ref cm) = active_biome_colormaps {
            set_active_biome_colormaps(Some(cm.clone()));
        }
        let i18n = I18n::load_language(
            &client_jar_path,
            Some(crate::paths().assets.as_path()),
            startup_stack.as_ref(),
            &lang_code_init,
        );

        let mut app = Self {
            mode,
            client_jar_path,
            username,
            default_host,
            default_port,
            block_atlas,
            item_atlas,
            block_icon_atlas,
            pack_overlays: crate::session::PackOverlays {
                biome_colormaps: active_biome_colormaps,
                ..Default::default()
            },
            available_languages,
            active_server_list_index: None,
            active_server_pack: None,
            default_pack_icon_key: None,
            pending_ui_icon_uploads: Vec::new(),
            uploaded_ui_icon_keys: HashSet::new(),
            capture_script: capture_dir.map(|out_dir| CaptureShotsScript {
                out_dir,
                ready_frames: 0,
                stage: 0,
            }),
            server_list,
            server_pinger: AsyncServerPinger::new(),
            lan_detector: LanServerDetector::start(),
            selected_server,
            multiplayer_scroll: 0,
            mp_last_click_row: None,
            mp_last_click_time: f64::NEG_INFINITY,
            discovered_worlds,
            integrated_server: None,
            active_singleplayer_world_dir: None,
            vanilla_options,
            fov_deg,
            video_settings,
            controls_state,
            sound_settings,
            selected_resource_packs,
            menu_audio,
            menu_music_ticker: MusicTicker::new(),
            menu_tick_accum: 0.0,
            i18n,
            live_keybinds: LiveKeyBindings::default(),
            pending_keybinds: None,
            pending_reload_packs,
            pending_reload_all_chunks: false,
            shaders: super::shaders::ShaderPacks::new(),
            window_fullscreen: false,
            active_drag: None,
            presence: valkyria_launcher::presence::Presence::game(),
            session_input: SessionInputState::default(),
            settings_view: Default::default(),
            night_menu: crate::night_menu::NightMenu::load(),
            splash_text,
            minceraft_logo: {
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0);
                let mut x = nanos.wrapping_add(0x9E37_79B9_7F4A_7C15);
                x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                x ^= x >> 31;
                let roll = ((x >> 11) as f64) * (1.0 / ((1u64 << 53) as f64));
                is_minceraft_easter_egg(roll)
            },
            skin_state,
            chat_options,
            elapsed_secs: 0.0,
            last_frame_paced: Instant::now(),
            online_session,
            status_banner,
        };
        app.sync_live_keybinds_from_controls();
        valkyria_ui::i18n_bridge::set_ui_translations(app.i18n.entries().clone());
        app.initialize_shaders();
        app.sync_force_unicode_font();
        // Initialize native PvP Overlay runtime + upload smooth Modern sans-serif font atlas
        let overlay_path = crate::paths().valk.join("overlay_profiles.json");
        app.session_input.overlay = OverlayRuntime::load(&overlay_path);
        #[cfg(windows)]
        {
            use valkyria_launcher::ram::Limit;
            use valkyria_ui::overlay_ui::RamEditor;
            let mut editor = RamEditor::default();
            match Limit::load(&crate::paths().valk).and_then(|limit| {
                limit.apply_to_game()?;
                Ok(limit.input())
            }) {
                Ok(value) => {
                    if !value.is_empty() { log::info!("Game RAM limit set to {value} GB"); }
                    editor.current = value;
                }
                Err(error) => {
                    log::warn!("Game RAM limit unavailable: {error}");
                    editor.error = Some("Limit unavailable. Using Auto.".into());
                }
            }
            app.session_input.overlay.ram = Some(editor);
        }
        if !overlay_path.exists() && std::env::var_os("VALK_STUDIO_FILE").is_some() {
            app.session_input.overlay.store.prefs.minecraft_text = true;
        }
        app.session_input.overlay_enabled_for_app = true;
        app.session_input.overlay_path = overlay_path;
        if let Some(font_atlas) = ModernFontAtlas::try_load_bundled() {
            let (font_width, font_height) = font_atlas.dimensions();
            app.pending_ui_icon_uploads.push((
                PINNED_MODERN_FONT_ATLAS_KEY,
                font_width,
                font_height,
                font_atlas.rgba().to_vec(),
            ));
            app.uploaded_ui_icon_keys.insert(PINNED_MODERN_FONT_ATLAS_KEY);
            app.session_input.modern_font = Some(Arc::new(font_atlas));
        }
        let session = app.mode.live_session();
        Self::apply_sound_volumes(&app.sound_settings, &mut app.menu_audio, session);
        if let AppMode::InGame(session) = &mut app.mode {
            apply_video_settings_to_session(session, app.fov_deg, &app.video_settings, &app.vanilla_options);
        }
        app
    }
}
