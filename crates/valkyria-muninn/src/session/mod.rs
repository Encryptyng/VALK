//! Live play session shared by multiplayer and the integrated server.
//!
//! Construction and connection state live in connect. Incoming packets are
//! routed in packets and simulation runs in tick_gameplay. live_controller
//! composes the frame using the inventory, HUD and render modules below.

mod block_access;
mod connect;
mod gameplay_actions;
mod packets;
mod player_view;
mod tick_gameplay;
mod world_border;

mod caches;
mod render_entities;
mod render_items;
mod render_mobs;
mod render_objects;
mod render_steady_entities;
mod render_tile_entities;
mod render_world_fx;
mod resources;
pub(crate) use resources::PackOverlays;

mod chat_selection;
mod f3_snbt;
mod hud;
mod inventory_clicks;
mod inventory_screens;
mod screens;

mod extras;
mod head_icons;
mod item_physics;
mod live_controller;
mod panorama;
mod reticle;
mod tuning;
mod visuals;

#[cfg(test)]
mod wave3_parity_tests;

pub use caches::*;
pub(crate) use screens::{SessionScreen, WindowKind};
pub(crate) use panorama::choose as choose_png;
pub use render_world_fx::camera_to_mc_yaw_pitch;

#[cfg(test)]
pub(crate) use live_controller::{chat_input_word_jump_left, chat_input_word_jump_right};

use valkyria_assets::BlockAtlas;
use valkyria_assets::block_icons::BlockIconAtlas;
use valkyria_assets::extra_textures::BiomeColormaps;
use valkyria_assets::flipbook::FlipbookAnimator;
use valkyria_assets::skins::SkinCache;
use valkyria_audio::live_engine::{LiveSoundEngine, MusicTicker};
use valkyria_chat::interactive_chat::TabCompleteController;
use valkyria_chat::{ChatHistory, Scoreboard};
use valkyria_core::BlockPos;
use valkyria_entities::EntityStore;
use valkyria_entities::living_state::ExtendedEntityMap;
use valkyria_inventory::recipes::RecipeBook189;
use valkyria_inventory::PlayerInventory;
use valkyria_models::armor_layers::CapePhysicsState;
use valkyria_models::map_and_banner::ClientMapState;
use valkyria_nbt::{ItemStack, NbtCompound};
use valkyria_particles::ParticlePool;
use valkyria_particles::vanilla_particles::VanillaParticleEngine;
use valkyria_physics::PlayerPhysicsState;
use valkyria_physics::player_sp::{DoubleTapController, PlayerCapabilities, PotionEffects};
use valkyria_physics::projectiles_and_items::UsableItemController;
use valkyria_physics::vehicles::{BoatPhysicsState, RidingController};
use valkyria_protocol::{ClientPacket, ProtocolClient};
use valkyria_render::camera_fx::CameraFxState;
use valkyria_render::client_extras::ClientUiToggles;
use valkyria_render::mesher::BiomeColormapBuffers;
use valkyria_ui::achievements_and_stats::{
    AchievementToast, AchievementsScreenState, ClientStatStore, StatsScreenState,
};
use valkyria_ui::book_and_tooltips::BookScreenState;
use valkyria_ui::containers_ui::{CreativeInventoryState, FurnaceState};
use valkyria_ui::extra_containers_ui::{
    AnvilUiState, BeaconUiState, BrewingUiState, CommandBlockScreenState, EnchantingUiState, HorseInventoryState,
    MerchantUiState,
};
use valkyria_ui::extra_menus::{ConfirmLinkState, EndCreditsState};
use valkyria_ui::nametags_and_signs::SignEditorState;
use valkyria_ui::resource_pack_and_lang_screens::YesNoDialogState;
use valkyria_ui::tab_and_overlays::{TabPlayerEntry, TitleOverlayState};
use valkyria_ui::vanilla_hud::VanillaHudHealthTracker;
use valkyria_ui::world_and_server_screens::ServerResourcePackMode;
use valkyria_ui::ChatInputState;
use valkyria_world::BlockBreakTracker;
use valkyria_world::lighting::WeatherState;
use valkyria_world::tile_entity_store::TileEntityStore;
use valkyria_world::world_events::WorldEventRng;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

