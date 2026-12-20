//! Local player vitals, position corrections, game mode changes and combat notices.

use crate::session::GameSession;
use valkyria_audio::SoundCategory;
use valkyria_chat::spans_to_plain_text;
use valkyria_core::BlockPos;
use valkyria_protocol::{ClientPacket, CombatEvent, decode_s42_combat_event_tail};
use valkyria_world::{BlockBreakTracker, ClientWorld, blocks};

impl GameSession {
    pub(super) fn handle_update_health_packet(&mut self, health: f32, food: i32, saturation: f32) {
        let health = if health.is_finite() { health } else { self.health };
        // Exact vanilla `EntityPlayerSP.setPlayerSPHealth` (`EntityPlayerSP.java:233-252`):
        // use dedicated `has_valid_health` flag so the initial `S06` after join/respawn
        // silently initializes HP without triggering a fake red hurt-camera shake!
        if self.has_valid_health {
            if health < self.health {
                self.camera_fx.hurt_time = 10.0;
                self.camera_fx.max_hurt_time = 10.0;
                self.hurt_resistant_time = 20;
                self.overlay_combo_count = 0;
            } else if health > self.health {
                // Healing sets `hurtResistantTime = maxHurtResistantTime / 2` (10) so hearts blink white.
                self.hurt_resistant_time = 10;
            }
        } else {
            self.has_valid_health = true;
        }
        self.health = health;
        self.food = food.clamp(0, 20);
        self.food_saturation = if saturation.is_finite() {
            saturation.max(0.0)
        } else {
            self.food_saturation
        };
        self.physics.food_level = self.food;
        if health <= 0.0 {
            if !self.dead_screen {
                self.death_screen_ticks = 0;
            }
            if let Some(window_id) = self.screen.window_id() {
                let _ = self.client.send(ClientPacket::CloseWindow(window_id));
            }
            self.dead_screen = true;
            self.dismiss_player_screens();
            self.achievements_screen = None;
            self.stats_screen = None;
            self.sleeping = false;
            self.sleep_ticks = 0;
            self.sleep_bed_pos = None;
            self.usable_items.clear_item_use();
            self.mining = BlockBreakTracker::new();
            self.physics.sprinting = false;
            self.physics.sneaking = false;
            self.physics.server_sprint_state = false;
            self.physics.server_sneak_state = false;
            self.physics.position_update_ticks = 0;
            self.physics.sprinting_ticks_left = 0;
        } else if self.dead_screen {
            self.dead_screen = false;
            self.death_screen_ticks = 0;
            self.death_message = None;
        }
    }

