//! Click edges, held mining, item use and arm swing timing.

use super::arm_swing_animation_end;
use crate::session::GameSession;
use crate::session::caches::TickActions;
use valkyria_audio::SoundCategory;
use valkyria_core::{BlockPos, Face};
use valkyria_entities::EntityHit;
use valkyria_nbt::combat_and_enchants::{EnchantmentId, extract_applied_enchantments};
use valkyria_physics::PlayerInput;
use valkyria_protocol::ClientPacket;
use valkyria_world::lighting::relight_at;
use valkyria_world::{BlockHit, ClientWorld, MiningEvent, blocks};

/// Values sampled before input processing, shared with the held-button phase.
pub(super) struct ClickOutcome {
    held_id: i16,
    is_creative: bool,
    eye_in_water_mine: bool,
    lmb_attacked_or_swung: bool,
    did_fresh_block_click: bool,
    pub(super) started_use: bool,
}

impl GameSession {
    pub(super) fn prepare_mining(&mut self, haste_lvl: u8, fatigue_lvl: u8) {
        let eff_lvl = self
            .inventory
            .held_item()
            .and_then(|st| {
                extract_applied_enchantments(st)
                    .into_iter()
                    .find(|e| e.id == EnchantmentId::Efficiency)
                    .map(|e| e.level.max(0) as u8)
            })
            .unwrap_or(0);
        let aqua_affinity = self.inventory.slots[5].as_ref().is_some_and(|st| {
            extract_applied_enchantments(st)
                .iter()
                .any(|e| e.id == EnchantmentId::AquaAffinity && e.level > 0)
        });
        self.physics.depth_strider_level = self.inventory.slots[8]
            .as_ref()
            .and_then(|st| {
                extract_applied_enchantments(st)
                    .into_iter()
                    .find(|e| e.id == EnchantmentId::DepthStrider)
                    .map(|e| e.level.clamp(0, 3) as u8)
            })
            .unwrap_or(0);
        self.mining.set_efficiency_level(eff_lvl);
        self.mining.set_haste_level(haste_lvl);
        self.mining.set_mining_fatigue_level(fatigue_lvl);
        self.mining.set_aqua_affinity(aqua_affinity);
        // Exact vanilla `PlayerControllerMP.isHittingPosition` (`PlayerControllerMP.java:253-263`):
        // hash item ID, full NBT tag equality (`areItemStackTagsEqual`), and metadata when `!isDamageable`.
        let held_sig = match self.inventory.held_item() {
            None => 0u64,
            Some(st) => {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                st.item_id.hash(&mut h);
                if !st.is_damageable() {
                    st.damage.hash(&mut h);
                }
                if let Some(ref nbt) = st.nbt {
                    let mut wire = Vec::new();
                    let _ = valkyria_nbt::write_optional_nbt(&mut wire, Some(nbt));
                    wire.hash(&mut h);
                }
                h.finish().max(1)
            }
        };
        self.mining.set_held_item_signature(Some(held_sig));
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn tick_click_actions(
        &mut self,
        world: &mut ClientWorld,
        actions: TickActions,
        holding_rmb: bool,
        mining_target: Option<(BlockPos, Face)>,
        tick_block_hit: Option<&BlockHit>,
        tick_entity_hit: Option<&EntityHit>,
    ) -> ClickOutcome {
        let held_id = self.inventory.held_item().map(|s| s.item_id).unwrap_or(-1);
        let is_creative = self.gamemode == 1;
        let eye_h_mine = if self.physics.is_sneaking() { 1.54 } else { 1.62 };
        let (eye_in_water_mine, _) = self.eye_fluid_state(
            world,
            [self.physics.pos_x, self.physics.pos_y + eye_h_mine, self.physics.pos_z],
        );

        let mut lmb_attacked_or_swung = false;
        let mut did_fresh_block_click = false;
        let was_using_item = self.usable_items.is_using_item();
        let mut started_use_this_tick = false;
        if self.spawned && !self.dead_screen && !self.sleeping && !self.any_screen_open() {
            if self.gamemode != 3 {
                if actions.drop_stack {
                    self.drop_held_item(true);
                } else if actions.drop_item {
                    self.drop_held_item(false);
                }
            }
            // Exact vanilla `Minecraft.runTick()`: item release and click/right-click are mutually exclusive!
            if !was_using_item {
                let lmb_click_total: usize = if actions.lmb_pressed {
                    1 + usize::from(actions.extra_lmb_clicks)
                } else {
                    0
                };
                for _ in 0..lmb_click_total {
                    if self.left_click_counter > 0 {
                        break;
                    }
                    if let Some(eh) = tick_entity_hit {
                        self.handle_left_click_entity(eh.entity_id);
                        lmb_attacked_or_swung = true;
                    } else if let Some((mpos, _)) = mining_target
                        && tick_block_hit.is_some()
                        && self.can_destroy_block_in_gamemode(world, mpos)
                        && self.world_border_contains_block(mpos)
                    {
                        // Exact vanilla `Minecraft.clickMouse()` (`1173 -> 1188`): `clickBlock`
                        // runs BEFORE `rightClickMouse()`, setting `isHittingBlock = true` and
                        // sending `C0A` swing BEFORE `C07(0)` StartDig!
                        did_fresh_block_click = true;
                        let fresh_events = self.mining.tick_mining_with_click(
                            world,
                            mining_target,
                            true,
                            held_id,
                            is_creative,
                            self.physics.on_ground,
                            eye_in_water_mine,
                            true,
                        );
                        for ev in fresh_events {
                            match ev {
                                MiningEvent::StartDig(pos, face) => {
                                    self.sync_current_play_item();
                                    self.trigger_arm_swing();
                                    lmb_attacked_or_swung = true;
                                    let _ = self.client.send(ClientPacket::PlayerDigging {
                                        status: 0,
                                        pos,
                                        face: face as i8,
                                    });
                                    let extinguished_fire = self.try_play_local_fire_extinguish(world, pos, face);
                                    if self.mining.was_instant_break() {
                                        let prev = world.get_block(pos.x, pos.y, pos.z);
                                        if prev != 0 {
                                            let prev_bid = blocks::block_id(prev);
                                            if !(extinguished_fire && prev_bid == 51) {
                                                self.audio.play_block_break(
                                                    prev_bid,
                                                    [pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5],
                                                );
                                            }
                                            let (uv, tint) = self.block_particle_uv_and_tint_at(
                                                Some(world),
                                                Some((pos.x, pos.y, pos.z)),
                                                prev,
                                                face,
                                            );
                                            self.particles.spawn_block_break(
                                                [pos.x as f32, pos.y as f32, pos.z as f32],
                                                uv,
                                                tint,
                                            );
                                            world.apply_block_change(pos.x, pos.y, pos.z, 0);
                                            relight_at(world, pos.x, pos.y, pos.z);
                                            self.predict_tool_wear_on_break(prev);
                                        }
                                    }
                                }
                                MiningEvent::AbortDig(pos, face) => {
                                    let _ = self.client.send(ClientPacket::PlayerDigging {
                                        status: 1,
                                        pos,
                                        face: face as i8,
                                    });
                                }
                                MiningEvent::FinishDig(pos, face) => {
                                    self.sync_current_play_item();
                                    let _ = self.client.send(ClientPacket::PlayerDigging {
                                        status: 2,
                                        pos,
                                        face: face as i8,
                                    });
                                    self.trigger_arm_swing();
                                    lmb_attacked_or_swung = true;
                                    let prev = world.get_block(pos.x, pos.y, pos.z);
                                    if prev != 0 {
                                        self.audio.play_block_break(
                                            blocks::block_id(prev),
                                            [pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5],
                                        );
                                        let (uv, tint) = self.block_particle_uv_and_tint_at(
                                            Some(world),
                                            Some((pos.x, pos.y, pos.z)),
                                            prev,
                                            face,
                                        );
                                        self.particles.spawn_block_break(
                                            [pos.x as f32, pos.y as f32, pos.z as f32],
                                            uv,
                                            tint,
                                        );
                                        world.apply_block_change(pos.x, pos.y, pos.z, 0);
                                        relight_at(world, pos.x, pos.y, pos.z);
                                        self.predict_tool_wear_on_break(prev);
                                    }
                                }
                            }
                        }
                    } else if self.gamemode != 3 {
                        self.trigger_arm_swing();
                        lmb_attacked_or_swung = true;
                        if tick_block_hit.is_none() && self.gamemode != 1 {
                            self.left_click_counter = 10;
                        }
                    }
                }
                let rmb_clicks: usize = if actions.rmb_pressed {
                    1 + usize::from(actions.extra_rmb_clicks)
                } else if holding_rmb && self.right_click_delay == 0 {
                    1
                } else {
                    0
                };
                for _ in 0..rmb_clicks {
                    if self.is_hitting_block() || self.is_using_item() {
                        break;
                    }
                    self.handle_right_click_ex(world, tick_block_hit, tick_entity_hit);
                    if self.usable_items.is_using_item() {
                        started_use_this_tick = true;
                        break;
                    }
                }
                if actions.mmb_pressed {
                    if let Some(eh) = tick_entity_hit {
                        self.handle_middle_click_pick_entity(eh.entity_id);
                    } else {
                        self.handle_middle_click_pick_block(world, tick_block_hit);
                    }
                }
            }
        }
        ClickOutcome {
            held_id,
            is_creative,
            eye_in_water_mine,
            lmb_attacked_or_swung,
            did_fresh_block_click,
            started_use: started_use_this_tick,
        }
    }

    pub(super) fn tick_item_use(
        &mut self,
        input: PlayerInput,
        holding_rmb: bool,
        started_use_this_tick: bool,
    ) -> PlayerInput {
        // Tick active item use (bow draw/release, 32-tick eating/drinking, sword block).
        // Never release (`C07(5)`) on the exact same tick a right-click started item use (`C08`)!
        let use_ctx = self.player_use_context();
        let held_use = self.held_item_for_use();
        let keep_holding_use = holding_rmb || started_use_this_tick || self.any_screen_open();
        let use_out = self.usable_items.tick(keep_holding_use, held_use, &use_ctx);
        self.apply_item_use_output(use_out);

        // Refresh `input.using_item` AFTER `usable_items.tick` & right-click so physics NEVER has a
        // 1-tick stale slowdown mismatch (`EntityPlayerSP.onLivingUpdate`)!
        let mut phys_input = input;
        phys_input.using_item = self.usable_items.is_using_item();

        if self.camera_fx.hurt_time > 0.0 {
            self.camera_fx.hurt_time = (self.camera_fx.hurt_time - 1.0).max(0.0);
        }

        self.physics.sleeping = self.sleeping;
        self.physics.is_riding = self.riding.is_riding();
        phys_input
    }

    pub(in crate::session) fn tick_arm_swing(&mut self, haste: u8, fatigue: u8) {
        self.prev_swing_progress = self.swing_progress;
        let duration = i16::from(arm_swing_animation_end(haste, fatigue));
        if self.swing_in_progress {
            self.swing_ticks += 1;
            if self.swing_ticks >= duration {
                self.swing_ticks = 0;
                self.swing_in_progress = false;
            }
        } else {
            self.swing_ticks = 0;
        }
        self.swing_progress = f32::from(self.swing_ticks) / f32::from(duration);
    }

    pub(super) fn tick_held_mining(
        &mut self,
        world: &mut ClientWorld,
        mining_target: Option<(BlockPos, Face)>,
        holding_lmb: bool,
        fresh_lmb_click: bool,
        click: ClickOutcome,
    ) {
        let ClickOutcome {
            held_id,
            is_creative,
            eye_in_water_mine,
            lmb_attacked_or_swung,
            did_fresh_block_click,
            ..
        } = click;
        // Exact vanilla `Minecraft.sendClickBlockToController(holding_lmb)` (`1617 -> 1152-1164`):
        // 1. When LMB is NOT physically held down, reset `leftClickCounter = 0` AFTER click handling
        //    so rapid PvP jitter/butterfly tap-clicking NEVER locks out attacks for 10 ticks!
        // 2. When holding LMB (and not already ticked by a fresh click above), advance held mining
        //    sending `C07(0)` BEFORE `C0A` swing on block switches.
        if !holding_lmb && self.spawned && !self.any_screen_open() {
            self.left_click_counter = 0;
        }
        let target_allowed = mining_target.is_some_and(|(mpos, _)| {
            self.can_destroy_block_in_gamemode(world, mpos) && self.world_border_contains_block(mpos)
        });
        let can_mine = holding_lmb
            && target_allowed
            && !self.any_screen_open()
            && !self.usable_items.is_using_item()
            && self.left_click_counter == 0;
        let mining_events = if did_fresh_block_click {
            Vec::new()
        } else {
            self.mining.tick_mining_with_click(
                world,
                mining_target,
                can_mine,
                held_id,
                is_creative,
                self.physics.on_ground,
                eye_in_water_mine,
                fresh_lmb_click && can_mine,
            )
        };
        let mut swung_this_tick = lmb_attacked_or_swung;
        for ev in mining_events {
            match ev {
                MiningEvent::StartDig(pos, face) => {
                    self.sync_current_play_item();
                    // Vanilla `sendClickBlockToController`: `C07(0)` BEFORE `C0A` swing on held block switch!
                    let _ = self.client.send(ClientPacket::PlayerDigging {
                        status: 0,
                        pos,
                        face: face as i8,
                    });
                    self.trigger_arm_swing();
                    swung_this_tick = true;
                    let extinguished_fire = self.try_play_local_fire_extinguish(world, pos, face);
                    if self.mining.was_instant_break() {
                        let prev = world.get_block(pos.x, pos.y, pos.z);
                        if prev != 0 {
                            let prev_bid = blocks::block_id(prev);
                            if !(extinguished_fire && prev_bid == 51) {
                                self.audio.play_block_break(
                                    prev_bid,
                                    [pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5],
                                );
                            }
                            let (uv, tint) = self.block_particle_uv_and_tint_at(
                                Some(world),
                                Some((pos.x, pos.y, pos.z)),
                                prev,
                                face,
                            );
                            self.particles
                                .spawn_block_break([pos.x as f32, pos.y as f32, pos.z as f32], uv, tint);
                            world.apply_block_change(pos.x, pos.y, pos.z, 0);
                            relight_at(world, pos.x, pos.y, pos.z);
                            self.predict_tool_wear_on_break(prev);
                        }
                    }
                }
                MiningEvent::AbortDig(pos, face) => {
                    let _ = self.client.send(ClientPacket::PlayerDigging {
                        status: 1,
                        pos,
                        face: face as i8,
                    });
                }
                MiningEvent::FinishDig(pos, face) => {
                    self.sync_current_play_item();
                    // Vanilla `Minecraft.sendClickBlockToController`: send C07(2) BEFORE C0A swing!
                    let _ = self.client.send(ClientPacket::PlayerDigging {
                        status: 2,
                        pos,
                        face: face as i8,
                    });
                    self.trigger_arm_swing();
                    swung_this_tick = true;
                    let prev = world.get_block(pos.x, pos.y, pos.z);
                    if prev != 0 {
                        self.audio.play_block_break(
                            blocks::block_id(prev),
                            [pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5],
                        );
                        let (uv, tint) =
                            self.block_particle_uv_and_tint_at(Some(world), Some((pos.x, pos.y, pos.z)), prev, face);
                        self.particles
                            .spawn_block_break([pos.x as f32, pos.y as f32, pos.z as f32], uv, tint);
                        // Vanilla PlayerControllerMP.onPlayerDestroyBlock removes block immediately client-side
                        world.apply_block_change(pos.x, pos.y, pos.z, 0);
                        relight_at(world, pos.x, pos.y, pos.z);
                        self.predict_tool_wear_on_break(prev);
                    }
                }
            }
        }
        // Periodic mining swing (avoiding double `C0A` on the same tick as StartDig/FinishDig) + per-block stepSoundTickCounter + sparks
        if let Some((pos, _)) = self.mining.current_block()
            && self.mining.is_hitting_block()
            && let Some((tpos, face)) = mining_target
            && pos == tpos
        {
            if !swung_this_tick {
                self.trigger_arm_swing();
            }
            let st = world.get_block(pos.x, pos.y, pos.z);
            if st != 0 && self.mining.should_play_step_sound() {
                self.audio.play_block_hit(
                    blocks::block_id(st),
                    [pos.x as f64 + 0.5, pos.y as f64 + 0.5, pos.z as f64 + 0.5],
                );
            }
            if st != 0 && self.tick_count.is_multiple_of(2) {
                let (uv, tint) = self.block_particle_uv_and_tint_at(Some(world), Some((pos.x, pos.y, pos.z)), st, face);
                let n = face.normal();
                self.particles.spawn_block_hit(
                    [pos.x as f32, pos.y as f32, pos.z as f32],
                    [n[0] as f32, n[1] as f32, n[2] as f32],
                    uv,
                    tint,
                );
            }
        }
    }

    /// Exact vanilla `World.extinguishFire` (`World.java:1593-1602`) local aux `1004` sound:
    /// vanilla servers broadcast `S28(1004)` via `allNearExcept(actor)`, so punching fire (`51`)
    /// directly or on the clicked face plays `"random.fizz"` (`vol=0.5`, `pitch=2.6+(r1-r2)*0.8`)
    /// locally for the player who extinguished it.
    pub(in crate::session) fn try_play_local_fire_extinguish(
        &mut self,
        world: &mut ClientWorld,
        pos: BlockPos,
        face: Face,
    ) -> bool {
        let fire_pos = if blocks::block_id(world.get_block(pos.x, pos.y, pos.z)) == 51 {
            Some(pos)
        } else {
            let n = face.normal();
            let adj = BlockPos::new(pos.x + n[0], pos.y + n[1], pos.z + n[2]);
            if blocks::block_id(world.get_block(adj.x, adj.y, adj.z)) == 51 {
                Some(adj)
            } else {
                None
            }
        };
        let Some(fp) = fire_pos else {
            return false;
        };
        let pitch = 2.6 + (self.world_event_rng.next_float() - self.world_event_rng.next_float()) * 0.8;
        self.audio.play_sound_event(
            "random.fizz",
            SoundCategory::Blocks,
            Some([fp.x as f64 + 0.5, fp.y as f64 + 0.5, fp.z as f64 + 0.5]),
            0.5,
            pitch,
        );
        if fp != pos {
            world.apply_block_change(fp.x, fp.y, fp.z, 0);
            relight_at(world, fp.x, fp.y, fp.z);
        }
        true
    }
}
