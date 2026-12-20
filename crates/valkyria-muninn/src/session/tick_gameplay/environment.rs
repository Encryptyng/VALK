//! Player interaction with precipitation, fluids, moving blocks and portals.

use crate::session::SessionScreen;
use super::{column_precip_height, is_eye_in_water_189};
use crate::session::GameSession;
use valkyria_audio::SoundCategory;
use valkyria_core::BlockPos;
use valkyria_mesher::smooth_light::SmoothLightSource;
use valkyria_nbt::combat_and_enchants::{EnchantmentId, extract_applied_enchantments};
use valkyria_particles::sky_mesh::{BiomePrecipitation, biome_precipitation_at_height};
use valkyria_world::{ClientWorld, blocks};

impl GameSession {
    pub(super) fn tick_potion_effects(&mut self) {
        self.potions.tick_client();
        // Both client worlds receive movement attributes from the server. An
        // effect packet may precede the matching S20, including in singleplayer.
        self.physics.speed_potion_level = 0;
        self.physics.slowness_potion_level = 0;
        self.physics.jump_boost_level = self.potions.jump_boost_level_signed();
        self.physics.has_blindness = self.potions.has_blindness();
    }

    pub(super) fn tick_air(&mut self, world: &ClientWorld) {
        // Track underwater eye submersion (`Entity.java:833-846`: `eye_height()`, `pct - 1/9`).
        self.eye_in_water = is_eye_in_water_189(
            world,
            self.physics.pos_x,
            self.physics.pos_y,
            self.physics.pos_z,
            self.physics.eye_height(),
        );
        // When connected to a server (MP or integrated SP), server `S1C` index 1 air updates are
        // authoritative (preserving Respiration I–III & `-20..=0` drowning ticks without fighting
        // server metadata). Only run local air simulation when offline/disconnected.
        if !self.is_connected() {
            if self.eye_in_water
                && !self.potions.has_effect(13)
                && self.gamemode != 1
                && self.gamemode != 3
                && !self.capabilities.disable_damage
            {
                let resp_lvl = self
                    .inventory
                    .slots
                    .get(5)
                    .and_then(|s| s.as_ref())
                    .and_then(|st| {
                        extract_applied_enchantments(st)
                            .into_iter()
                            .find(|e| e.id == EnchantmentId::Respiration)
                            .map(|e| e.level)
                    })
                    .unwrap_or(0);
                let should_drain =
                    resp_lvl == 0 || (self.world_event_rng.next_float() * (f32::from(resp_lvl) + 1.0)) < 1.0;
                if should_drain {
                    self.air_ticks -= 1;
                }
                if self.air_ticks <= -20 {
                    self.air_ticks = 0;
                    for _ in 0..8 {
                        let ox = self.world_event_rng.next_float() - self.world_event_rng.next_float();
                        let oy = self.world_event_rng.next_float() - self.world_event_rng.next_float();
                        let oz = self.world_event_rng.next_float() - self.world_event_rng.next_float();
                        self.vanilla_particles.handle_s2a_packet(
                            4, // WATER_BUBBLE
                            false,
                            [
                                self.physics.pos_x as f32 + ox,
                                self.physics.pos_y as f32 + oy,
                                self.physics.pos_z as f32 + oz,
                            ],
                            [
                                self.physics.motion_x as f32,
                                self.physics.motion_y as f32,
                                self.physics.motion_z as f32,
                            ],
                            1.0,
                            0,
                            &[],
                        );
                    }
                }
            } else {
                self.air_ticks = 300;
            }
        }
    }

