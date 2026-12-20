//! Session construction, initial client settings and connection status.

use crate::session::SessionScreen;
use super::GameSession;
use super::caches::*;
use super::f3_snbt::detect_cpu_brand_string;
use super::render_items::{TAB_HEAD_ALEX_ICON_KEY, TAB_HEAD_STEVE_ICON_KEY, parse_uuid_str};
use super::resources::{load_vanilla_flipbooks, refresh_creative_icons};
use crate::item_icons::active_biome_colormaps;
use valkyria_assets::block_icons::BlockIconAtlas;
use valkyria_assets::extra_entity_textures::load_extra_entity_assets;
use valkyria_assets::skins::{SkinCache, is_slim_default_skin as is_slim_skin};
use valkyria_assets::{BlockAtlas, VanillaAssets};
use valkyria_audio::live_engine::{LiveSoundEngine, MusicTicker};
use valkyria_chat::interactive_chat::TabCompleteController;
use valkyria_chat::{ChatHistory, Scoreboard};
use valkyria_entities::EntityStore;
use valkyria_entities::living_state::ExtendedEntityMap;
use valkyria_inventory::PlayerInventory;
use valkyria_inventory::recipes::RecipeBook189;
use valkyria_models::armor_layers::CapePhysicsState;
use valkyria_particles::ParticlePool;
use valkyria_particles::vanilla_particles::VanillaParticleEngine;
use valkyria_physics::PlayerPhysicsState;
use valkyria_physics::player_sp::{DoubleTapController, PlayerCapabilities, PotionEffects};
use valkyria_physics::projectiles_and_items::UsableItemController;
use valkyria_physics::vehicles::RidingController;
use valkyria_protocol::{ClientSettings, LoginInfo, ProtocolClient};
use valkyria_render::biome_colormaps_to_buffers;
use valkyria_render::camera_fx::CameraFxState;
use valkyria_render::client_extras::ClientUiToggles;
use valkyria_ui::achievements_and_stats::{AchievementToast, ClientStatStore};
use valkyria_ui::containers_ui::{CreativeInventoryState, FurnaceState};
use valkyria_ui::extra_containers_ui::{
    AnvilUiState, BeaconUiState, BrewingUiState, EnchantingUiState, HorseInventoryState, MerchantUiState,
};
use valkyria_ui::tab_and_overlays::TitleOverlayState;
use valkyria_ui::vanilla_hud::VanillaHudHealthTracker;
use valkyria_ui::world_and_server_screens::ServerResourcePackMode;
use valkyria_ui::ChatInputState;
use valkyria_world::BlockBreakTracker;
use valkyria_world::lighting::WeatherState;
use valkyria_world::tile_entity_store::TileEntityStore;
use valkyria_world::world_events::WorldEventRng;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

impl GameSession {
    pub fn connect(
        host: &str,
        port: u16,
        username: &str,
        block_atlas: Arc<BlockAtlas>,
        item_atlas: Arc<BlockAtlas>,
        block_icon_atlas: Arc<BlockIconAtlas>,
    ) -> Result<Self, String> {
        Self::connect_with_settings(host, port, username, None, block_atlas, item_atlas, block_icon_atlas)
    }

    pub fn connect_with_settings(
        host: &str,
        port: u16,
        username: &str,
        initial_settings: Option<ClientSettings>,
        block_atlas: Arc<BlockAtlas>,
        item_atlas: Arc<BlockAtlas>,
        block_icon_atlas: Arc<BlockIconAtlas>,
    ) -> Result<Self, String> {
        let has_settings = initial_settings.is_some();
        let (client, info) = ProtocolClient::connect_offline_with_settings(host, port, username, initial_settings)
            .map_err(|e| format!("failed to connect to {host}:{port}: {e}"))?;
        let mut session =
            Self::connect_with_client(host, port, client, info, block_atlas, item_atlas, block_icon_atlas)?;
        session.join_client_settings_configured = has_settings;
        Ok(session)
    }