/// Full live 1.8.9 client gameplay session driven at 20 TPS.
pub struct GameSession {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub self_uuid: String,
    pub is_singleplayer: bool,
    /// Cached `(player_cx, player_cz, loaded_chunk_count, observed_max_radius)` for O(1) effective
    /// horizon fog clamping so distant terrain blends cleanly into sky fog when the server caps
    /// view distance below client `renderDistance` (e.g. client RD 32 vs integrated server RD 16).
    pub fog_radius_cache: (i32, i32, usize, u8),
    pub client: ProtocolClient,
    pub self_entity_id: i32,
    pub gamemode: u8,
    pub dimension: i32,
    pub has_sky: bool,
    pub level_type: String,
    pub time_of_day: i64,
    pub do_daylight_cycle: bool,
    pub last_synced_hotbar: u8,
    pub pending_send_client_settings: bool,
    /// `true` when real `ClientSettings` were already attached to `ProtocolClient` so its reader
    /// thread transmits `C15` immediately before `C17 MC|Brand` on every `S01 JoinGame`.
    pub join_client_settings_configured: bool,
    pub chunks_received: usize,
    pub spawned: bool,
    pub quit_requested: bool,
    pub delete_world_requested: bool,
    pub client_jar_path: PathBuf,
    pub disconnect_reason: Option<String>,
    pub open_options_requested: bool,
    pub open_share_to_lan_requested: bool,
    pub lan_open: bool,
    pub advanced_tooltips: bool,
    pub book_screen: Option<BookScreenState>,
    pub command_block_screen: Option<(BlockPos, CommandBlockScreenState)>,
    pub win_game_screen: Option<EndCreditsState>,
    pub confirm_link_screen: Option<ConfirmLinkState>,
    spectator: hud::SpectatorMenu,
    pub skin_cache: SkinCache,
    pub pending_filled_map_rgba: Option<Vec<u8>>,
    pub last_uploaded_map_id: Option<i32>,
    pub pending_banner_rgba: Option<Vec<u8>>,
    pub pending_keyed_skin_uploads: Vec<(u64, Vec<u8>)>,
    pub pending_keyed_cape_uploads: Vec<(u64, Vec<u8>)>,
    pub pending_keyed_banner_uploads: Vec<(u64, Vec<u8>)>,
    pub pending_keyed_map_uploads: Vec<(i32, Vec<u8>)>,
    pub pending_keyed_ui_icon_uploads: Vec<(u64, u32, u32, Vec<u8>)>,
    pub uploaded_skin_keys: valkyria_world::FastHashSet<u64>,
    pub uploaded_cape_keys: valkyria_world::FastHashSet<u64>,
    pub uploaded_banner_keys: valkyria_world::FastHashSet<u64>,
    pub uploaded_map_ids: valkyria_world::FastHashSet<i32>,
    pub uploaded_ui_icon_keys: HashSet<u64>,
    /// Non-blocking `S48PacketResourcePackSend` download worker receiving `(generation, result)`
    /// where `result` is `Ok((zip_path, hash))` or `Err(hash)` on download/SHA-1/archive failure.
    pub server_pack_rx: Option<(u64, Receiver<Result<(PathBuf, String), String>>)>,
    /// Monotonic generation ID incremented on every new `S48` packet so superseded downloads are ignored.
    server_pack_gen: u64,
    /// Per-server resource pack policy (`Prompt`, `Enabled`, `Disabled`) matching `ServerData.ServerResourceMode`.
    pub server_resource_pack_mode: ServerResourcePackMode,
    /// Active `GuiYesNo` prompt for an incoming `S48` server resource pack when mode is `Prompt`.
    pub pending_resource_pack_prompt: Option<(PendingServerResourcePack, YesNoDialogState)>,
    /// Updated `ServerResourcePackMode` after the user confirms or declines an `S48` prompt (for `servers.dat`).
    pub pending_server_pack_mode_update: Option<ServerResourcePackMode>,
    /// Currently applied server-pushed resource pack path (unloaded on disconnect).
    pub active_server_pack: Option<PathBuf>,
    /// Newly downloaded server resource pack waiting for `ValkyriaAppController` to overlay.
    pub pending_server_pack_apply: Option<PathBuf>,
    /// Active resource-pack grass & foliage biome colormaps (`colormap/{grass,foliage}.png`).
    pub biome_colormaps: Option<BiomeColormaps>,
    /// Pre-validated `256×256` RGBA buffers derived from `biome_colormaps` for zero-alloc particle tinting.
    pub biome_colormap_buffers: Option<BiomeColormapBuffers>,
    pub last_skull_te_count: usize,
    pub entity_max_health: HashMap<i32, f32>,
    /// Synced `horse.jumpStrength` attribute (`[0.0, 2.0]`, default `0.7`) from `S20PacketEntityProperties`.
    pub entity_horse_jump_strength: HashMap<i32, f64>,
    pub server_brand: Option<String>,
    pub banner_base_rgba: Option<Vec<u8>>,
    pub banner_pattern_masks: HashMap<String, Vec<u8>>,
    pub last_uploaded_banner_hash: Option<u64>,
    pub self_slim_arms: bool,
    pub self_has_custom_skin: bool,
    pub self_invisible_flag: bool,
    /// Vanilla 1.8.9 displayed skin parts bitmask (`EnumPlayerModelParts`: `0x01` Cape, `0x02` Jacket,
    /// `0x04` LeftSleeve, `0x08` RightSleeve, `0x10` LeftPants, `0x20` RightPants, `0x40` Hat).
    pub self_skin_parts: u8,
    pub pending_custom_skin_rgba: Option<Vec<u8>>,
    pub pending_custom_cape_rgba: Option<Vec<u8>>,
    pub self_has_cape: bool,
    pub self_cape_state: CapePhysicsState,
    pub remote_cape_states: HashMap<i32, CapePhysicsState>,
    pub pending_set_clipboard: Option<String>,
    pub clouds_enabled: bool,
    pub particle_setting: u8,
    pub rain_sound_counter: i32,
    pub fancy_clouds: bool,
    pub cloud_rgba: Option<(Vec<u8>, u32, u32)>,
    caches: caches::SessionCaches,
    pub pause_style: Option<valkyria_ui::options_view::ButtonStyle>,
    pub entity_nbt: HashMap<i32, NbtCompound>,
    pub leashed_entities: HashMap<i32, i32>,
    pub local_fishing_bobber_id: Option<i32>,
    pub saddled_pigs: HashSet<i32>,
    pub golem_rose_ticks: HashMap<i32, u16>,
    pub sleeping: bool,
    pub sleep_ticks: u16,
    pub sleep_bed_pos: Option<BlockPos>,
    pub prev_vignette_brightness: f32,
    pub difficulty: u8,
    pub air_ticks: i32,
    pub eye_in_water: bool,
    pub music_ticker: MusicTicker,
    pub camera_entity_id: Option<i32>,
    pub client_maps: HashMap<i32, ClientMapState>,
    pub end_portals: HashSet<BlockPos>,
    pub(super) end_portals_version: u64,

