//! Tick session clocks, HUD, first-person and third-person animations.

use crate::session::GameSession;
use crate::session::render_tile_entities::step_beacon_beam_scales;
use crate::session::render_world_fx::{step_boss_darken_sky, step_render_arm_angle};
use valkyria_audio::live_engine::MusicType;
use valkyria_entities::EntityKind;
use valkyria_physics::vehicles::wrap_angle_to_180_float as wrap_deg_180;
use valkyria_protocol::ClientPacket;
use valkyria_ui::tab_and_overlays::update_vignette_brightness;
use valkyria_world::{ClientWorld, blocks};

impl GameSession {
    pub(super) fn tick_session_timers(&mut self) {
        self.tick_count += 1;
        self.audio.tick();
        valkyria_ui::quad::advance_obfuscation_tick();
        if self.do_daylight_cycle {
            self.time_of_day = self.time_of_day.saturating_add(1);
        }
        self.world_border.tick(self.elapsed_secs * 1000.0);
        if self.spawned {
            self.flush_pending_gui_packets();
        }
        if self.dead_screen {
            self.death_screen_ticks = self.death_screen_ticks.saturating_add(1);
            self.camera_fx.is_dead = true;
            self.camera_fx.death_time = (self.death_screen_ticks as f32).min(20.0);
        } else {
            self.death_screen_ticks = 0;
            self.camera_fx.is_dead = false;
            self.camera_fx.death_time = 0.0;
        }
        self.camera_fx.renderer_update_count = self.tick_count as i32;
        if self.hurt_resistant_time > 0 {
            self.hurt_resistant_time -= 1;
        }
        let (blinking, last_hp) = self.health_tracker.update(
            self.health,
            self.hurt_resistant_time,
            self.tick_count as i32,
            (self.elapsed_secs * 1000.0) as i64,
        );
        self.heart_blinking = blinking;
        self.last_player_health_int = last_hp;
        if !self.spawned || self.any_screen_open() {
            // Exact vanilla `Minecraft.java:1443` (`displayGuiScreen`): keep `leftClickCounter = 10000`
            // while any GUI screen is open so closing a screen never mines through on the same click.
            self.left_click_counter = 10_000;
        } else if self.left_click_counter > 0 {
            // Exact vanilla `Minecraft.java:1420-1422` (`runTick`): decrement BEFORE click handling;
            // reset to 0 happens AFTER click handling in `sendClickBlockToController(holding_lmb)`!
            self.left_click_counter -= 1;
        }
        if self.right_click_delay > 0 {
            self.right_click_delay -= 1;
        }
        if let Some((_, dialog)) = &mut self.pending_resource_pack_prompt {
            dialog.tick();
        }
    }

    pub(super) fn tick_world_visuals(&mut self, world: &mut ClientWorld, yaw_deg: f32, pitch_deg: f32) {
        // 80-tick Beacon beam updates, remote crack 400-tick expiration & Iron Golem rose timers
        // (Moving Piston `TileEntityPiston.update` runs AFTER `self.physics.tick*` below, matching
        // vanilla 1.8.9 `World.updateEntities()`!)
        if self.tick_count.is_multiple_of(80) {
            self.tile_entities.refresh_all_beacons(world);
        }
        step_beacon_beam_scales(&mut self.beacon_beam_scale, &self.tile_entities);
        let now_tick = self.tick_count;
        let px_crack = self.physics.pos_x;
        let py_crack = self.physics.pos_y;
        let pz_crack = self.physics.pos_z;
        self.remote_cracks.retain(|_, (pos, _, created_tick)| {
            if now_tick.saturating_sub(*created_tick) > 400 {
                return false;
            }
            let st = world.get_block(pos.x, pos.y, pos.z);
            let block_id = blocks::block_id(st);
            // Vanilla `RenderGlobal.damagedBlocks`: keep TileEntity blocks (`54|63|68|130|144|146|176|177`)
            // so Pass 3b renders molded TESR `destroy_stage` cracks; only skip air & > 32 blocks away.
            if block_id == 0 {
                return false;
            }
            let dx = pos.x as f64 + 0.5 - px_crack;
            let dy = pos.y as f64 + 0.5 - py_crack;
            let dz = pos.z as f64 + 0.5 - pz_crack;
            dx * dx + dy * dy + dz * dz <= 32.0 * 32.0
        });
        self.golem_rose_ticks.retain(|_, t| {
            *t = t.saturating_sub(1);
            *t > 0
        });
        self.last_lightning_bolt_ticks = self.last_lightning_bolt_ticks.saturating_sub(1);
        // Smooth Wither/boss sky & fog darkening (`EntityRenderer.java:289-299`).
        self.prev_boss_darken_sky = self.boss_darken_sky;
        let has_wither = self
            .entities
            .iter()
            .any(|(_, ent)| matches!(ent.kind, EntityKind::Mob(64)));
        self.boss_darken_sky = step_boss_darken_sky(self.boss_darken_sky, has_wither);
        // First-person hand look-sway lag (`EntityPlayerSP.java:483-486`).
        if !self.render_arm_initialized {
            self.prev_render_arm_pitch = pitch_deg;
            self.render_arm_pitch = pitch_deg;
            self.prev_render_arm_yaw = yaw_deg;
            self.render_arm_yaw = yaw_deg;
            self.render_arm_initialized = true;
        } else {
            self.prev_render_arm_pitch = self.render_arm_pitch;
            self.prev_render_arm_yaw = self.render_arm_yaw;
            self.render_arm_pitch = step_render_arm_angle(self.render_arm_pitch, pitch_deg);
            self.render_arm_yaw = step_render_arm_angle(self.render_arm_yaw, yaw_deg);
        }
        // Advance 30-tick Elder Guardian `MobAppearance` (41) and 3-tick `PickupFx` (`CollectItem`).
        if let Some(age) = self.mob_appearance_age {
            if age + 1 >= 30 {
                self.mob_appearance_age = None;
            } else {
                self.mob_appearance_age = Some(age + 1);
            }
        }
        self.pickup_fx.retain_mut(|fx| {
            fx.age = fx.age.saturating_add(1);
            fx.age < fx.max_age
        });
        self.on_ladder_cached = self.physics.is_on_ladder(world);
    }