    pub fn connect_with_client(
        host: &str,
        port: u16,
        client: ProtocolClient,
        info: LoginInfo,
        block_atlas: Arc<BlockAtlas>,
        item_atlas: Arc<BlockAtlas>,
        block_icon_atlas: Arc<BlockIconAtlas>,
    ) -> Result<Self, String> {
        log::info!(
            "Logged in as '{}' (UUID {}) on {}:{}",
            info.username,
            info.uuid,
            host,
            port
        );
        let mut audio =
            LiveSoundEngine::from_assets_dir_or_fallback(&crate::paths().assets, "1.8", 44_100);
        if let Err(e) = audio.start_live_output() {
            log::warn!("Live audio output unavailable (running silent): {}", e);
        }
        let mut creative_state = CreativeInventoryState::default();
        refresh_creative_icons(&mut creative_state, &block_atlas, &item_atlas, &block_icon_atlas);
        let flipbooks = load_vanilla_flipbooks();
        if let Some(ref fb) = flipbooks {
            log::info!("Loaded {} vanilla 1.8.9 animated flipbook sprites", fb.len());
        }
        let (banner_base_rgba, banner_pattern_masks) =
            match load_extra_entity_assets(&crate::paths().jar) {
                Ok(bundle) => {
                    let base = bundle.special_world.banner_base.rgba;
                    let masks: HashMap<String, Vec<u8>> = bundle
                        .banner_patterns
                        .into_iter()
                        .map(|(k, img)| (k, img.into_raw()))
                        .collect();
                    (Some(base), masks)
                }
                Err(_) => (None, HashMap::new()),
            };
        let mut pending_keyed_ui_icon_uploads: Vec<(u64, u32, u32, Vec<u8>)> = Vec::new();
        let mut uploaded_ui_icon_keys: HashSet<u64> = HashSet::new();
        if let Ok(mut assets) = VanillaAssets::open(&crate::paths().jar) {
            for (key, path) in [
                (TAB_HEAD_STEVE_ICON_KEY, "assets/minecraft/textures/entity/steve.png"),
                (TAB_HEAD_ALEX_ICON_KEY, "assets/minecraft/textures/entity/alex.png"),
            ] {
                if let Ok(tex) = assets.load_rgba_texture(path)
                    && tex.width > 0
                    && tex.height > 0
                    && tex.rgba.len() == (tex.width as usize) * (tex.height as usize) * 4
                {
                    uploaded_ui_icon_keys.insert(key);
                    pending_keyed_ui_icon_uploads.push((key, tex.width, tex.height, tex.rgba));
                }
            }
        }
        let init_biome_colormaps = active_biome_colormaps();
        let init_biome_colormap_buffers = init_biome_colormaps.as_ref().and_then(biome_colormaps_to_buffers);
        let init_self_slim_arms = parse_uuid_str(&info.uuid).is_some_and(is_slim_skin);
        Ok(Self {
            host: host.to_owned(),
            port,
            username: info.username,
            self_uuid: info.uuid,
            is_singleplayer: false,
            fog_radius_cache: (i32::MIN, i32::MIN, 0, 32),
            client,
            self_entity_id: 0,
            gamemode: 0,
            dimension: 0,
            has_sky: true,
            level_type: "default".to_owned(),
            time_of_day: 6000,
            do_daylight_cycle: true,
            last_synced_hotbar: 0,
            pending_send_client_settings: false,
            join_client_settings_configured: false,
            chunks_received: 0,
            spawned: false,
            quit_requested: false,
            delete_world_requested: false,
            client_jar_path: crate::paths().jar.clone(),
            disconnect_reason: None,
            open_options_requested: false,
            open_share_to_lan_requested: false,
            lan_open: false,
            advanced_tooltips: false,
            book_screen: None,
            command_block_screen: None,
            win_game_screen: None,
            confirm_link_screen: None,
            spectator: Default::default(),
            skin_cache: SkinCache::new(crate::paths().valk.join("skins")),
            pending_filled_map_rgba: None,
            last_uploaded_map_id: None,
            pending_banner_rgba: None,
            pending_keyed_skin_uploads: Vec::new(),
            pending_keyed_cape_uploads: Vec::new(),
            pending_keyed_banner_uploads: Vec::new(),
            pending_keyed_map_uploads: Vec::new(),
            pending_keyed_ui_icon_uploads,
            uploaded_skin_keys: Default::default(),
            uploaded_cape_keys: Default::default(),
            uploaded_banner_keys: Default::default(),
            uploaded_map_ids: Default::default(),
            uploaded_ui_icon_keys,
            server_pack_rx: None,
            server_pack_gen: 0,
            server_resource_pack_mode: ServerResourcePackMode::Prompt,
            pending_resource_pack_prompt: None,
            pending_server_pack_mode_update: None,
            active_server_pack: None,
            pending_server_pack_apply: None,
            biome_colormaps: init_biome_colormaps,
            biome_colormap_buffers: init_biome_colormap_buffers,
            last_skull_te_count: 0,
            entity_max_health: HashMap::new(),
            entity_horse_jump_strength: HashMap::new(),
            server_brand: None,
            banner_base_rgba,
            banner_pattern_masks,
            last_uploaded_banner_hash: None,
            self_slim_arms: init_self_slim_arms,
            self_has_custom_skin: false,
            self_invisible_flag: false,
            self_skin_parts: 0x7F,
            pending_custom_skin_rgba: None,
            pending_custom_cape_rgba: None,
            self_has_cape: false,
            self_cape_state: CapePhysicsState::at_position([0.0, 80.0, 0.0], 0.0),
            remote_cape_states: HashMap::new(),
            pending_set_clipboard: None,
            clouds_enabled: true,
            particle_setting: 0,
            rain_sound_counter: 0,
            fancy_clouds: true,
            cloud_rgba: valkyria_assets::extra_textures::load_extended_assets(&crate::paths().jar)
                .ok()
                .map(|ext| {
                    let c = ext.environment.clouds;
                    (c.rgba, c.width, c.height)
                }),
            caches: SessionCaches::new(),
            pause_style: None,
            entity_nbt: HashMap::new(),
            leashed_entities: HashMap::new(),
            local_fishing_bobber_id: None,
            saddled_pigs: HashSet::new(),
            golem_rose_ticks: HashMap::new(),
            sleeping: false,
            sleep_ticks: 0,
            sleep_bed_pos: None,
            prev_vignette_brightness: 1.0,
            difficulty: 2,
            air_ticks: 300,
            eye_in_water: false,
            music_ticker: MusicTicker::new(),
            camera_entity_id: None,
            client_maps: HashMap::new(),
            end_portals: HashSet::new(),
            end_portals_version: 0,
            physics: PlayerPhysicsState::new(0.0, 80.0, 0.0, 0.0, 0.0),
            capabilities: PlayerCapabilities::default(),
            potions: PotionEffects::new(),
            double_tap: DoubleTapController::new(),
            camera_fx: CameraFxState::default(),
            weather: WeatherState::new(),
            recipes: RecipeBook189::new(),
            entities: EntityStore::new(),
            extended_entities: ExtendedEntityMap::new(),
            tile_entities: TileEntityStore::new(),
            vanilla_particles: VanillaParticleEngine::new(),
            audio,
            creative_state,
            furnace_state: FurnaceState::default(),
            anvil_state: AnvilUiState::default(),
            enchanting_state: EnchantingUiState::default(),
            brewing_state: BrewingUiState::default(),
            beacon_state: BeaconUiState::default(),
            beacon_beam_scale: HashMap::new(),
            merchant_state: MerchantUiState::default(),
            horse_state: HorseInventoryState::default(),
            f3_debug_open: false,
            ui_toggles: ClientUiToggles::default(),
            flipbooks,
            pending_block_atlas_updates: Vec::new(),
            pending_item_atlas_updates: Vec::new(),
            world_event_rng: WorldEventRng::new(0x1890_5EED),
            usable_items: UsableItemController::new(),
            riding: RidingController::new(0),
            local_boat_physics: None,
            defer_gui_packets: false,
            pending_gui_packets: Vec::new(),
            stats_store: ClientStatStore::new(),
            achievement_toast: AchievementToast::new(),
            achievements_screen: None,
            stats_screen: None,
            sign_editor: None,
            tab_complete: TabCompleteController::new(),
            world_border: Default::default(),
            spawn_pos: [0.0, 64.0, 0.0],
            equip_progress: 0.0,
            prev_equip_progress: 0.0,
            item_to_render: None,
            equipped_item_slot: -1,
            hotbar_pop_ticks: [0; 9],
            highlighting_item_stack: None,
            stats_initialized: false,
            base_fov_deg: 70.0,
            gui_scale_setting: 0,
            gamma_setting: 0.5,
            connected_server_host: String::new(),
            overlay_open: false,
            overlay_fullbright: false,
            item_physics: Default::default(),
            visuals: Default::default(),
            extras: Default::default(),
            tuning: Default::default(),
            overlay_hide_vanilla_crosshair: false,
            overlay_hide_scoreboard_numbers: false,
            overlay_hide_scoreboard: false,
            overlay_last_reach_blocks: 0.0,
            overlay_last_reach_secs: -100.0,
            overlay_combo_count: 0,
            overlay_combo_target: None,
            shaders_active: false,
            shader_wetness: 0.0,
            shader_time_counter: 0.0,
            torch_flicker: valkyria_render::TorchFlickerState::default(),
            last_lightning_bolt_ticks: 0,
            boss_darken_sky: 0.0,
            prev_boss_darken_sky: 0.0,
            fog_color_1: 1.0,
            fog_color_2: 1.0,
            last_render_distance: 8,
            render_arm_pitch: 0.0,
            prev_render_arm_pitch: 0.0,
            render_arm_yaw: 0.0,
            prev_render_arm_yaw: 0.0,
            render_arm_initialized: false,
            mob_appearance_age: None,
            pickup_fx: Vec::new(),
            step_dist_accum: 0.0,
            prev_in_water: false,
            swim_dist_accum: 0.0,
            ladder_dist_accum: 0.0,
            left_click_counter: 0,
            right_click_delay: 0,
            creative_scrolling: false,
            container_drag: None,
            last_inv_click_time: -10.0,
            last_inv_click_slot: -1,
            last_inv_click_button: 0,
            shift_clicked_slot: None,
            creeper_swell_ticks: HashMap::new(),
            guardian_beam_ticks: HashMap::new(),
            player_names: HashMap::new(),
            tab_players: HashMap::new(),
            tab_header: None,
            tab_footer: None,
            titles: TitleOverlayState::default(),
            on_fire: false,
            fire_ticks: -20,
            time_in_portal: 0.0,
            prev_time_in_portal: 0.0,
            time_until_portal: 0,
            has_valid_health: false,
            self_attack_damage_attr: None,
            dead_screen: false,
            death_screen_ticks: 0,
            death_message: None,
            inventory: PlayerInventory::new(),
            scoreboard: Scoreboard::new(),
            chat: ChatHistory::new(),
            mining: BlockBreakTracker::new(),
            remote_cracks: HashMap::new(),
            particles: ParticlePool::new(),
            swing_ticks: 0,
            swing_in_progress: false,
            prev_swing_progress: 0.0,
            swing_progress: 0.0,
            is_blocking_sword: false,
            self_render_yaw_offset: 0.0,
            self_prev_render_yaw_offset: 0.0,
            self_limb_swing: 0.0,
            self_limb_swing_amount: 0.0,
            self_prev_limb_swing_amount: 0.0,
            flipbook_item_sync_needed: true,
            screen: SessionScreen::None,
            chat_input: ChatInputState::new(),
            elapsed_secs: 0.0,
            block_atlas,
            item_atlas,
            block_icon_atlas,
            cpu_brand: detect_cpu_brand_string(),
            health: 20.0,
            max_health: 20.0,
            food: 20,
            food_saturation: 5.0,
            absorption_hearts: 0.0,
            is_hardcore: false,
            server_reduced_debug: false,
            op_level: 0,
            compression_threshold: -1,
            on_ladder_cached: false,
            record_is_playing: false,
            health_tracker: VanillaHudHealthTracker::default(),
            hurt_resistant_time: 0,
            heart_blinking: false,
            last_player_health_int: 20,
            xp_bar: 0.0,
            xp_level: 0,
            tick_count: 0,
            tick_accum: 0.0,
            chat_visibility: 0,
            chat_colors: true,
            chat_links: true,
            chat_links_prompt: true,
            chat_opacity: 1.0,
            chat_scale: 1.0,
            chat_width: 1.0,
            chat_height_focused: 1.0,
            chat_height_unfocused: 0.44366196,
        })
    }

    /// Returns the local player's live ping in milliseconds from `tab_players` (`0` in singleplayer).
    pub fn local_ping_ms(&self) -> i32 {
        if self.is_singleplayer {
            return 0;
        }
        if let Some(local_uuid) = parse_uuid_str(&self.self_uuid)
            && let Some(tp) = self.tab_players.get(&local_uuid)
        {
            return tp.ping_ms.max(0);
        }
        self.tab_players
            .values()
            .find(|tp| tp.name.eq_ignore_ascii_case(&self.username))
            .map(|tp| tp.ping_ms.max(0))
            .unwrap_or(0)
    }

    /// Returns whether the underlying TCP connection to the server is still alive.
    pub fn is_connected(&self) -> bool {
        self.client.is_connected()
    }

    pub fn is_spawned(&self) -> bool {
        self.spawned
    }
}