    pub physics: PlayerPhysicsState,
    pub capabilities: PlayerCapabilities,
    pub potions: PotionEffects,
    pub double_tap: DoubleTapController,
    pub camera_fx: CameraFxState,
    pub weather: WeatherState,
    pub recipes: RecipeBook189,
    pub entities: EntityStore,
    pub extended_entities: ExtendedEntityMap,
    pub tile_entities: TileEntityStore,
    pub vanilla_particles: VanillaParticleEngine,
    pub audio: LiveSoundEngine,
    pub creative_state: CreativeInventoryState,
    pub furnace_state: FurnaceState,
    pub anvil_state: AnvilUiState,
    pub enchanting_state: EnchantingUiState,
    pub brewing_state: BrewingUiState,
    pub beacon_state: BeaconUiState,
    /// Per-beacon smooth 40-tick extension ramp `(prev_scale, cur_scale)` in `0.0..=1.0`
    /// matching `TileEntityBeacon.shouldBeamRender()` (`+0.025/tick` when transitioning inactive -> active;
    /// initialized to `(1.0, 1.0)` for beacons already active on chunk load).
    pub beacon_beam_scale: HashMap<BlockPos, (f32, f32)>,
    pub merchant_state: MerchantUiState,
    pub horse_state: HorseInventoryState,
    pub f3_debug_open: bool,
    pub ui_toggles: ClientUiToggles,
    pub flipbooks: Option<FlipbookAnimator>,
    pub pending_block_atlas_updates: Vec<(u32, u32, u32, Vec<u8>)>,
    pub pending_item_atlas_updates: Vec<(u32, u32, u32, Vec<u8>)>,
    pub world_event_rng: WorldEventRng,
    pub usable_items: UsableItemController,
    pub riding: RidingController,
    /// Client-side 1:1 vanilla 1.8.9 `EntityBoat.onUpdate()` physics for a locally piloted boat
    /// (`EntityBoat.isBoatEmpty == false`, `EntityBoat.java:247-346`), keyed by boat entity ID.
    pub local_boat_physics: Option<(i32, BoatPhysicsState)>,
    /// When `true` (inside the render-frame GUI input block of `main.rs`), GUI packets
    /// (`C0E ClickWindow`, `C0D CloseWindow`, `C10`, `C11`, `C0B` open-inv, `C17` anvil) are
    /// queued into `pending_gui_packets` and flushed at the start of the next 20Hz tick BEFORE
    /// `C03..C06`, matching `Minecraft.runTick()` and preventing GrimAC `Post` flags.
    pub defer_gui_packets: bool,
    pub pending_gui_packets: Vec<ClientPacket>,
    pub stats_store: ClientStatStore,
    pub achievement_toast: AchievementToast,
    pub achievements_screen: Option<AchievementsScreenState>,
    pub stats_screen: Option<StatsScreenState>,
    pub sign_editor: Option<SignEditorState>,
    pub tab_complete: TabCompleteController,
    world_border: world_border::WorldBorder,
    pub spawn_pos: [f64; 3],
    pub equip_progress: f32,
    pub prev_equip_progress: f32,
    /// Vanilla 1.8.9 `ItemRenderer.itemToRender` (`ItemRenderer.java:33, 439-462`): lags behind
    /// `inventory.held_item()` until `equip_progress < 0.1F` so the previous item smoothly lowers
    /// out of view before the new item swaps in and raises!
    pub item_to_render: Option<ItemStack>,
    /// Vanilla 1.8.9 `ItemRenderer.equippedItemSlot` (`-1` until first sync).
    pub equipped_item_slot: i32,
    /// Vanilla 1.8.9 `ItemStack.animationsToGo` (`0..=5`) per hotbar slot `0..=8`
    /// (`NetHandlerPlayClient.java:880-885` + `InventoryPlayer.decrementAnimations`).
    pub hotbar_pop_ticks: [u8; 9],
    /// Vanilla 1.8.9 `GuiIngame.highlightingItemStack` (`GuiIngame.java:60, 845-861`) for
    /// exact tick-by-tick held-item tooltip triggering (ignoring durability-only damage changes).
    pub highlighting_item_stack: Option<ItemStack>,
    /// Vanilla 1.8.9 `NetHandlerPlayClient.hasStatistics` (`field_147308_k`, `NetHandlerPlayClient.java:223, 1118, 1138`):
    /// distinguishes the initial `S37` stats sync (even if empty!) from subsequent achievement unlocks.
    pub stats_initialized: bool,
    pub base_fov_deg: f32,
    pub gui_scale_setting: u8,
    pub gamma_setting: f32,
    /// Connected multiplayer hostname (empty string in singleplayer), used by the PvP overlay
    /// for server-rule mod gating (e.g. blocking `Freelook` on `*.hypixel.net`) and sidebar badge.
    pub connected_server_host: String,
    /// `true` while the native PvP Overlay Menu or HUD Editor is open.
    pub overlay_open: bool,
    /// `true` when the `Fullbright` overlay mod is active (sets effective lightmap gamma to `15.0`).
    pub overlay_fullbright: bool,
    item_physics: item_physics::ItemPhysics,
    visuals: visuals::Visuals,
    extras: extras::Extras,
    tuning: tuning::Tuning,
    /// `true` when the custom `Crosshair` overlay mod replaces vanilla `icons.png` crosshair.
    pub overlay_hide_vanilla_crosshair: bool,
    /// `true` when `Scoreboard Tweaks` strips red score numbers (`\t<n>`) from the sidebar.
    pub overlay_hide_scoreboard_numbers: bool,
    /// `true` when `Scoreboard Tweaks` hides the sidebar scoreboard completely.
    pub overlay_hide_scoreboard: bool,
    /// Last melee hit reach distance in blocks for the `Reach & Combo` HUD widget.
    pub overlay_last_reach_blocks: f32,
    /// `elapsed_secs` timestamp of the last melee hit for `Reach & Combo` fadeout.
    pub overlay_last_reach_secs: f64,
    /// Current unbroken melee hit combo streak against the active target.
    pub overlay_combo_count: u32,
    /// Entity ID of the active combo target.
    pub overlay_combo_target: Option<i32>,
    /// `true` while an OptiFine / Iris shaderpack is actively loaded on `VkFast`.
    /// When `false` (`Shaders: OFF`, default), 100% of entities stay on the GPU-instanced path
    /// and `FrameExtras.shader_state` stays `None` (0.00 µs extra overhead!).
    pub shaders_active: bool,
    /// Smoothed surface wetness (`0.0..=1.0`) for OptiFine `wetness` uniform.
    pub shader_wetness: f32,
    /// Monotonic frame timer in seconds for OptiFine `frameTimeCounter` uniform.
    pub shader_time_counter: f32,
    pub torch_flicker: valkyria_render::TorchFlickerState,
    /// Vanilla 1.8.9 `World.lastLightningBolt` countdown ticks (`2` down to `0`) driving sky/lightmap flash.
    pub last_lightning_bolt_ticks: u8,
    /// Smooth Wither/boss sky & fog darkening (`EntityRenderer.bossColorModifier` / `Prev`, `0.0..=1.0`).
    pub boss_darken_sky: f32,
    pub prev_boss_darken_sky: f32,
    /// Smooth underground/cave fog darkening (`EntityRenderer.fogColor1` / `fogColor2`).
    pub fog_color_1: f32,
    pub fog_color_2: f32,
    /// Last active chunk render distance passed by the live viewer (`2..=32`, used by `fog_color_1` update).
    pub last_render_distance: u8,
    /// First-person arm look-sway lag (`EntityPlayerSP.renderArmPitch`/`Yaw`, `ItemRenderer.java:86-91`).
    pub render_arm_pitch: f32,
    pub prev_render_arm_pitch: f32,
    pub render_arm_yaw: f32,
    pub prev_render_arm_yaw: f32,
    render_arm_initialized: bool,
    /// Active 30-tick Elder Guardian spectral zoom-in effect (`MobAppearance`, particle ID `41`).
    pub mob_appearance_age: Option<u8>,
    /// Active 3-tick flying item / XP orb pickup animations (`EntityPickupFX`, `CollectItem`).
    pub pickup_fx: Vec<PickupFx>,
    pub step_dist_accum: f32,
    pub prev_in_water: bool,
    pub swim_dist_accum: f32,
    pub ladder_dist_accum: f32,
    pub left_click_counter: u32,
    pub right_click_delay: u8,
    pub creative_scrolling: bool,
    // Container Mode 5 (QuickCraft drag-split) & Mode 6 (Double-click gather) state
    container_drag: Option<screens::ContainerDrag>,
    pub last_inv_click_time: f64,
    pub last_inv_click_slot: i16,
    pub last_inv_click_button: u8,
    pub shift_clicked_slot: Option<ItemStack>,
    // Smooth Creeper swell animation ticks (`(prev, cur)` in `0.0..=30.0`, `EntityCreeper.java`)
    pub creeper_swell_ticks: HashMap<i32, (f32, f32)>,
    // Guardian laser charge progress (`guardian_eid -> (targeted_eid, charge_ticks)`, `EntityGuardian.java:348-350`)
    pub guardian_beam_ticks: HashMap<i32, (i32, u16)>,
    pub player_names: HashMap<[u8; 16], String>,
    pub tab_players: HashMap<[u8; 16], TabPlayerEntry>,
    pub tab_header: Option<String>,
    pub tab_footer: Option<String>,
    pub titles: TitleOverlayState,
    pub on_fire: bool,
    pub fire_ticks: i32,
    pub time_in_portal: f32,
    pub prev_time_in_portal: f32,
    /// Exact vanilla `Entity.timeUntilPortal` arrival cooldown (10 ticks after dimension transfer).
    pub time_until_portal: u32,
    /// Exact vanilla `EntityPlayerSP.hasValidHealth` (suppresses fake hurt-shake on first `S06`).
    pub has_valid_health: bool,
    /// Optional server-synced `generic.attackDamage` attribute from `S20PacketEntityProperties`.
    pub self_attack_damage_attr: Option<f32>,
    pub dead_screen: bool,
    pub death_screen_ticks: u32,
    pub death_message: Option<String>,
    pub inventory: PlayerInventory,
    pub scoreboard: Scoreboard,
    pub chat: ChatHistory,