    pub(super) fn tick_particles_and_hud(&mut self, world: &mut ClientWorld) {
        self.particles.tick();
        self.vanilla_particles.tick_with_world(
            |world_x, world_y, world_z| valkyria_world::block_props(world.get_block(world_x, world_y, world_z)).solid_collision,
            |world_x, world_y, world_z| matches!(blocks::block_id(world.get_block(world_x, world_y, world_z)), 8 | 9),
        );
        self.tick_random_display_particles(world);
        self.tile_entities
            .tick_all([self.physics.pos_x, self.physics.pos_y, self.physics.pos_z]);
        self.weather.tick_client();
        for pop in &mut self.hotbar_pop_ticks {
            *pop = pop.saturating_sub(1);
        }
        self.torch_flicker.tick();
        self.titles.tick();
        // Exact vanilla `GuiIngame.updateTick` (`GuiIngame.java:845-861`):
        // trigger 40-tick held-item tooltip whenever held item changes (ignoring durability-only damage!),
        // and clear immediately when hand becomes empty.
        {
            let cur_opt = self.inventory.held_item().cloned();
            match (&cur_opt, &self.highlighting_item_stack) {
                (None, _) => {
                    self.titles.held_item_ticks_left = 0;
                    self.titles.held_item_name.clear();
                }
                (Some(cur), Some(prev))
                    if cur.item_id == prev.item_id
                        && cur.nbt == prev.nbt
                        && (valkyria_nbt::combat_and_enchants::item_max_durability(cur.item_id).is_some()
                            || cur.damage == prev.damage) =>
                {
                    // Same item (or only durability changed on damageable tool): `self.titles.tick()` already decremented!
                }
                (Some(_), _) => {
                    self.refresh_held_item_tooltip();
                }
            }
            self.highlighting_item_stack = cur_opt;
        }
    }

    pub(super) fn tick_sleep_and_music(&mut self, world: &ClientWorld) {
        if self.sleeping {
            self.sleep_ticks = self.sleep_ticks.saturating_add(1).min(100);
        } else if self.sleep_ticks > 0 {
            // Exact vanilla `EntityPlayer.onUpdate` (`sleepTimer` 100..110 fade-out on wake)
            self.sleep_ticks = self.sleep_ticks.saturating_add(1);
            if self.sleep_ticks >= 110 {
                self.sleep_ticks = 0;
            }
        }
        if self.spawned {
            let eye_pos = [
                self.physics.pos_x,
                self.physics.pos_y + f64::from(self.physics.eye_height()),
                self.physics.pos_z,
            ];
            let eye_brightness = self.player_eye_light_brightness(world, eye_pos);
            self.prev_vignette_brightness = update_vignette_brightness(self.prev_vignette_brightness, eye_brightness);
        }
        if let Some(credits) = &mut self.win_game_screen {
            credits.tick();
            if credits.finished {
                self.win_game_screen = None;
                let _ = self.client.send(ClientPacket::ClientStatus(0));
            }
        }
        // Vanilla 1.8.9 background MusicTicker (Credits / Overworld / Creative / Nether / End / EndBoss)
        // (`Minecraft.java:2455`: EndBoss whenever BossStatus is active — Ender Dragon 63 or Wither 64!)
        let has_boss = self
            .entities
            .iter()
            .any(|(_, e)| matches!(e.kind, EntityKind::Mob(63 | 64)));
        let music_type = if self.win_game_screen.is_some() {
            MusicType::Credits
        } else if self.dimension == -1 {
            MusicType::Nether
        } else if self.dimension == 1 {
            if has_boss { MusicType::EndBoss } else { MusicType::End }
        } else if self.capabilities.is_creative_mode && self.capabilities.allow_flying {
            MusicType::Creative
        } else {
            MusicType::Game
        };
        self.music_ticker.tick(&mut self.audio, music_type);
    }

