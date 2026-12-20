//! Top-level client controller. See frame for updates, mode for transitions and
//! app_menus for the individual screens.

mod app_options;
mod capture;
mod connection;
mod frame;
mod input;
mod mode;
mod preferences;
mod resources;
mod shaders;
mod startup;

use capture::CaptureShotsScript;
pub(crate) use connection::WorldLaunchParams;
#[cfg(test)]
pub(crate) use frame::frame_cap_sleep_duration;
pub(crate) use input::SessionInputState;
pub(crate) use mode::{ActiveDragControl, AppMode, CreateWorldBundle};
pub(crate) use preferences::{
    apply_video_settings_to_session, client_settings_from_vanilla_options, language_infos_to_ui,
};
pub(crate) use startup::load_saved_online_session;

use crate::singleplayer_sim::{DiscoveredWorld, civil_from_unix_days, discover_saved_worlds};
use valkyria_assets::block_icons::BlockIconAtlas;
use valkyria_assets::i18n::I18n;
use valkyria_assets::BlockAtlas;
use valkyria_audio::MusicTicker;
use valkyria_audio::live_engine::LiveSoundEngine;
use valkyria_auth::AccountSession;
use valkyria_launcher::servers_dat::ServerListFile;
use valkyria_protocol::LanServerDetector;
use valkyria_protocol::server_pinger::AsyncServerPinger;
use valkyria_render::LiveKeyBindings;
use valkyria_server::IntegratedServerHandle;
use valkyria_settings::VanillaOptions;
use valkyria_ui::extra_menus::{ChatOptionsState, SkinCustomizationState};
use valkyria_ui::menus::holiday_splash_override;
use valkyria_ui::resource_pack_and_lang_screens::LanguageEntry;
use valkyria_ui::settings_screens::{ControlsScreenState, SoundSettingsValues, VideoSettingsValues};
use valkyria_ui::world_and_server_screens::SelectWorldState;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

pub(crate) use valkyria_render::sync_font_metrics_from_snapshot;

pub(crate) struct ValkyriaAppController {
    pub(crate) mode: AppMode,
    pub(crate) client_jar_path: PathBuf,
    pub(crate) username: String,
    pub(crate) default_host: String,
    pub(crate) default_port: u16,
    pub(crate) block_atlas: Arc<BlockAtlas>,
    pub(crate) item_atlas: Arc<BlockAtlas>,
    pub(crate) block_icon_atlas: Arc<BlockIconAtlas>,
    pub(crate) pack_overlays: crate::session::PackOverlays,
    pub(crate) available_languages: Vec<LanguageEntry>,
    pub(crate) active_server_list_index: Option<usize>,
    pub(crate) active_server_pack: Option<PathBuf>,
    pub(crate) default_pack_icon_key: Option<u64>,
    pub(crate) pending_ui_icon_uploads: Vec<(u64, u32, u32, Vec<u8>)>,
    pub(crate) uploaded_ui_icon_keys: HashSet<u64>,
    pub(crate) capture_script: Option<CaptureShotsScript>,
    pub(crate) server_list: ServerListFile,
    pub(crate) server_pinger: AsyncServerPinger,
    pub(crate) lan_detector: LanServerDetector,
    pub(crate) selected_server: Option<usize>,
    pub(crate) multiplayer_scroll: i32,
    pub(crate) mp_last_click_row: Option<usize>,
    pub(crate) mp_last_click_time: f64,
    pub(crate) discovered_worlds: Vec<DiscoveredWorld>,
    pub(crate) integrated_server: Option<IntegratedServerHandle>,
    pub(crate) active_singleplayer_world_dir: Option<PathBuf>,
    pub(crate) vanilla_options: VanillaOptions,
    pub(crate) fov_deg: f32,
    pub(crate) video_settings: VideoSettingsValues,
    pub(crate) controls_state: ControlsScreenState,
    pub(crate) sound_settings: SoundSettingsValues,
    pub(crate) selected_resource_packs: Vec<String>,
    pub(crate) menu_audio: LiveSoundEngine,
    pub(crate) menu_music_ticker: MusicTicker,
    pub(crate) menu_tick_accum: f32,
    pub(crate) i18n: I18n,
    pub(crate) live_keybinds: LiveKeyBindings,
    pub(crate) pending_keybinds: Option<LiveKeyBindings>,
    pub(crate) pending_reload_packs: Option<Vec<PathBuf>>,
    pub(crate) pending_reload_all_chunks: bool,
    pub(crate) shaders: shaders::ShaderPacks,
    pub(crate) window_fullscreen: bool,
    pub(crate) active_drag: Option<ActiveDragControl>,
    pub(crate) session_input: SessionInputState,
    presence: Option<valkyria_launcher::presence::Presence>,
    settings_view: app_options::Settings,
    pub(crate) night_menu: crate::night_menu::NightMenu,
    pub(crate) splash_text: String,
    pub(crate) minceraft_logo: bool,
    pub(crate) skin_state: SkinCustomizationState,
    pub(crate) chat_options: ChatOptionsState,
    pub(crate) elapsed_secs: f64,
    pub(crate) last_frame_paced: Instant,
    pub(crate) online_session: Option<AccountSession>,
    pub(crate) status_banner: Option<String>,
}

impl ValkyriaAppController {
    pub(crate) fn has_live_session(&self) -> bool {
        matches!(self.mode, AppMode::InGame(_)) || matches!(self.mode.settings(), Some((_, Some(_))))
    }
    pub(crate) fn open_select_world(&mut self) {
        self.active_drag = None;
        self.discovered_worlds = discover_saved_worlds();
        let entries = self.discovered_worlds.iter().map(|w| w.entry.clone()).collect();
        let mut st = SelectWorldState::new(entries);
        if !self.discovered_worlds.is_empty() {
            st.selected_index = Some(0);
        }
        self.mode = AppMode::SelectWorld(st);
    }
}

impl Drop for ValkyriaAppController {
    fn drop(&mut self) {
        // The last edit may still be inside the normal 250 ms debounce interval.
        if !std::thread::panicking() && self.session_input.overlay_enabled_for_app {
            let input = &mut self.session_input;
            input.overlay.maybe_flush_save(&input.overlay_path, self.elapsed_secs, true);
        }
    }
}

pub(crate) fn current_utc_month_day() -> (u32, u32) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (_, month, day) = civil_from_unix_days(secs.div_euclid(86_400));
    (month, day)
}

pub(crate) fn effective_main_menu_splash(base_splash: &str) -> &str {
    let (month, day) = current_utc_month_day();
    holiday_splash_override(month, day).unwrap_or(base_splash)
}
