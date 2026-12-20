//! Lifecycle rules shared by JoinGame, Respawn and ChangeGameState.
//! A respawn in the current dimension preserves the world and nearby entities.

use crate::session::GameSession;
use valkyria_chat::Scoreboard;
use valkyria_entities::living_state::ExtendedEntityMap;
use valkyria_entities::{EntityKind, EntityStore};
use valkyria_physics::player_sp::DoubleTapController;
use valkyria_physics::vehicles::RidingController;
use valkyria_ui::tab_and_overlays::TitleOverlayState;
use valkyria_world::lighting::WeatherState;
use valkyria_world::{BlockBreakTracker, ClientWorld};

impl GameSession {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_join_game_packet(
        &mut self,
        world: &mut ClientWorld,
        entity_id: i32,
        gamemode: u8,
        dimension: i8,
        difficulty: u8,
        level_type: String,
        reduced_debug_info: bool,
    ) {
        self.self_entity_id = entity_id;
        self.riding = RidingController::new(entity_id);
        self.is_hardcore = (gamemode & 0x08) != 0;
        self.server_reduced_debug = reduced_debug_info;
        self.spectator.close();
        self.tab_header = None;
        self.tab_footer = None;
        self.titles = TitleOverlayState::default();
        self.pending_resource_pack_prompt = None;
        self.stats_initialized = false;
        self.pending_send_client_settings = true;
        self.last_synced_hotbar = 0;
        self.do_daylight_cycle = true;
        self.world_border = Default::default();
        self.scoreboard = Scoreboard::new();

        self.reset_player(world, dimension as i32, difficulty, gamemode, level_type);
        self.reset_world(world);
        if !world.chunks.is_empty() {
            world.unload_all_chunks();
        }
        log::info!(
            "JoinGame: eid={} gamemode={} dim={} diff={} level_type={}",
            entity_id,
            self.gamemode,
            dimension,
            difficulty,
            self.level_type
        );
    }

    pub(super) fn handle_respawn_packet(
        &mut self,
        world: &mut ClientWorld,
        dimension: i32,
        difficulty: u8,
        gamemode: u8,
        level_type: String,
    ) {
        // S07 preserves the tab list, scoreboard, titles and border in either case.
        let dimension_changed = dimension != self.dimension;
        self.reset_player(world, dimension, difficulty, gamemode, level_type);
        if dimension_changed {
            self.time_until_portal = 10;
            self.saddled_pigs.clear();
            self.flipbook_item_sync_needed = true;
            self.reset_world(world);
            world.unload_all_chunks();
        }
    }

    fn reset_player(
        &mut self,
        world: &mut ClientWorld,
        dimension: i32,
        difficulty: u8,
        gamemode: u8,
        level_type: String,
    ) {
        self.dimension = dimension;
        self.has_sky = dimension == 0;
        world.set_has_sky(self.has_sky);
        self.difficulty = difficulty;
        self.level_type = level_type;
        self.reset_player_motion();
        self.apply_game_mode(gamemode & 0x07);
        self.reset_player_screens();
        self.reset_player_visuals();

        self.health = 20.0;
        self.max_health = 20.0;
        self.has_valid_health = false;
        self.self_attack_damage_attr = None;
        self.air_ticks = 300;
        self.on_fire = false;
        self.fire_ticks = -20;
        self.self_invisible_flag = false;
        self.time_in_portal = 0.0;
        self.prev_time_in_portal = 0.0;
        self.time_until_portal = 0;
        self.potions.clear();
        self.remote_cracks.clear();
        self.particles.clear();
        self.vanilla_particles.clear();
    }

    /// S01, S07 and S2B must set the same capabilities. Entering creative
    /// allows flight while preserving the previous flying state.
    pub(super) fn apply_game_mode(&mut self, gamemode: u8) {
        self.gamemode = gamemode;
        if gamemode != 3 {
            self.spectator.close();
        }
        self.physics.is_spectator = gamemode == 3;
        self.inventory.set_creative(gamemode == 1);
        let caps = &mut self.capabilities;
        caps.allow_flying = matches!(gamemode, 1 | 3);
        caps.disable_damage = caps.allow_flying;
        caps.is_creative_mode = gamemode == 1;
        caps.allow_edit = !matches!(gamemode, 2 | 3);
        if gamemode != 1 {
            caps.is_flying = gamemode == 3;
        }
        caps.apply_to_physics(&mut self.physics);
    }

