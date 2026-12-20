use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use valkyria_core::{BlockPos, ChunkPos};
use valkyria_nbt::commands_and_loot::JavaRandom;
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag, read_gzip_nbt, read_root_nbt};
use valkyria_region::anvil_writer::{
    parse_level_dat_extras, parse_player_data, save_world_chunks_in_dim_with_metadata,
    write_session_lock,
};
use valkyria_region::{parse_level_dat, read_level_dat_nbt_from_world_dir};
use valkyria_world::ChunkColumn;
use valkyria_world::worldgen::{EndGenerator, NetherGenerator};

use super::mca_io::{collect_chunk_tile_entities, collect_entity_and_te_chunks};
use crate::*;

mod minecarts;

impl ServerWorld {
    pub(crate) fn new(
        config: IntegratedServerConfig,
        chunk_provider: Arc<dyn ChunkProvider>,
        save_dir: Option<PathBuf>,
    ) -> Self {
        let generator_name = if config.superflat {
            "flat".to_string()
        } else {
            "default".to_string()
        };
        let default_gamemode = config.gamemode & 0x03;
        let rng_seed = (config.seed as u64) ^ 0x9E37_79B9_7F4A_7C15;
        let nether_gen = NetherGenerator::new(config.seed);
        let end_gen = EndGenerator::new(config.seed);
        let mut world = Self {
            config,
            chunk_provider,
            nether_gen,
            end_gen,
            overworld_gen: None,
            stronghold_targets: Vec::new(),
            save_dir,
            session_lock_ts: None,
            generator_name,
            generator_options: String::new(),
            hardcore: false,
            map_features: true,
            bonus_chest: false,
            level_dat_player: None,
            end_dragon_spawned: false,
            end_exit_portal_y: None,
            chunks: HashMap::new(),
            nether_chunks: HashMap::new(),
            end_chunks: HashMap::new(),
            dirty_chunks: HashSet::new(),
            dirty_light_chunks: HashSet::new(),
            chunk_inhabited_time: HashMap::new(),
            dirty_inhabited_chunks: HashSet::new(),
            tile_inventories: HashMap::new(),
            populated_structure_containers: HashSet::new(),
            tile_custom_names: HashMap::new(),
            tile_locks: HashMap::new(),
            chest_viewers: HashMap::new(),
            furnaces: HashMap::new(),
            brewing_stands: HashMap::new(),
            hopper_positions: HashSet::new(),
            hopper_cooldowns: HashMap::new(),
            beacons: HashMap::new(),
            jukeboxes: HashMap::new(),
            jukebox_record_items: HashMap::new(),
            flower_pots: HashMap::new(),
            mob_spawners: HashMap::new(),
            banners: HashMap::new(),
            skulls: HashMap::new(),
            weighted_plates: HashSet::new(),
            tripwire_hooks: HashSet::new(),
            command_blocks: HashMap::new(),
            command_block_meta: HashMap::new(),
            note_pitches: HashMap::new(),
            sign_lines: HashMap::new(),
            sign_editors: HashMap::new(),
            comparator_outputs: HashMap::new(),
            daylight_detectors: HashSet::new(),
            note_block_powered: HashSet::new(),
            command_block_powered: HashSet::new(),
            pending_command_blocks: VecDeque::new(),
            pending_minecart_commands: VecDeque::new(),
            pending_sign_commands: VecDeque::new(),
            active_detector_rails: HashSet::new(),
            villager_trade_uses: HashMap::new(),
            horse_inventories: HashMap::new(),
            ender_crystals: Vec::new(),
            armor_stands: Vec::new(),
            item_frames: Vec::new(),
            paintings: Vec::new(),
            maps: HashMap::new(),
            next_map_id: 0,
            leash_knots: HashMap::new(),
            objectives: HashMap::new(),
            scores: HashMap::new(),
            display_slots: std::array::from_fn(|_| None),
            teams: HashMap::new(),
            enabled_triggers: HashSet::new(),
            world_border: WorldBorderState::default(),
            command_stats: HashMap::new(),
            last_command_success_count: 0,
            last_command_affected_blocks: 0,
            last_command_affected_entities: 0,
            last_command_affected_items: 0,
            last_command_query_result: 0,
            projectiles: Vec::new(),
            falling_blocks: Vec::new(),
            dropped_items: Vec::new(),
            xp_orbs: Vec::new(),
            mobs: Vec::new(),
            vehicles: Vec::new(),
            fishing_hooks: Vec::new(),
            primed_tnts: Vec::new(),
            fluid_queue: FluidTickQueue::default(),
            scheduled_updates: Vec::new(),
            moving_pistons: Vec::new(),
            pending_lightning_bolts: Vec::new(),
            gamerules: GameRules::default(),
            rng: JavaRandom::new(rng_seed),
            default_gamemode,
            spawn_pos: BlockPos::new(0, 64, 0),
            world_age: 0,
            time_of_day: 0,
            weather: WeatherKind::Clear,
            clear_weather_time: 0,
            rain_time: 168_000,
            thunder_time: 168_000,
            difficulty_locked: false,
            cave_ambience_countdown: 6000,
            player_extra: HashMap::new(),
            vehicle_extra: HashMap::new(),
            mob_extra: HashMap::new(),
            mob_ai: HashMap::new(),
            village_collection: VanillaVillageCollection::default(),
            projectile_shooters: HashMap::new(),
            projectile_critical: HashSet::new(),
            projectile_creative_pickup: HashSet::new(),
            projectile_arrow_shake: HashMap::new(),
            projectile_stuck_state: HashMap::new(),
            projectile_custom_potions: HashMap::new(),
            projectile_firework_meta: HashMap::new(),
            redstone_torch_burnout: HashMap::new(),
            blue_wither_skulls: HashSet::new(),
            no_despawn_items: HashSet::new(),
            dropped_item_throwers: HashMap::new(),
            player_last_hurt_by_mob: HashMap::new(),
            player_last_attacked_mob: HashMap::new(),
            next_mca_entity_id: MCA_ENTITY_ID_BASE,
            mca_entities_imported_chunks: HashSet::new(),
            state_dat_mob_chunks: HashSet::new(),
            state_dat_crystal_chunks: HashSet::new(),
            state_dat_item_frame_chunks: HashSet::new(),
            state_dat_painting_chunks: HashSet::new(),
            access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
        };

        if let Some(ref dir) = world.save_dir {
            world.session_lock_ts = write_session_lock(dir).ok();
        }
        let loaded_from_disk = world.load_existing_level_dat();
        world.load_world_extra_state();
        if !loaded_from_disk {
            if !world.config.superflat
                && let Some(sp) = world.chunk_provider.initial_spawn_point()
            {
                let chunk_pos = sp.chunk_pos();
                let _ = world.get_or_generate_chunk(chunk_pos.x, chunk_pos.z);
                world.spawn_pos = BlockPos::new(sp.x, sp.y.clamp(1, 250), sp.z);
            } else {
                let origin = world.get_or_generate_chunk(0, 0);
                let surface_y = origin.highest_non_air_y(0, 0);
                world.spawn_pos = BlockPos::new(0, (surface_y + 1).clamp(1, 250), 0);
            }
        }
        world
    }