    pub mining: BlockBreakTracker,
    pub remote_cracks: HashMap<i32, (BlockPos, u8, u64)>,
    pub particles: ParticlePool,

    // First-person arm swing animation (6-tick vanilla cycle)
    /// Local swing phase, starting at -1 on the initiating click.
    pub swing_ticks: i16,
    pub(super) swing_in_progress: bool,
    /// Render samples survive a restart of the integer swing clock.
    pub(super) prev_swing_progress: f32,
    pub(super) swing_progress: f32,
    pub is_blocking_sword: bool,

    // Vanilla 1.8.9 third-person (F5) smooth body yaw (`EntityLivingBase.updateDistance`) &
    // walk limb swing (`EntityLivingBase.moveEntityWithHeading`) state
    self_render_yaw_offset: f32,
    self_prev_render_yaw_offset: f32,
    self_limb_swing: f32,
    self_limb_swing_amount: f32,
    self_prev_limb_swing_amount: f32,
    /// Forces initial live compass & clock tile upload to GPU `item_atlas` on first tick / spawn change.
    flipbook_item_sync_needed: bool,

    // Primary screen owns its window. Modal prompts leave that state intact.
    screen: SessionScreen,
    pub chat_input: ChatInputState,
    pub elapsed_secs: f64,

    // Shared atlases for UI item icons, 3D isometric block icons & particle UVs
    pub block_atlas: Arc<BlockAtlas>,
    pub item_atlas: Arc<BlockAtlas>,
    pub block_icon_atlas: Arc<BlockIconAtlas>,
    pub cpu_brand: String,

    pub health: f32,
    pub max_health: f32,
    pub food: i32,
    pub food_saturation: f32,
    pub absorption_hearts: f32,
    pub is_hardcore: bool,
    pub server_reduced_debug: bool,
    pub op_level: u8,
    pub compression_threshold: i32,
    pub on_ladder_cached: bool,
    pub record_is_playing: bool,
    pub health_tracker: VanillaHudHealthTracker,
    pub hurt_resistant_time: i32,
    pub heart_blinking: bool,
    pub last_player_health_int: i32,
    pub xp_bar: f32,
    pub xp_level: i32,
    pub tick_count: u64,
    pub tick_accum: f32,
    pub chat_visibility: u8,
    pub chat_colors: bool,
    pub chat_links: bool,
    pub chat_links_prompt: bool,
    pub chat_opacity: f32,
    pub chat_scale: f32,
    pub chat_width: f32,
    pub chat_height_focused: f32,
    pub chat_height_unfocused: f32,
}