    pub(super) fn tick_equipped_item_and_screens(&mut self) {
        // Exact vanilla 1.8.9 `ItemRenderer.updateEquippedItem()` (`ItemRenderer.java:439-462`):
        // Lower the old `item_to_render` at `-0.4/tick` when the current held stack or slot changed,
        // swap `item_to_render` only once `equip_progress < 0.1F`, then raise at `+0.4/tick`!
        self.prev_equip_progress = self.equip_progress;
        let current_held = self.inventory.held_item().cloned();
        let current_slot = i32::from(self.inventory.selected_hotbar.min(8));
        let changed = self.item_to_render != current_held;
        let target_prog = if changed { 0.0_f32 } else { 1.0_f32 };
        let delta_prog = (target_prog - self.equip_progress).clamp(-0.4, 0.4);
        self.equip_progress += delta_prog;
        if self.equip_progress < 0.1 {
            self.item_to_render = current_held;
            self.equipped_item_slot = current_slot;
        }
        self.achievement_toast.update(self.elapsed_secs);
        if let Some(ach) = &mut self.achievements_screen {
            ach.tick();
        }
        if let Some(book) = &mut self.book_screen {
            book.tick();
        }
        if let Some(sign) = &mut self.sign_editor {
            sign.tick();
        }
    }

    pub(super) fn tick_body_animation(&mut self, pre_move_x: f64, pre_move_z: f64, yaw_deg: f32) {
        // Exact vanilla 1.8.9 `EntityLivingBase.onUpdate` / `updateDistance` + `moveEntityWithHeading`:
        // smooth F5 third-person body yaw following movement/head turn and damped walk/flight limb swing
        // (vanilla 1.8.9 DOES swing limbs when flying horizontally; only zeroed while riding!).
        self.self_prev_render_yaw_offset = self.self_render_yaw_offset;
        self.self_prev_limb_swing_amount = self.self_limb_swing_amount;
        let move_dx = self.physics.pos_x - pre_move_x;
        let move_dz = self.physics.pos_z - pre_move_z;
        let move_dist_sq = (move_dx * move_dx + move_dz * move_dz) as f32;
        if self.riding.is_riding()
            && let Some(mount_id) = self.riding.mounted_vehicle_id()
            && let Some(mount) = self.entities.get(mount_id)
            && matches!(mount.kind, EntityKind::Mob(_) | EntityKind::Player { .. })
        {
            self.self_render_yaw_offset = mount.render_yaw_offset;
        } else {
            let mut target_body_yaw = self.self_render_yaw_offset;
            if move_dist_sq > 0.002_500_000_2 {
                target_body_yaw = (move_dz.atan2(move_dx) as f32).to_degrees() - 90.0;
            }
            if self.swing_progress > 0.0 {
                target_body_yaw = yaw_deg;
            }
            let body_delta = wrap_deg_180(target_body_yaw - self.self_render_yaw_offset);
            self.self_render_yaw_offset += body_delta * 0.3;
            let head_diff = wrap_deg_180(yaw_deg - self.self_render_yaw_offset).clamp(-75.0, 75.0);
            self.self_render_yaw_offset = yaw_deg - head_diff;
            if head_diff * head_diff > 2500.0 {
                self.self_render_yaw_offset += head_diff * 0.2;
            }
        }
        while self.self_render_yaw_offset - self.self_prev_render_yaw_offset < -180.0 {
            self.self_prev_render_yaw_offset -= 360.0;
        }
        while self.self_render_yaw_offset - self.self_prev_render_yaw_offset >= 180.0 {
            self.self_prev_render_yaw_offset += 360.0;
        }
        let target_limb = if self.riding.is_riding() {
            0.0
        } else {
            (move_dist_sq.sqrt() * 4.0).min(1.0)
        };
        self.self_limb_swing_amount += (target_limb - self.self_limb_swing_amount) * 0.4;
        self.self_limb_swing += self.self_limb_swing_amount;
    }
}