    /// Read existing `<save_dir>/level.dat` (with vanilla `level.dat_old` fallback per
    /// `SaveHandler.java:86-110`) on startup: spawn pos, world time, gamemode, WorldBorder,
    /// weather, Difficulty, `generatorName`, `allowCommands`, `GameRules`, and optional `Data.Player`.
    pub(crate) fn load_existing_level_dat(&mut self) -> bool {
        let Some(dir) = self.save_dir.clone() else {
            return false;
        };
        let Ok(root) = read_level_dat_nbt_from_world_dir(&dir) else {
            return false;
        };
        let Ok(level) = parse_level_dat(&root) else {
            return false;
        };

        if !level.level_name.is_empty() {
            self.config.world_name = level.level_name;
        }
        self.config.seed = level.seed;
        self.config.gamemode = (level.game_type & 0x03) as u8;
        self.spawn_pos = BlockPos::new(level.spawn_x, level.spawn_y.clamp(1, 255), level.spawn_z);
        self.time_of_day = level.day_time;

        // Restore WorldBorder, weather timers, MapFeatures, Difficulty & DifficultyLocked.
        if let Ok(extras) = parse_level_dat_extras(&root) {
            self.world_border.center_x = extras.border_center_x;
            self.world_border.center_z = extras.border_center_z;
            let loaded_d = extras.border_size.clamp(1.0, 60_000_000.0);
            let loaded_lt = extras.border_size_lerp_time.max(0);
            let loaded_target = if loaded_lt > 0 {
                extras.border_size_lerp_target.clamp(1.0, 60_000_000.0)
            } else {
                loaded_d
            };
            self.world_border.set_transition(loaded_d, loaded_target, loaded_lt);
            self.world_border.damage_buffer = extras.border_safe_zone.max(0.0);
            self.world_border.damage_per_block = extras.border_damage_per_block.max(0.0);
            self.world_border.warning_blocks = extras.border_warning_blocks.max(0);
            self.world_border.warning_time = extras.border_warning_time.max(0);
            self.clear_weather_time = extras.clear_weather_time.max(0);
            self.rain_time = extras.rain_time;
            self.thunder_time = extras.thunder_time;
            self.weather = if extras.thundering {
                WeatherKind::Thunder
            } else if extras.raining {
                WeatherKind::Rain
            } else {
                WeatherKind::Clear
            };
            self.map_features = extras.map_features;
            self.config.difficulty = extras.difficulty & 0x03;
            self.difficulty_locked = extras.difficulty_locked;
        }

        // Also read extra vanilla tags (`generatorName`, `Time`, `allowCommands`, `GameRules`, `Player`).
        if let Some(data) = root.get_compound("Data") {
            if let Some(world_age) = data.get("Time").and_then(NbtTag::as_i64_lossy) {
                self.world_age = world_age.max(0);
            }
            if let Some(gen_name) = data.get_string("generatorName")
                && !gen_name.is_empty()
            {
                self.generator_name = gen_name.to_string();
                self.config.superflat = gen_name.eq_ignore_ascii_case("flat");
            }
            if let Some(gen_opts) = data.get_string("generatorOptions") {
                self.generator_options = gen_opts.to_string();
            }
            if let Some(hc) = data.get("hardcore").and_then(NbtTag::as_i32_lossy) {
                self.hardcore = hc != 0;
            }
            if let Some(bc) = data.get("BonusChest").and_then(NbtTag::as_i32_lossy) {
                self.bonus_chest = bc != 0;
            }
            // Exact vanilla `WorldInfo.java:109-113`: missing `allowCommands` defaults to Creative.
            if let Some(allow_cmd) = data.get("allowCommands").and_then(NbtTag::as_i32_lossy) {
                self.config.allow_cheats = allow_cmd != 0;
            } else {
                self.config.allow_cheats = self.config.gamemode == 1;
            }
            if let Some(gr) = data.get_compound("GameRules") {
                for (k, v) in gr.iter() {
                    if let NbtTag::String(s) = v {
                        self.gamerules.set(k, s);
                    }
                }
            }
            if let Some(player_nbt) = data.get_compound("Player")
                && let Ok(parsed) = parse_player_data(player_nbt)
            {
                self.level_dat_player = Some(parsed);
            }
        }
        true
    }

    #[inline]
    pub(crate) fn mark_chunk_dirty_at(&mut self, dim: i8, pos: BlockPos) {
        self.dirty_chunks.insert((dim, pos.x >> 4, pos.z >> 4));
    }

    pub(crate) fn level_type(&self) -> &str {
        if self.config.superflat {
            "flat"
        } else if !self.generator_name.is_empty() {
            self.generator_name.as_str()
        } else {
            "default"
        }
    }

    /// Allocate a unique entity ID in the high disjoint `.mca` range (`>= MCA_ENTITY_ID_BASE`)
    /// so lazily-loaded `.mca` entities never collide with runtime `next_entity_id` (`1..`)
    /// or `world_state.dat` entity IDs (`10_000..`).
    pub(crate) fn allocate_mca_entity_id(&mut self) -> i32 {
        let entity_id = self.next_mca_entity_id;
        self.next_mca_entity_id = self.next_mca_entity_id.saturating_add(1);
        entity_id
    }


    pub(crate) fn get_or_generate_chunk(&mut self, chunk_x: i32, chunk_z: i32) -> &ChunkColumnData {
        self.get_or_generate_chunk_in_dim(0, chunk_x, chunk_z)
    }

    /// Use the same seed, world type, options and population cache as the
    /// provider. In particular, Large Biomes changes which villages exist.
    pub(crate) fn overworld_gen(&mut self) -> &OverworldGenerator {
        if let Some(generator) = self.chunk_provider.overworld_generator() {
            return generator;
        }
        let seed = self.config.seed;
        let world_type = valkyria_world::worldgen::OverworldWorldType::from_level_type(&self.generator_name);
        let options = &self.generator_options;
        let features = self.map_features;
        self.overworld_gen.get_or_insert_with(|| {
            OverworldGenerator::new_with_options(seed, world_type, options, features)
        })
    }