    pub(super) fn handle_change_game_state_packet(&mut self, reason: u8, value: f32) {
        match reason {
            0 => {
                // Exact vanilla `NetHandlerPlayClient.handleChangeGameState` (`NetHandlerPlayClient.java:1037-1039`
                // + `S2BPacketChangeGameState.MESSAGE_NAMES[0] = "tile.bed.notValid"`).
                if self.chat_visibility < 2 {
                    self.push_chat_json_vanilla(r#"{"translate":"tile.bed.notValid"}"#);
                }
            }
            3 => {
                // Exact vanilla `NetHandlerPlayClient.java:1036, 1048`:
                // `int var5 = MathHelper.floor_float(value + 0.5F); GameType.getByID(var5)`
                // (unknown IDs fall back to Survival `0`, NOT clamped to Spectator `3`!).
                let gm_id = (value + 0.5).floor() as i32;
                self.apply_game_mode(if (0..=3).contains(&gm_id) { gm_id as u8 } else { 0 });
                if self.screen.is_player_inventory() && self.screen.is_creative() != (self.gamemode == 1) {
                    self.show_player_inventory();
                }
            }
            4 => {
                // Vanilla 1.8.9 S2B reason 4: Enter End Poem / Credits (`GuiWinGame`)
                self.win_game_screen = Some(Self::load_vanilla_end_credits(&self.username, &self.client_jar_path));
            }
            5 => {
                // Exact vanilla `NetHandlerPlayClient.java:1051-1078`: Demo help chat messages
                let demo_msg = if value == 101.0 {
                    Some("Use W, A, S, D to move")
                } else if value == 102.0 {
                    Some("Press SPACE to jump")
                } else if value == 103.0 {
                    Some("Press E to open your inventory")
                } else {
                    None
                };
                if let Some(msg) = demo_msg
                    && self.chat_visibility < 2
                {
                    let json = format!(r#"{{"text":"{msg}"}}"#);
                    self.push_chat_json_vanilla(&json);
                }
            }
            6 => {
                let eye_pos = [
                    self.physics.pos_x,
                    self.physics.pos_y + f64::from(self.physics.eye_height()),
                    self.physics.pos_z,
                ];
                self.audio.play_sound_event(
                    "random.successful_hit",
                    SoundCategory::Players,
                    Some(eye_pos),
                    0.18,
                    0.45,
                );
            }
            10 => {
                // Vanilla `NetHandlerPlayClient.handleChangeGameState(10)`:
                // Elder Guardian Mining Fatigue curse spawns `MobAppearance` (41) + curse sound!
                self.mob_appearance_age = Some(0);
                self.audio.play_sound_event(
                    "mob.guardian.curse",
                    SoundCategory::Mobs,
                    Some([self.physics.pos_x, self.physics.pos_y, self.physics.pos_z]),
                    1.0,
                    1.0,
                );
            }
            _ => {
                self.weather.apply_game_state(reason, value);
            }
        }
    }

    pub(super) fn handle_set_experience_packet(&mut self, bar: f32, level: i32) {
        self.xp_bar = if bar.is_finite() { bar.clamp(0.0, 1.0) } else { 0.0 };
        self.xp_level = level.max(0);
        self.anvil_state.player_level = self.xp_level;
        self.enchanting_state.player_level = self.xp_level;
        self.refresh_anvil_affordability();
    }

    pub(super) fn handle_player_pos_look_packet(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        flags: u8,
    ) -> Option<(f64, f64, f64, f32, f32)> {
        let nx = if (flags & 0x01) != 0 { self.physics.pos_x + x } else { x };
        let ny = if (flags & 0x02) != 0 { self.physics.pos_y + y } else { y };
        let nz = if (flags & 0x04) != 0 { self.physics.pos_z + z } else { z };
        // Exact vanilla `NetHandlerPlayClient.handlePlayerPosLook` (`NetHandlerPlayClient.java:549-561`)
        // calls `player.setPositionAndRotation(x, y, z, yaw, pitch)` -> `setRotation(yaw, pitch)`
        // which wraps BOTH yaw and pitch via `% 360.0F` without clamping pitch, then echoes on C06!
        let nyaw = (if (flags & 0x08) != 0 {
            self.physics.yaw + yaw
        } else {
            yaw
        }) % 360.0;
        let npitch = (if (flags & 0x10) != 0 {
            self.physics.pitch + pitch
        } else {
            pitch
        }) % 360.0;
        if !nx.is_finite() || !ny.is_finite() || !nz.is_finite() || !nyaw.is_finite() || !npitch.is_finite() {
            return None;
        }

        self.physics.set_position(nx, ny, nz);
        self.physics.prev_pos_x = nx;
        self.physics.prev_pos_y = ny;
        self.physics.prev_pos_z = nz;
        self.physics.yaw = nyaw;
        self.physics.pitch = npitch;
        self.physics.prev_yaw = nyaw;
        self.physics.prev_pitch = npitch;
        self.render_arm_initialized = false;
        if !self.spawned {
            self.self_render_yaw_offset = nyaw;
            self.self_prev_render_yaw_offset = nyaw;
            self.self_limb_swing_amount = 0.0;
            self.self_prev_limb_swing_amount = 0.0;
        }
        if (flags & 0x01) == 0 {
            self.physics.motion_x = 0.0;
        }
        if (flags & 0x02) == 0 {
            self.physics.motion_y = 0.0;
        }
        if (flags & 0x04) == 0 {
            self.physics.motion_z = 0.0;
        }
        self.spawned = true;

        let _ = self.client.send(ClientPacket::PlayerPosLook {
            x: nx,
            y: ny,
            z: nz,
            yaw: nyaw,
            pitch: npitch,
            on_ground: false,
        });

        let eye_h = f64::from(self.physics.eye_height());
        Some((nx, ny + eye_h, nz, nyaw, npitch))
    }

    pub(super) fn handle_use_bed_packet(&mut self, world: &mut ClientWorld, entity_id: i32, pos: BlockPos) {
        if entity_id == self.self_entity_id {
            // Exact vanilla `EntityPlayer.trySleep` (`EntityPlayer.java:1115-1143`):
            // shrink collision box to `0.2 x 0.2` and offset position toward the bed head!
            self.sleeping = true;
            self.sleep_ticks = 0;
            self.sleep_bed_pos = Some(pos);
            self.physics.sleeping = true;
            self.physics.set_size(0.2, 0.2);
            let bed_state = world.get_block(pos.x, pos.y, pos.z);
            let (ox, oz) = if blocks::block_id(bed_state) == 26 {
                match bed_state & 3 {
                    0 => (0.5, 0.9), // SOUTH (+Z)
                    1 => (0.1, 0.5), // WEST (-X)
                    2 => (0.5, 0.1), // NORTH (-Z)
                    3 => (0.9, 0.5), // EAST (+X)
                    _ => (0.5, 0.5),
                }
            } else {
                (0.5, 0.5)
            };
            self.chat_input.open_with("");
            self.tab_complete.reset();
            self.chat.reset_scroll();
            self.physics
                .set_position(pos.x as f64 + ox, pos.y as f64 + 0.6875, pos.z as f64 + oz);
            self.physics.motion_x = 0.0;
            self.physics.motion_y = 0.0;
            self.physics.motion_z = 0.0;
        } else if let Some(ent) = self.entities.get_mut(entity_id) {
            // Exact vanilla `NetHandlerPlayClient.handleUseBed` (`EntityPlayer.trySleep`) for remote players!
            ent.sleeping_bed_pos = Some([pos.x, pos.y, pos.z]);
            ent.width = 0.2;
            ent.height = 0.2;
            let bed_state = world.get_block(pos.x, pos.y, pos.z);
            let (ox, oz) = if blocks::block_id(bed_state) == 26 {
                match bed_state & 3 {
                    0 => (0.5, 0.9), // SOUTH (+Z)
                    1 => (0.1, 0.5), // WEST (-X)
                    2 => (0.5, 0.1), // NORTH (-Z)
                    3 => (0.9, 0.5), // EAST (+X)
                    _ => (0.5, 0.5),
                }
            } else {
                (0.5, 0.5)
            };
            ent.x = pos.x as f64 + ox;
            ent.y = pos.y as f64 + 0.6875;
            ent.z = pos.z as f64 + oz;
            ent.prev_x = ent.x;
            ent.prev_y = ent.y;
            ent.prev_z = ent.z;
            ent.target_x = ent.x;
            ent.target_y = ent.y;
            ent.target_z = ent.z;
            ent.vx = 0.0;
            ent.vy = 0.0;
            ent.vz = 0.0;
        }
    }

    pub(super) fn handle_combat_event_packet(&mut self, event: i32, raw_tail: Vec<u8>) {
        if let Some(ev) = decode_s42_combat_event_tail(event, &raw_tail) {
            match ev {
                CombatEvent::EnterCombat => {
                    log::debug!("CombatEvent: EnterCombat");
                }
                CombatEvent::EndCombat { duration, entity_id } => {
                    log::debug!("CombatEvent: EndCombat duration={} killer_eid={}", duration, entity_id);
                }
                CombatEvent::EntityDied {
                    player_id,
                    entity_id,
                    message,
                } => {
                    let parsed = spans_to_plain_text(&self.parse_chat_json_localized(&message));
                    let death_msg = if parsed.is_empty() { message } else { parsed };
                    if player_id == self.self_entity_id {
                        log::info!("Player died (killer_eid={}): {}", entity_id, death_msg);
                        self.death_message = Some(death_msg);
                    } else {
                        log::debug!(
                            "CombatEvent: EntityDied player_eid={} killer_eid={}: {}",
                            player_id,
                            entity_id,
                            death_msg
                        );
                    }
                }
            }
        }
    }
}