    fn reset_player_motion(&mut self) {
        self.riding.dismount();
        self.local_boat_physics = None;
        self.sleeping = false;
        self.sleep_ticks = 0;
        self.sleep_bed_pos = None;
        self.physics.sleeping = false;
        self.physics.set_size(0.6, 1.8);
        self.physics.is_riding = false;
        self.physics.set_sprinting(false);
        self.physics.sneaking = false;
        self.physics.server_sprint_state = false;
        self.physics.server_sneak_state = false;
        self.physics.position_update_ticks = 0;
        self.physics.is_in_web = false;
        self.physics.fall_distance = 0.0;
        self.physics.motion_x = 0.0;
        self.physics.motion_y = 0.0;
        self.physics.motion_z = 0.0;
        self.physics.set_movement_speed_attribute(0.1, &[]);
        self.physics.sprinting_ticks_left = 0;
        self.physics.sprint_toggle_timer = 0;
        self.usable_items.clear_item_use();
        self.mining = BlockBreakTracker::new();
        self.prev_in_water = false;
        self.swim_dist_accum = 0.0;
        self.ladder_dist_accum = 0.0;
        self.double_tap = DoubleTapController::new();
    }

    fn reset_player_visuals(&mut self) {
        self.camera_entity_id = None;
        self.record_is_playing = false;
        self.boss_darken_sky = 0.0;
        self.prev_boss_darken_sky = 0.0;
        self.fog_color_1 = 1.0;
        self.fog_color_2 = 1.0;
        self.equip_progress = 0.0;
        self.prev_equip_progress = 0.0;
        self.item_to_render = None;
        self.equipped_item_slot = -1;
        self.hotbar_pop_ticks = [0; 9];
        self.highlighting_item_stack = None;
        self.render_arm_initialized = false;
        self.mob_appearance_age = None;
        self.pickup_fx.clear();
    }

    fn reset_player_screens(&mut self) {
        self.pending_gui_packets.clear();
        self.dead_screen = false;
        self.death_screen_ticks = 0;
        self.death_message = None;
        self.delete_world_requested = false;
        self.dismiss_player_screens();
    }

    fn reset_world(&mut self, world: &mut ClientWorld) {
        self.spawned = false;
        self.audio.stop_all();
        self.entities = EntityStore::new();
        self.extended_entities = ExtendedEntityMap::new();
        // Self metadata also drives the third-person model.
        self.extended_entities.register_entity(
            self.self_entity_id,
            EntityKind::Player {
                uuid: [0; 16],
                name: self.username.clone(),
            },
        );
        self.entity_nbt.clear();
        self.leashed_entities.clear();
        self.remote_cape_states.clear();
        self.entity_max_health.clear();
        self.entity_horse_jump_strength.clear();
        self.local_fishing_bobber_id = None;
        self.golem_rose_ticks.clear();
        self.creeper_swell_ticks.clear();
        self.guardian_beam_ticks.clear();
        self.tile_entities.clear();
        self.beacon_beam_scale.clear();
        if !self.end_portals.is_empty() {
            self.end_portals.clear();
            self.end_portals_version = self.end_portals_version.wrapping_add(1);
        }
        world.moving_pistons.clear();
        self.last_uploaded_map_id = None;
        self.weather = WeatherState::default();
        self.invalidate_world_render_cache();
    }

    fn invalidate_world_render_cache(&mut self) {
        self.caches.invalidate_world_meshes();
        self.extras.world_changed = true;
        self.extras.heads.dirty = true;
        self.caches.fancy_clouds.get_mut().key = None;
        *self.caches.gpu_nametags.get_mut() = Default::default();
        *self.caches.gpu_particles.get_mut() = Default::default();
        self.tuning.last_distance = None;
        self.extras.selection = Default::default();
        self.extras.inventory_tick = None;
    }
}