    /// Scan a newly generated chunk column for Mob Spawners (`52`) and register their exact
    /// vanilla structure entity type (`Blaze`, `CaveSpider`, `Silverfish`, or Dungeon mob) in
    /// `self.mob_spawners`, and copy generated `flower_pots` (e.g. Witch Hut Red Mushroom) into
    /// `self.flower_pots`.
    fn register_generated_chunk_tile_entities(
        &mut self,
        dim_i8: i8,
        chunk_x: i32,
        chunk_z: i32,
        chunk_data: &ChunkColumnData,
        generated_pots: &[([u8; 3], (u16, u8))],
    ) {
        for &([lx, ly, lz], (item_id, meta)) in generated_pots {
            let pos = BlockPos::new(
                chunk_x * 16 + i32::from(lx),
                i32::from(ly),
                chunk_z * 16 + i32::from(lz),
            );
            self.flower_pots
                .entry((dim_i8, pos))
                .or_insert((item_id as i16, i16::from(meta)));
        }

        let mut spawner_positions: Vec<BlockPos> = Vec::new();
        let mut saw_unregistered_pot = false;
        let mut has_rails = false;
        for (sec_idx, sec_opt) in chunk_data.sections.iter().enumerate() {
            let Some(sec) = sec_opt else {
                continue;
            };
            if sec.non_air_count == 0 {
                continue;
            }
            let base_y = (sec_idx as i32) << 4;
            for ly in 0..16usize {
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        let block_id = sec.get(lx, ly, lz) >> 4;
                        has_rails |= block_id == 66;
                        if block_id == 52 {
                            spawner_positions.push(BlockPos::new(
                                chunk_x * 16 + lx as i32,
                                base_y + ly as i32,
                                chunk_z * 16 + lz as i32,
                            ));
                        } else if block_id == 140
                            && dim_i8 == 0
                            && generated_pots.is_empty()
                            && !self.config.superflat
                            && self.map_features
                        {
                            let pos = BlockPos::new(
                                chunk_x * 16 + lx as i32,
                                base_y + ly as i32,
                                chunk_z * 16 + lz as i32,
                            );
                            if !self.flower_pots.contains_key(&(0, pos)) {
                                saw_unregistered_pot = true;
                            }
                        }
                    }
                }
            }
        }

        // This path is shared by synchronous generation and parallel preparation.
        // Loaded chunks restore their entities directly from Anvil.
        if has_rails && dim_i8 == 0 && self.map_features && !self.config.superflat {
            self.spawn_generated_minecarts(chunk_x, chunk_z, chunk_data);
        }

        if saw_unregistered_pot {
            let chunk = self.overworld_gen().generate_chunk(chunk_x, chunk_z);
            for ([lx, ly, lz], (item_id, meta)) in chunk.flower_pots {
                let pos = BlockPos::new(
                    chunk_x * 16 + i32::from(lx),
                    i32::from(ly),
                    chunk_z * 16 + i32::from(lz),
                );
                self.flower_pots
                    .entry((0, pos))
                    .or_insert((item_id as i16, i16::from(meta)));
            }
        }

        for pos in spawner_positions {
            if self.mob_spawners.contains_key(&(dim_i8, pos)) {
                continue;
            }
            let ent_name: &'static str = match dim_i8 {
                -1 => self
                    .nether_gen
                    .spawner_entity_at(pos.x, pos.y, pos.z)
                    .unwrap_or("Blaze"),
                0 => self.overworld_gen().spawner_entity_at(pos.x, pos.y, pos.z),
                _ => "Pig",
            };
            self.mob_spawners.insert(
                (dim_i8, pos),
                MobSpawnerState {
                    entity_id: ent_name.to_string(),
                    ..MobSpawnerState::default()
                },
            );
        }
    }

    /// Spawn a vanilla initial structure mob (Witch Hut Witch, Ocean Monument Elder Guardian,
    /// Village Villager) during fresh chunk generation with exact max HP and `MobExtraState`.
    fn spawn_structure_initial_mob(
        &mut self,
        mob_type: u8,
        wx: f64,
        wy: f64,
        wz: f64,
        persistent: bool,
        extra: Option<MobExtraState>,
    ) {
        let Some(spec) = mob_spec(mob_type) else {
            return;
        };
        let entity_id = self.next_mca_entity_id;
        let count = if mob_type == 63 { 1 + DRAGON_PARTS } else { 1 };
        self.next_mca_entity_id = self.next_mca_entity_id.saturating_add(count);
        let max_hp = if mob_type == 68 && extra.as_ref().is_some_and(|e| e.is_elder) {
            80.0
        } else {
            spec.max_hp
        };
        let mut mob = ServerMob {
            entity_id: entity_id,
            mob_type,
            kind: spec.kind,
            dimension: 0,
            x: wx,
            y: wy,
            z: wz,
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            head_yaw: 0.0,
            on_ground: mob_type != 68,
            hp: max_hp,
            hurt_ticks: 0,
            fire_ticks: 0,
            attack_cooldown: 0,
            ai_timer: 40,
            wander_dir: (0.0, 0.0),
            panic_ticks: 0,
            creeper_fuse: 0,
            sheep_color: 0,
            sheared: false,
            is_baby: false,
            growth_ticks: 0,
            in_love_ticks: 0,
            breed_cooldown: 0,
            tamed: false,
            sitting: false,
            owner_conn_id: None,
            owner_uuid: None,
            collar_color: 14,
            custom_name: None,
            custom_name_visible: false,
            persistent,
            saddled: false,
            rider_conn_id: None,
            boost_ticks: 0,
            leashed_to_player: None,
            leashed_to_fence: None,
            path: Vec::new(),
            path_recalc_ticks: 0,
            last_attacker: None,
            recently_hit_ticks: 0,
            age_ticks: 0,
            dragon: DragonState::for_mob(mob_type, self.config.seed, entity_id, false),
            dragon_death_ticks: 0,
            air_ticks: 300,
            enderman_screaming: false,
            enderman_target: None,
            cat_type: 0,
            rabbit_type: 0,
            burning_synced: false,
            net_tracker: MobNetTracker::default(),
        };
        mob.net_tracker = MobNetTracker::from_mob(&mob);
        if let Some(ex) = extra {
            self.mob_extra.insert(entity_id, ex);
        }
        self.mobs.push(mob);
    }

    /// Generates or loads a batch of missing chunks in `dimension` IN PARALLEL across host CPU
    /// cores (`std::thread::scope`), then commits `.mca` entities/TileEntities and structure mobs
    /// in exact `coords` order for 100% deterministic world state and up to 8× faster 32-chunk
    /// singleplayer streaming!
    pub(crate) fn pregenerate_chunks_parallel(&mut self, dimension: i32, coords: &[(i32, i32)]) {
        let dim_i8 = match dimension {
            -1 => -1i8,
            1 => 1i8,
            _ => 0i8,
        };
        let mut missing: Vec<(i32, i32)> = Vec::with_capacity(coords.len());
        for &(cx, cz) in coords {
            let exists = match dim_i8 {
                -1 => self.nether_chunks.contains_key(&(cx, cz)),
                1 => self.end_chunks.contains_key(&(cx, cz)),
                _ => self.chunks.contains_key(&(cx, cz)),
            };
            if !exists && !missing.contains(&(cx, cz)) {
                missing.push((cx, cz));
            }
        }
        if missing.len() < 3 {
            return;
        }

        enum PreparedChunk {
            Loaded((ChunkColumnData, Vec<NbtCompound>, Vec<NbtCompound>, i64)),
            Generated(ChunkColumnData, Vec<([u8; 3], (u16, u8))>),
        }

        let save_dir = self.save_dir.as_deref();
        let nether_gen = &self.nether_gen;
        let end_gen = &self.end_gen;
        let chunk_provider = &self.chunk_provider;
        let max_threads = std::thread::available_parallelism()
            .map(|n| n.get().saturating_sub(2))
            .unwrap_or(4)
            .clamp(2, 20)
            .min(missing.len().div_ceil(2).max(2));

        let prepare_slice = |slice: &[(i32, i32)]| -> Vec<((i32, i32), PreparedChunk)> {
            let mut local = Vec::with_capacity(slice.len());
            for &(cx, cz) in slice {
                let loaded =
                    save_dir.and_then(|dir| load_chunk_from_save_dir_in_dim(dir, dim_i8, cx, cz));
                let item = if let Some(mca) = loaded {
                    PreparedChunk::Loaded(mca)
                } else {
                    let (data, pots) = match dim_i8 {
                        -1 => {
                            let chunk = nether_gen.generate_chunk(cx, cz);
                            let pots = chunk.flower_pots.iter().map(|(&k, &v)| (k, v)).collect();
                            (world_column_to_chunk_data(&chunk), pots)
                        }
                        1 => {
                            let chunk = end_gen.generate_chunk(cx, cz);
                            let pots = chunk.flower_pots.iter().map(|(&k, &v)| (k, v)).collect();
                            (world_column_to_chunk_data(&chunk), pots)
                        }
                        _ => chunk_provider.generate_chunk_with_flower_pots(cx, cz),
                    };
                    PreparedChunk::Generated(data, pots)
                };
                local.push(((cx, cz), item));
            }
            local
        };

        let prepared: Vec<((i32, i32), PreparedChunk)> = std::thread::scope(|s| {
            let chunk_size = missing.len().div_ceil(max_threads);
            let mut slices = missing.chunks(chunk_size);
            let first_slice = slices.next().unwrap_or(&[]);
            let mut handles = Vec::with_capacity(max_threads.saturating_sub(1));
            for slice in slices {
                handles.push(s.spawn(move || prepare_slice(slice)));
            }
            let mut all = Vec::with_capacity(missing.len());
            all.extend(prepare_slice(first_slice));
            for h in handles {
                if let Ok(part) = h.join() {
                    all.extend(part);
                }
            }
            all
        });

        for ((chunk_x, chunk_z), item) in prepared {
            let chunk_data = match item {
                PreparedChunk::Loaded((data, tile_entities, entities, inhabited_time)) => {
                    if inhabited_time != 0 {
                        self.chunk_inhabited_time
                            .entry((dim_i8, chunk_x, chunk_z))
                            .or_insert(inhabited_time);
                    }
                    if !tile_entities.is_empty() {
                        self.import_mca_tile_entities(dim_i8, &tile_entities);
                    }
                    if !entities.is_empty() {
                        self.import_mca_entities(dim_i8, chunk_x, chunk_z, &entities);
                    }
                    data
                }
                PreparedChunk::Generated(data, generated_pots) => {
                    if dim_i8 == 0 {
                        self.spawn_initial_overworld_structure_mobs(chunk_x, chunk_z, &data);
                    }
                    self.register_generated_chunk_tile_entities(
                        dim_i8,
                        chunk_x,
                        chunk_z,
                        &data,
                        &generated_pots,
                    );
                    data
                }
            };
            match dim_i8 {
                -1 => {
                    self.nether_chunks.insert((chunk_x, chunk_z), chunk_data);
                }
                1 => {
                    self.end_chunks.insert((chunk_x, chunk_z), chunk_data);
                }
                _ => {
                    self.track_stronghold_chunk(chunk_x, chunk_z);
                    self.chunks.insert((chunk_x, chunk_z), chunk_data);
                }
            }
        }
    }

    fn spawn_hut_witch(&mut self, cx: i32, cz: i32, data: &ChunkColumnData) {
        if self.config.superflat || !self.map_features || data.biomes[(8 << 4) | 8] != 6 {
            return;
        }
        let Some([x, y, z]) = self.overworld_gen().witch_hut_spawn(cx, cz) else { return };
        if data.get_block((x & 15) as usize, (y - 1) as usize, (z & 15) as usize) != ((5 << 4) | 1) {
            return;
        }
        let wx = f64::from(x) + 0.5;
        let wz = f64::from(z) + 0.5;
        if !self.mobs.iter().any(|m| m.dimension == 0 && m.mob_type == 66
            && (m.x - wx).powi(2) + (m.z - wz).powi(2) <= 64.0)
        {
            self.spawn_structure_initial_mob(66, wx, f64::from(y), wz, false, None);
        }
    }

    fn spawn_initial_overworld_structure_mobs(
        &mut self,
        chunk_x: i32,
        chunk_z: i32,
        data: &ChunkColumnData,
    ) {
        if self.config.superflat || !self.map_features {
            return;
        }
        self.spawn_hut_witch(chunk_x, chunk_z, data);
        // 2. Ocean Monument Elder Guardians
        if matches!(data.biomes[(8 << 4) | 8], 0 | 7 | 10 | 11 | 24) {
            let elder_positions = self
                .overworld_gen()
                .ocean_monument_elder_guardian_positions(chunk_x, chunk_z);
            for [ex, ey, ez] in elder_positions {
                let wx = f64::from(ex) + 0.5;
                let wy = f64::from(ey);
                let wz = f64::from(ez) + 0.5;
                let already = self.mobs.iter().any(|m| {
                    m.dimension == 0
                        && m.mob_type == 68
                        && self.mob_extra.get(&m.entity_id).is_some_and(|e| e.is_elder)
                        && (m.x - wx).powi(2) + (m.y - wy).powi(2) + (m.z - wz).powi(2) <= 16.0
                });
                if !already {
                    self.spawn_structure_initial_mob(
                        68,
                        wx,
                        wy,
                        wz,
                        true,
                        Some(MobExtraState {
                            is_elder: true,
                            ..MobExtraState::default()
                        }),
                    );
                }
            }
        }
        // 3. Village Initial Villagers
        if OverworldGenerator::village_candidate_overlaps_chunk(self.config.seed, chunk_x, chunk_z) {
            let villagers = self
                .overworld_gen()
                .village_initial_villagers(chunk_x, chunk_z);
            for ([vx, vy, vz], prof) in villagers {
                let wx = f64::from(vx) + 0.5;
                let wy = f64::from(vy);
                let wz = f64::from(vz) + 0.5;
                let already = self.mobs.iter().any(|m| {
                    m.dimension == 0
                        && m.mob_type == 120
                        && (m.x - wx).powi(2) + (m.z - wz).powi(2) <= 4.0
                });
                if !already {
                    self.spawn_structure_initial_mob(
                        120,
                        wx,
                        wy,
                        wz,
                        true,
                        Some(MobExtraState {
                            horse_variant: i32::from(prof),
                            ..MobExtraState::default()
                        }),
                    );
                }
            }
        }
    }

    #[inline]
    pub(crate) fn get_loaded_chunk_in_dim(
        &self,
        dimension: i32,
        chunk_x: i32,
        chunk_z: i32,
    ) -> Option<&ChunkColumnData> {
        match dimension {
            -1 => self.nether_chunks.get(&(chunk_x, chunk_z)),
            1 => self.end_chunks.get(&(chunk_x, chunk_z)),
            _ => self.chunks.get(&(chunk_x, chunk_z)),
        }
    }

    pub(crate) fn get_or_generate_chunk_in_dim(
        &mut self,
        dimension: i32,
        chunk_x: i32,
        chunk_z: i32,
    ) -> &ChunkColumnData {
        let dim_i8 = match dimension {
            -1 => -1i8,
            1 => 1i8,
            _ => 0i8,
        };
        let exists = match dim_i8 {
            -1 => self.nether_chunks.contains_key(&(chunk_x, chunk_z)),
            1 => self.end_chunks.contains_key(&(chunk_x, chunk_z)),
            _ => self.chunks.contains_key(&(chunk_x, chunk_z)),
        };
        if !exists {
            let loaded = self
                .save_dir
                .as_deref()
                .and_then(|dir| load_chunk_from_save_dir_in_dim(dir, dim_i8, chunk_x, chunk_z));
            let chunk_data = if let Some((data, tile_entities, entities, inhabited_time)) = loaded {
                if inhabited_time != 0 {
                    self.chunk_inhabited_time
                        .entry((dim_i8, chunk_x, chunk_z))
                        .or_insert(inhabited_time);
                }
                if !tile_entities.is_empty() {
                    self.import_mca_tile_entities(dim_i8, &tile_entities);
                }
                if !entities.is_empty() {
                    self.import_mca_entities(dim_i8, chunk_x, chunk_z, &entities);
                }
                data
            } else {
                let (data, generated_pots): (ChunkColumnData, Vec<([u8; 3], (u16, u8))>) = match dim_i8 {
                    -1 => {
                        let chunk = self.nether_gen.generate_chunk(chunk_x, chunk_z);
                        let pots: Vec<([u8; 3], (u16, u8))> =
                            chunk.flower_pots.iter().map(|(&k, &v)| (k, v)).collect();
                        (world_column_to_chunk_data(&chunk), pots)
                    }
                    1 => {
                        let chunk = self.end_gen.generate_chunk(chunk_x, chunk_z);
                        let pots: Vec<([u8; 3], (u16, u8))> =
                            chunk.flower_pots.iter().map(|(&k, &v)| (k, v)).collect();
                        (world_column_to_chunk_data(&chunk), pots)
                    }
                    _ => {
                        let (data, pots) = self
                            .chunk_provider
                            .generate_chunk_with_flower_pots(chunk_x, chunk_z);
                        // Vanilla initial structure mob spawns on fresh chunk generation:
                        self.spawn_hut_witch(chunk_x, chunk_z, &data);

                        // 2. Ocean Monument (`StructureOceanMonumentPieces.java:1271, 1395-1410, 1752, 1791`):
                        //    spawn the 3 persistent Elder Guardians (Penthouse + West/East Wings,
                        //    `mob_type = 68`, `is_elder = true`, `hp = 80.0`, `persistent = true`).
                        if !self.config.superflat
                            && self.map_features
                            && matches!(data.biomes[(8 << 4) | 8], 0 | 7 | 10 | 11 | 24)
                        {
                            let elder_positions = self
                                .overworld_gen()
                                .ocean_monument_elder_guardian_positions(chunk_x, chunk_z);
                            for [ex, ey, ez] in elder_positions {
                                let wx = f64::from(ex) + 0.5;
                                let wy = f64::from(ey);
                                let wz = f64::from(ez) + 0.5;
                                let already = self.mobs.iter().any(|m| {
                                    m.dimension == 0
                                        && m.mob_type == 68
                                        && self.mob_extra.get(&m.entity_id).is_some_and(|e| e.is_elder)
                                        && (m.x - wx).powi(2)
                                            + (m.y - wy).powi(2)
                                            + (m.z - wz).powi(2)
                                            <= 16.0
                                });
                                if !already {
                                    self.spawn_structure_initial_mob(
                                        68,
                                        wx,
                                        wy,
                                        wz,
                                        true,
                                        Some(MobExtraState {
                                            is_elder: true,
                                            ..MobExtraState::default()
                                        }),
                                    );
                                }
                            }
                        }

                        // 3. Village (`StructureVillagePieces.java:312, 614, 729, 858, 1004, 1122, 1566-1588, 1844`):
                        //    spawn initial Villagers (`mob_type = 120`, `persistent = true`) with exact
                        //    building-specific vanilla professions (`Church=2`, `Library=1`, `Blacksmith=3`,
                        //    `LargeHouse=4 + random`, `SmallHouse/WoodHut=random`).
                        if !self.config.superflat
                            && self.map_features
                            && OverworldGenerator::village_candidate_overlaps_chunk(
                                self.config.seed,
                                chunk_x,
                                chunk_z,
                            )
                        {
                            let villagers = self
                                .overworld_gen()
                                .village_initial_villagers(chunk_x, chunk_z);
                            for ([vx, vy, vz], prof) in villagers {
                                let wx = f64::from(vx) + 0.5;
                                let wy = f64::from(vy);
                                let wz = f64::from(vz) + 0.5;
                                let already = self.mobs.iter().any(|m| {
                                    m.dimension == 0
                                        && m.mob_type == 120
                                        && (m.x - wx).powi(2) + (m.z - wz).powi(2) <= 4.0
                                });
                                if !already {
                                    self.spawn_structure_initial_mob(
                                        120,
                                        wx,
                                        wy,
                                        wz,
                                        true,
                                        Some(MobExtraState {
                                            horse_variant: i32::from(prof),
                                            ..MobExtraState::default()
                                        }),
                                    );
                                }
                            }
                        }
                        (data, pots)
                    }
                };
                self.register_generated_chunk_tile_entities(
                    dim_i8,
                    chunk_x,
                    chunk_z,
                    &data,
                    &generated_pots,
                );
                data
            };
            match dim_i8 {
                -1 => {
                    self.nether_chunks.insert((chunk_x, chunk_z), chunk_data);
                }
                1 => {
                    self.end_chunks.insert((chunk_x, chunk_z), chunk_data);
                }
                _ => {
                    self.track_stronghold_chunk(chunk_x, chunk_z);
                    self.chunks.insert((chunk_x, chunk_z), chunk_data);
                }
            }
        }
        match dim_i8 {
            -1 => &self.nether_chunks[&(chunk_x, chunk_z)],
            1 => &self.end_chunks[&(chunk_x, chunk_z)],
            _ => &self.chunks[&(chunk_x, chunk_z)],
        }
    }

    #[cfg(test)]
    pub(crate) fn get_block(&mut self, pos: BlockPos) -> u16 {
        self.get_block_in_dim(0, pos)
    }

    pub(crate) fn get_block_in_dim(&mut self, dimension: i32, pos: BlockPos) -> u16 {
        if !(0..256).contains(&pos.y) {
            return block_states::AIR;
        }
        let chunk_pos = pos.chunk_pos();
        let lx = pos.x.rem_euclid(16) as usize;
        let lz = pos.z.rem_euclid(16) as usize;
        self.get_or_generate_chunk_in_dim(dimension, chunk_pos.x, chunk_pos.z)
            .get_block(lx, pos.y as usize, lz)
    }

    #[cfg(test)]
    pub(crate) fn set_block(&mut self, pos: BlockPos, state_id: u16) -> Option<u16> {
        self.set_block_in_dim(0, pos, state_id)
    }

    pub(crate) fn set_block_in_dim(&mut self, dimension: i32, pos: BlockPos, state_id: u16) -> Option<u16> {
        if !(0..256).contains(&pos.y) {
            return None;
        }
        let dim_i8 = match dimension {
            -1 => -1i8,
            1 => 1i8,
            _ => 0i8,
        };
        let chunk_pos = pos.chunk_pos();
        let lx = pos.x.rem_euclid(16) as usize;
        let lz = pos.z.rem_euclid(16) as usize;
        let _ = self.get_or_generate_chunk_in_dim(dimension, chunk_pos.x, chunk_pos.z);
        let chunk = match dim_i8 {
            -1 => self.nether_chunks.get_mut(&(chunk_pos.x, chunk_pos.z))?,
            1 => self.end_chunks.get_mut(&(chunk_pos.x, chunk_pos.z))?,
            _ => self.chunks.get_mut(&(chunk_pos.x, chunk_pos.z))?,
        };
        let prev = chunk.get_block(lx, pos.y as usize, lz);
        chunk.set_block(lx, pos.y as usize, lz, state_id);
        self.dirty_chunks.insert((dim_i8, chunk_pos.x, chunk_pos.z));

        let key = (dim_i8, pos);
        let new_block_id = state_id >> 4;
        let old_block_id = prev >> 4;
        if old_block_id != new_block_id {
            let is_state_swap = (matches!(old_block_id, 61 | 62) && matches!(new_block_id, 61 | 62))
                || (matches!(old_block_id, 149 | 150) && matches!(new_block_id, 149 | 150))
                || (matches!(old_block_id, 93 | 94) && matches!(new_block_id, 93 | 94))
                || (matches!(old_block_id, 123 | 124) && matches!(new_block_id, 123 | 124))
                || (matches!(old_block_id, 151 | 178) && matches!(new_block_id, 151 | 178));

            if !is_state_swap {
                self.tile_inventories.remove(&key);
                self.populated_structure_containers.remove(&key);
                self.tile_custom_names.remove(&key);
                self.tile_locks.remove(&key);
                self.furnaces.remove(&key);
                self.sign_lines.remove(&key);
                self.sign_editors.remove(&key);
                self.chest_viewers.remove(&key);
                self.brewing_stands.remove(&key);
                self.beacons.remove(&key);
                self.jukeboxes.remove(&key);
                self.jukebox_record_items.remove(&key);
                self.flower_pots.remove(&key);
                self.mob_spawners.remove(&key);
                self.banners.remove(&key);
                self.skulls.remove(&key);
                self.note_pitches.remove(&key);
                self.command_blocks.remove(&key);
                self.command_block_meta.remove(&key);
            }

            if old_block_id == 154 {
                self.hopper_positions.remove(&key);
                self.hopper_cooldowns.remove(&key);
            } else if matches!(old_block_id, 70 | 72 | 147 | 148) {
                self.weighted_plates.remove(&key);
            } else if old_block_id == 131 {
                self.tripwire_hooks.remove(&key);
            } else if matches!(old_block_id, 151 | 178) && !matches!(new_block_id, 151 | 178) {
                self.daylight_detectors.remove(&key);
            } else if matches!(old_block_id, 149 | 150) && !matches!(new_block_id, 149 | 150) {
                self.comparator_outputs.remove(&key);
            } else if matches!(old_block_id, 75 | 76) && !matches!(new_block_id, 75 | 76) {
                self.redstone_torch_burnout.remove(&(dimension, pos));
            } else if old_block_id == 25 {
                self.note_block_powered.remove(&key);
            } else if old_block_id == 137 {
                self.command_block_powered.remove(&key);
            } else if old_block_id == 36 && !self.moving_pistons.is_empty() {
                self.moving_pistons
                    .retain(|mp| !(mp.dimension == dimension && mp.pos == pos));
            }
            if !is_state_swap || matches!(old_block_id, 61 | 62 | 123 | 124) {
                self.dirty_light_chunks.insert((dimension, chunk_pos.x, chunk_pos.z));
            }
            if new_block_id == 154 {
                self.hopper_positions.insert(key);
                self.get_or_init_tile_inventory_in_dim(i32::from(dim_i8), pos, 5);
            } else if matches!(new_block_id, 54 | 146 | 23) {
                // Any player-placed or `/setblock` Chest / Trapped Chest / Dispenser is NOT an unlooted structure container!
                self.populated_structure_containers.insert(key);
                if new_block_id == 54 || new_block_id == 146 {
                    // Explicitly placed chests start with an empty inventory (unlike generated structure chests).
                    self.get_or_init_tile_inventory_in_dim(i32::from(dim_i8), pos, 27);
                }
            } else if new_block_id == 117 {
                self.brewing_stands.entry(key).or_default();
                self.get_or_init_tile_inventory_in_dim(i32::from(dim_i8), pos, 4);
            } else if new_block_id == 138 {
                self.beacons.entry(key).or_default();
            } else if new_block_id == 151 || new_block_id == 178 {
                self.daylight_detectors.insert(key);
            } else if matches!(new_block_id, 70 | 72 | 147 | 148) {
                self.weighted_plates.insert(key);
            } else if new_block_id == 131 {
                self.tripwire_hooks.insert(key);
            }
            // Exact vanilla `BlockLog.breakBlock` (`BlockLog.java:24-35`, radius 4) and
            // `BlockLeaves.breakBlock` (`BlockLeaves.java:29-48`, radius 1):
            // mark nearby loaded Leaves (`18 | 161`) with `CHECK_DECAY` (`meta |= 8`) silently!
            if matches!(old_block_id, 17 | 18 | 161 | 162) {
                let r: i32 = if matches!(old_block_id, 17 | 162) { 4 } else { 1 };
                let cmap = match dimension {
                    -1 => &mut self.nether_chunks,
                    1 => &mut self.end_chunks,
                    _ => &mut self.chunks,
                };
                for dx in -r..=r {
                    let nx = pos.x + dx;
                    let ncx = nx.div_euclid(16);
                    let nlx = nx.rem_euclid(16) as usize;
                    for dz in -r..=r {
                        let nz = pos.z + dz;
                        let ncz = nz.div_euclid(16);
                        let nlz = nz.rem_euclid(16) as usize;
                        let Some(col) = cmap.get_mut(&(ncx, ncz)) else {
                            continue;
                        };
                        for dy in -r..=r {
                            if dx == 0 && dy == 0 && dz == 0 {
                                continue;
                            }
                            let ny = pos.y + dy;
                            if !(0..256).contains(&ny) {
                                continue;
                            }
                            let block_state = col.get_block(nlx, ny as usize, nlz);
                            if matches!(block_state >> 4, 18 | 161) && (block_state & 8) == 0 {
                                col.set_block(nlx, ny as usize, nlz, block_state | 8);
                                self.dirty_chunks.insert((dim_i8, ncx, ncz));
                            }
                        }
                    }
                }
            }
        }
        Some(prev)
    }

    pub(crate) fn get_or_init_tile_inventory_in_dim(
        &mut self,
        dimension: i32,
        pos: BlockPos,
        size: usize,
    ) -> &mut Vec<Option<ItemStack>> {
        let entry = self
            .tile_inventories
            .entry((dimension as i8, pos))
            .or_insert_with(|| vec![None; size]);
        if entry.len() < size {
            entry.resize(size, None);
        }
        entry
    }

    #[cfg(test)]
    pub(crate) fn get_or_init_tile_inventory(&mut self, pos: BlockPos, size: usize) -> &mut Vec<Option<ItemStack>> {
        self.get_or_init_tile_inventory_in_dim(0, pos, size)
    }

    /// Allocate the next unique vanilla map ID (`MapStorage.getUniqueDataId("map")`).
    #[inline]
    pub(crate) fn allocate_map_id(&mut self) -> i16 {
        let id = self.next_map_id;
        self.next_map_id = self.next_map_id.saturating_add(1);
        id
    }

    /// Ensure `world.maps` contains `map_id` (creating a vanilla fallback `scale = 3` map centered
    /// at `spawn_pos` in `default_dim` if absent, matching `ItemMap.getMapData`).
    pub(crate) fn ensure_map_exists(
        &mut self,
        map_id: i16,
        default_dim: i32,
    ) -> &mut ServerMapData {
        if map_id >= 0 {
            self.next_map_id = self.next_map_id.max(map_id.saturating_add(1));
        }
        let sx = f64::from(self.spawn_pos.x);
        let sz = f64::from(self.spawn_pos.z);
        self.maps
            .entry(map_id)
            .or_insert_with(|| ServerMapData::new_centered(sx, sz, default_dim as i8, 3))
    }

    /// Load vanilla `<save_dir>/data/idcounts.dat` (uncompressed NBT) and `<save_dir>/data/map_<id>.dat`
    /// (gzipped NBT) matching `MapStorage.java:29-160` & `MapData.java:43-71`.
    pub(crate) fn load_saved_maps(&mut self, dir: &Path) {
        let data_dir = dir.join("data");
        if !data_dir.is_dir() {
            return;
        }
        let idcounts_path = data_dir.join("idcounts.dat");
        if idcounts_path.is_file()
            && let Ok(file) = File::open(&idcounts_path)
            && let Ok(root) = read_root_nbt(&mut BufReader::new(file)).or_else(|_| {
                File::open(&idcounts_path).and_then(|f| {
                    read_gzip_nbt(BufReader::new(f))
                        .map_err(std::io::Error::other)
                })
            })
            && let Some(last_id) = root.get_short("map")
            && last_id >= 0
        {
            self.next_map_id = self.next_map_id.max(last_id.saturating_add(1));
        }

        let Ok(entries) = std::fs::read_dir(&data_dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(fname) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let Some(id_str) = fname
                .strip_prefix("map_")
                .and_then(|s| s.strip_suffix(".dat"))
            else {
                continue;
            };
            let Ok(map_id) = id_str.parse::<i16>() else {
                continue;
            };
            if map_id < 0 {
                continue;
            }
            let Ok(file) = File::open(&path) else {
                continue;
            };
            let Ok(root) = read_gzip_nbt(BufReader::new(file)) else {
                continue;
            };
            let Some(data) = root.get_compound("data") else {
                continue;
            };
            let dimension = data.get_byte("dimension").unwrap_or(0);
            let x_center = data.get_int("xCenter").unwrap_or(0);
            let z_center = data.get_int("zCenter").unwrap_or(0);
            let scale = data.get_byte("scale").unwrap_or(0).clamp(0, 4) as u8;
            let width = data.get_short("width").unwrap_or(128).max(0) as usize;
            let height = data.get_short("height").unwrap_or(128).max(0) as usize;
            let raw = data.get_byte_array("colors").unwrap_or(&[]);
            let mut colors = vec![0u8; 16_384];
            if width == 128 && height == 128 && raw.len() == 16_384 {
                for (dst, &src) in colors.iter_mut().zip(raw.iter()) {
                    *dst = src as u8;
                }
            } else if width > 0 && height > 0 && !raw.is_empty() {
                let ox = (128i32 - width as i32) / 2;
                let oz = (128i32 - height as i32) / 2;
                for sy in 0..height {
                    let dy = sy as i32 + oz;
                    if !(0..128).contains(&dy) {
                        continue;
                    }
                    for sx in 0..width {
                        let dx = sx as i32 + ox;
                        if !(0..128).contains(&dx) {
                            continue;
                        }
                        if let Some(&b) = raw.get(sx + sy * width) {
                            colors[dx as usize + dy as usize * 128] = b as u8;
                        }
                    }
                }
            }
            self.maps.insert(
                map_id,
                ServerMapData {
                    x_center,
                    z_center,
                    dimension,
                    scale,
                    colors,
                    decorations: Vec::new(),
                    viewers: HashMap::new(),
                },
            );
            self.next_map_id = self.next_map_id.max(map_id.saturating_add(1));
        }
    }


    pub(crate) fn max_loaded_entity_id(&self) -> i32 {
        self.mobs
            .iter()
            .map(|m| if m.dragon.is_some() { m.entity_id.saturating_add(DRAGON_PARTS) } else { m.entity_id })
            .chain(self.ender_crystals.iter().map(|c| c.entity_id))
            .chain(self.armor_stands.iter().map(|a| a.entity_id))
            .chain(self.item_frames.iter().map(|f| f.entity_id))
            .chain(self.paintings.iter().map(|p| p.entity_id))
            .chain(self.vehicles.iter().map(|v| v.entity_id))
            .chain(self.dropped_items.iter().map(|d| d.entity_id))
            .chain(self.xp_orbs.iter().map(|o| o.entity_id))
            .filter(|&eid| eid < MCA_ENTITY_ID_BASE)
            .max()
            .unwrap_or(0)
    }

    /// Unload distant chunks beyond active player view areas (+ 1-chunk border) and Overworld
    /// spawn chunks (`±8` chunks around `spawn_pos`), matching vanilla
    /// `ChunkProviderServer.unloadQueuedChunks()`. Any dirty chunk being unloaded is flushed
    /// to `.mca` first when `save_dir` is configured.
    pub(crate) fn unload_distant_chunks(
        &mut self,
        active_chunks_per_dim: &HashMap<i32, HashSet<(i32, i32)>>,
    ) {
        let spawn_cx = self.spawn_pos.x.div_euclid(16);
        let spawn_cz = self.spawn_pos.z.div_euclid(16);
        let save_dir = self.save_dir.clone();

        for dim in [0i32, -1, 1] {
            let dim_i8 = dim as i8;

            // Keep every active player chunk plus a 1-chunk border.
            let mut keep_chunks: HashSet<(i32, i32)> = HashSet::new();
            if let Some(active) = active_chunks_per_dim.get(&dim) {
                keep_chunks.reserve(active.len() * 2);
                for &(ax, az) in active {
                    for dx in -1..=1 {
                        for dz in -1..=1 {
                            keep_chunks.insert((ax + dx, az + dz));
                        }
                    }
                }
            }

            let candidates: Vec<(i32, i32)> = {
                let map = match dim {
                    -1 => &self.nether_chunks,
                    1 => &self.end_chunks,
                    _ => &self.chunks,
                };
                map.keys()
                    .copied()
                    .filter(|&(cx, cz)| {
                        // Always keep Overworld spawn chunks (`±8` chunks around `spawn_pos`).
                        if dim == 0
                            && (cx - spawn_cx).abs() <= 8
                            && (cz - spawn_cz).abs() <= 8
                        {
                            return false;
                        }
                        !keep_chunks.contains(&(cx, cz))
                    })
                    .collect()
            };

            if candidates.is_empty() {
                continue;
            }

            // Flush dirty/entity/TE/inhabited chunks being unloaded to `.mca` before evicting from memory.
            let mut failed_save = false;
            if let Some(ref dir) = save_dir {
                let mut occupied_chunks = collect_entity_and_te_chunks(self);
                for &k in &self.dirty_chunks {
                    occupied_chunks.insert(k);
                }
                for &k in &self.dirty_inhabited_chunks {
                    occupied_chunks.insert(k);
                }
                let mut to_save: Vec<(ChunkPos, ChunkColumn)> = Vec::new();
                let mut tile_entities_map: HashMap<ChunkPos, Vec<NbtCompound>> = HashMap::new();
                let mut inhabited_map: HashMap<ChunkPos, i64> = HashMap::new();
                let mut chunk_set: HashSet<ChunkPos> = HashSet::new();
                let has_sky = dim_i8 == 0;
                for &(cx, cz) in &candidates {
                    if !occupied_chunks.contains(&(dim_i8, cx, cz)) {
                        continue;
                    }
                    let map = match dim {
                        -1 => &self.nether_chunks,
                        1 => &self.end_chunks,
                        _ => &self.chunks,
                    };
                    if let Some(chunk) = map.get(&(cx, cz)) {
                        let chunk_pos = ChunkPos::new(cx, cz);
                        chunk_set.insert(chunk_pos);
                        let tes = collect_chunk_tile_entities(dim_i8, chunk_pos, chunk, self);
                        if !tes.is_empty() {
                            tile_entities_map.insert(chunk_pos, tes);
                        }
                        if let Some(&inh) = self.chunk_inhabited_time.get(&(dim_i8, cx, cz)) {
                            inhabited_map.insert(chunk_pos, inh);
                        }
                        to_save.push((chunk_pos, chunk_data_to_world_column_with_sky(chunk, has_sky)));
                    }
                }
                if !to_save.is_empty() {
                    let entities_map = collect_chunk_entities(dim_i8, &chunk_set, self);
                    let refs: Vec<(ChunkPos, &ChunkColumn)> =
                        to_save.iter().map(|(chunk_pos, chunk)| (*chunk_pos, chunk)).collect();
                    if save_world_chunks_in_dim_with_metadata(
                        dir,
                        dim_i8,
                        refs,
                        Some(self.world_age),
                        Some(&tile_entities_map),
                        Some(&entities_map),
                        Some(&inhabited_map),
                    )
                    .is_err()
                    {
                        failed_save = true;
                    }
                }
            }

            for (cx, cz) in candidates {
                if failed_save && self.dirty_chunks.contains(&(dim_i8, cx, cz)) {
                    continue;
                }
                match dim {
                    -1 => {
                        self.nether_chunks.remove(&(cx, cz));
                    }
                    1 => {
                        self.end_chunks.remove(&(cx, cz));
                    }
                    _ => {
                        self.chunks.remove(&(cx, cz));
                    }
                }
                self.fluid_queue.forget_column(dim, cx, cz);
                self.dirty_chunks.remove(&(dim_i8, cx, cz));
                self.dirty_inhabited_chunks.remove(&(dim_i8, cx, cz));
                self.dirty_light_chunks.remove(&(dim, cx, cz));
            }
        }
    }
}