    pub(super) fn tick_weather_audio(&mut self, world: &ClientWorld, (px_i, pz_i): (i32, i32)) {
        // Vanilla 1.8.9 client-side weather (`EntityRenderer.addRainParticles`) & cave (`WorldClient.playMoodSoundAndCheckLight`) ambience
        if self.spawned {
            // Smooth underground/cave fog darkening (`EntityRenderer.java:261, 282-285`):
            // `target = world.getLightBrightness(new BlockPos(entity)) * (1 - rd/32) + rd/32` (feet block!).
            self.fog_color_2 = self.fog_color_1;
            let player_feet_y_i = self.physics.pos_y.floor() as i32;
            let feet_light_b = self.world_light_brightness_at(world, px_i, player_feet_y_i, pz_i, 0.0);
            let rd_frac = (self.last_render_distance.clamp(2, 32) as f32) / 32.0;
            let fog_target = (feet_light_b * (1.0 - rd_frac) + rd_frac).clamp(0.0, 1.0);
            self.fog_color_1 += (fog_target - self.fog_color_1) * 0.1;

            if self.dimension == 0 && self.weather.rain_strength > 0.0 && self.particle_setting < 2 {
                // Exact `EntityRenderer.addRainParticles` (`EntityRenderer.java:1209-1228`):
                // Fast graphics halves `rain_strength` BEFORE squaring (`1/4` sample count!).
                let mut rain_eff = self.weather.rain_strength;
                if !self.fancy_clouds {
                    rain_eff *= 0.5;
                }
                let mut sample_count = (100.0 * rain_eff * rain_eff) as i32;
                if self.particle_setting == 1 {
                    sample_count >>= 1;
                }
                let (player_precip_y, _) = column_precip_height(world, px_i, pz_i);
                let mut hit_count = 0i32;
                let mut hit_pos = [px_i as f64 + 0.5, self.physics.pos_y, pz_i as f64 + 0.5];
                for _ in 0..sample_count.clamp(0, 100) {
                    let rx = px_i + (self.world_event_rng.next_float() * 10.0) as i32
                        - (self.world_event_rng.next_float() * 10.0) as i32;
                    let rz = pz_i + (self.world_event_rng.next_float() * 10.0) as i32
                        - (self.world_event_rng.next_float() * 10.0) as i32;
                    let (top_y, top_bid) = column_precip_height(world, rx, rz);
                    if top_bid == 0
                        || top_y > player_feet_y_i + 10
                        || top_y < player_feet_y_i - 10
                        || biome_precipitation_at_height(world.get_biome_id(rx, rz), top_y) != BiomePrecipitation::Rain
                    {
                        continue;
                    }
                    let r_x = self.world_event_rng.next_float();
                    let r_z = self.world_event_rng.next_float();
                    let splash_pos = [rx as f32 + r_x, top_y as f32 + 0.1, rz as f32 + r_z];
                    if matches!(top_bid, 10 | 11) {
                        // Rain hitting lava spawns `SmokeNormal` (11), `EntityRenderer.java:1241-1252`.
                        self.vanilla_particles
                            .handle_s2a_packet(11, false, splash_pos, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    } else {
                        hit_count += 1;
                        if (self.world_event_rng.next_float() * hit_count as f32) as i32 == 0 {
                            // Exact `EntityRenderer.java:1257`: `var17 = var15.down()`, so
                            // `var8 = var17.getY() + 0.1F + maxY - 1.0 = (top_y - 1) + 0.1` for full blocks.
                            hit_pos = [
                                rx as f64 + f64::from(r_x),
                                (top_y - 1) as f64 + 0.1,
                                rz as f64 + f64::from(r_z),
                            ];
                        }
                        // Rain hitting solid/water tops spawns `WaterDrop` (39), `EntityRenderer.java:1261-1271`.
                        self.vanilla_particles
                            .handle_s2a_packet(39, false, splash_pos, [0.0, 0.0, 0.0], 0.0, 0, &[]);
                    }
                }
                if hit_count > 0 {
                    let roll = (self.world_event_rng.next_float() * 3.0) as i32;
                    let prev_cnt = self.rain_sound_counter;
                    self.rain_sound_counter += 1;
                    if roll < prev_cnt {
                        self.rain_sound_counter = 0;
                        // Exact `EntityRenderer.java:1278-1282`: muffled ONLY when hit_y > feet_y + 1
                        // AND player's own column precipitation height > floor(player_y)!
                        let roofed = hit_pos[1] > (player_feet_y_i + 1) as f64 && player_precip_y > player_feet_y_i;
                        let (vol, pitch) = if roofed { (0.1, 0.5) } else { (0.2, 1.0) };
                        self.audio.play_sound_event(
                            "ambient.weather.rain",
                            SoundCategory::Weather,
                            Some(hit_pos),
                            vol,
                            pitch,
                        );
                    }
                }
            }
        }
    }

    pub(super) fn tick_moving_pistons(&mut self, world: &mut ClientWorld) {
        // Exact vanilla 1.8.9 `World.updateEntities()` -> `TileEntityPiston.update()`
        // (`TileEntityPiston.java:80-150`, `BlockPistonMoving.getBoundingBox`):
        // runs AFTER `EntityPlayerSP.onUpdate()` (`physics.tick` + walking packets), using the
        // single-face swept AABB, finalize `0.25F` push (`0.1875 + 0.0625`), and Block `36`
        // client-side materialization into `mp.stored_state`.
        if !world.moving_pistons.is_empty() {
            let piston_moving_swept_aabb =
                |pos: BlockPos, facing: u8, extending: bool, progress_arg: f32| -> Option<([f64; 3], [f64; 3])> {
                    let f = if extending {
                        1.0_f32 - progress_arg
                    } else {
                        progress_arg - 1.0_f32
                    };
                    let (dx, dy, dz) = match facing {
                        0 => (0_i32, -1_i32, 0_i32),
                        1 => (0, 1, 0),
                        2 => (0, 0, -1),
                        3 => (0, 0, 1),
                        4 => (-1, 0, 0),
                        5 => (1, 0, 0),
                        _ => return None,
                    };
                    let mut min_x = pos.x as f64;
                    let mut min_y = pos.y as f64;
                    let mut min_z = pos.z as f64;
                    let mut max_x = pos.x as f64 + 1.0;
                    let mut max_y = pos.y as f64 + 1.0;
                    let mut max_z = pos.z as f64 + 1.0;
                    if dx < 0 {
                        min_x -= (dx as f32 * f) as f64;
                    } else {
                        max_x -= (dx as f32 * f) as f64;
                    }
                    if dy < 0 {
                        min_y -= (dy as f32 * f) as f64;
                    } else {
                        max_y -= (dy as f32 * f) as f64;
                    }
                    if dz < 0 {
                        min_z -= (dz as f32 * f) as f64;
                    } else {
                        max_z -= (dz as f32 * f) as f64;
                    }
                    Some((
                        [min_x.min(max_x), min_y.min(max_y), min_z.min(max_z)],
                        [min_x.max(max_x), min_y.max(max_y), min_z.max(max_z)],
                    ))
                };

            let can_push_player = !self.riding.is_riding() && self.camera_entity_id.is_none() && self.gamemode != 3;
            let snapshot: Vec<_> = world.moving_pistons.values().cloned().collect();
            let finalized = world.tick_moving_pistons();
            for mp in snapshot {
                let is_slime = blocks::block_id(mp.stored_state) == 165;
                if finalized.contains(&mp.pos) {
                    // `lastProgress >= 1.0F`: `launchWithSlimeBlock(1.0F, 0.25F)`, then materialize block!
                    if can_push_player
                        && let Some((pmin, pmax)) = piston_moving_swept_aabb(mp.pos, mp.facing, mp.extending, 1.0)
                    {
                        let _ = self.physics.resolve_moving_piston_push_189(
                            world,
                            pmin,
                            pmax,
                            mp.facing,
                            mp.extending,
                            is_slime,
                            0.25_f64 - 0.0625_f64,
                        );
                    }
                    if blocks::block_id(world.get_block(mp.pos.x, mp.pos.y, mp.pos.z)) == 36 {
                        world.apply_block_change(mp.pos.x, mp.pos.y, mp.pos.z, mp.stored_state);
                    }
                } else if can_push_player
                    && let Some(updated) = world.moving_pistons.get(&mp.pos).cloned()
                    && updated.extending
                    && let Some((pmin, pmax)) =
                        piston_moving_swept_aabb(updated.pos, updated.facing, updated.extending, updated.progress)
                {
                    let step_delta = f64::from(updated.progress - updated.prev_progress);
                    let _ = self.physics.resolve_moving_piston_push_189(
                        world,
                        pmin,
                        pmax,
                        updated.facing,
                        updated.extending,
                        is_slime,
                        step_delta,
                    );
                }
            }
        }
    }

    pub(super) fn tick_fire_and_water(&mut self, world: &ClientWorld, (px_i, pz_i): (i32, i32)) -> bool {
        // Exact vanilla 1.8.9 `Entity.moveEntity` / `EntityPlayerSP.onLivingUpdate` AABB checks for
        // Fire (`51`), Lava (`10|11`), Water extinguish (`8|9` + `"random.fizz"`), and Nether Portal (`90`).
        let check_bb = self.physics.bb.contract(0.001, 0.001, 0.001);
        let min_bx = check_bb.min_x.floor() as i32;
        let max_bx = check_bb.max_x.floor() as i32;
        let min_by = check_bb.min_y.floor().clamp(0.0, 255.0) as i32;
        let max_by = check_bb.max_y.floor().clamp(0.0, 255.0) as i32;
        let min_bz = check_bb.min_z.floor() as i32;
        let max_bz = check_bb.max_z.floor() as i32;
        let mut touching_fire = false;
        let mut touching_lava = false;
        let mut touching_water = self.physics.in_water;
        let mut touching_portal = false;
        for block_x in min_bx..=max_bx {
            for block_y in min_by..=max_by {
                for block_z in min_bz..=max_bz {
                    match blocks::block_id(world.get_block(block_x, block_y, block_z)) {
                        51 => touching_fire = true,
                        10 | 11 => touching_lava = true,
                        8 | 9 => touching_water = true,
                        90 => touching_portal = true,
                        _ => {}
                    }
                }
            }
        }
        // Exact vanilla `Entity.isWet()` (`Entity.java:620-636, 785`) + `EntityPlayer.fireResistance = 20`:
        // Check height-dependent biome rain (snowline above y~95 in Extreme Hills does NOT extinguish!)
        // and open-sky precipitation column height at feet/head.
        let feet_y_i = self.physics.pos_y.floor() as i32;
        let head_y_i = (self.physics.bb.min_y + f64::from(self.physics.height)).floor() as i32;
        let (col_precip_y, _) = column_precip_height(world, px_i, pz_i);
        let in_rain = self.dimension == 0
            && self.weather.rain_strength > 0.2
            && ((col_precip_y <= feet_y_i
                && biome_precipitation_at_height(world.get_biome_id(px_i, pz_i), feet_y_i)
                    == BiomePrecipitation::Rain)
                || (col_precip_y <= head_y_i
                    && biome_precipitation_at_height(world.get_biome_id(px_i, pz_i), head_y_i)
                        == BiomePrecipitation::Rain));
        if touching_water || in_rain {
            if self.fire_ticks > 0 || self.on_fire {
                let fizz_pitch = 1.6 + (self.world_event_rng.next_float() - self.world_event_rng.next_float()) * 0.4;
                self.audio.play_sound_event(
                    "random.fizz",
                    SoundCategory::Players,
                    Some([self.physics.pos_x, self.physics.pos_y, self.physics.pos_z]),
                    0.7,
                    fizz_pitch,
                );
            }
            self.fire_ticks = -20;
            self.on_fire = false;
        } else if !self.capabilities.disable_damage {
            if self.fire_ticks > 0 {
                self.fire_ticks -= 1;
            }
            if touching_lava {
                self.fire_ticks = self.fire_ticks.max(300);
            } else if touching_fire {
                // Exact vanilla `Entity.moveEntity` (`Entity.java:624-627`): increment from `-fireResistance` (-20);
                // ignite for 8 seconds (160 ticks) only when reaching `0`!
                self.fire_ticks += 1;
                if self.fire_ticks == 0 {
                    self.fire_ticks = 160;
                }
            } else if self.fire_ticks <= 0 {
                self.fire_ticks = -20;
            }
        } else {
            self.fire_ticks = -20;
        }
        touching_portal
    }

    pub(super) fn tick_portal_overlay(&mut self, touching_portal: bool) {
        self.prev_time_in_portal = self.time_in_portal;
        let has_nausea = self.potions.has_effect(9);
        // Exact vanilla `Entity.setPortal` + `EntityPlayerSP.onLivingUpdate` (`EntityPlayerSP.java:507-540`):
        // - While `time_until_portal > 0`, touching a portal only refreshes cooldown (no immediate re-swirl).
        // - While `in_portal` (`touching_portal && time_until_portal == 0`), close non-pausing GUIs EVERY tick!
        let in_portal = if touching_portal {
            if self.time_until_portal > 0 {
                self.time_until_portal = 10;
                false
            } else {
                true
            }
        } else {
            false
        };
        if in_portal {
            if self.any_screen_open() && !matches!(self.screen, SessionScreen::PauseMenu) {
                self.close_active_screen();
            }
            if self.time_in_portal == 0.0 {
                let pitch = self.world_event_rng.next_float() * 0.4 + 0.8;
                self.audio
                    .play_sound_event("portal.trigger", SoundCategory::Ambient, None, 0.25, pitch);
            }
            self.time_in_portal = (self.time_in_portal + 0.0125).min(1.0);
        } else if has_nausea {
            // Exact vanilla `EntityPlayerSP.onLivingUpdate`: Nausea ramps `timeInPortal` at 0.006666667/tick!
            let nausea_dur = self.potions.get(9).map(|e| e.duration_ticks).unwrap_or(0);
            if nausea_dur > 60 {
                self.time_in_portal = (self.time_in_portal + 0.006_666_667).min(1.0);
            } else {
                self.time_in_portal = (self.time_in_portal - 0.05).max(0.0);
            }
        } else if self.time_in_portal > 0.0 {
            self.time_in_portal = (self.time_in_portal - 0.05).max(0.0);
        }
        if self.time_until_portal > 0 {
            self.time_until_portal -= 1;
        }
        self.camera_fx.prev_time_in_portal = self.prev_time_in_portal;
        self.camera_fx.time_in_portal = self.time_in_portal;
        self.camera_fx.has_nausea = has_nausea;
    }
}
