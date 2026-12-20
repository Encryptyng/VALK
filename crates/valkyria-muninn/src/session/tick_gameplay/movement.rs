//! Sleeping, mounted and walking movement and packet output.

use crate::session::GameSession;
use valkyria_audio::SoundCategory;
use valkyria_entities::EntityKind;
use valkyria_physics::player::boat_solid_aabb_189;
use valkyria_physics::player_sp::DoubleTapController;
use valkyria_physics::projectiles_and_items::ItemUseAction;
use valkyria_physics::vehicles::{BoatRiderInput, RidingInput};
use valkyria_physics::{Aabb, EntityAction, PlayerInput, WalkingPacket};
use valkyria_protocol::ClientPacket;
use valkyria_world::{ClientWorld, blocks};

impl GameSession {
    pub(super) fn tick_sleeping_motion(
        &mut self,
        phys_input: PlayerInput,
        yaw_deg: f32,
        pitch_clamped: f32,
        is_current_view: bool,
    ) {
        // Exact vanilla `EntityPlayerSP.onUpdate` while sleeping: movement is blocked, but
        // sprint timers, camera decay, portal/fire checks, cape, and walking packets still run!
        self.physics.yaw = yaw_deg;
        self.physics.pitch = pitch_clamped;
        self.physics.tick_riding_or_sleeping_timers(phys_input);
        self.decay_camera_bob();
        let base_walk = self.capabilities.walk_speed as f64;
        let speed_attr = self.physics.ai_move_speed() as f64;
        self.camera_fx
            .tick_fov(speed_attr, base_walk, self.capabilities.is_flying, 0);
        self.send_walking_packets(is_current_view);
    }

    pub(super) fn tick_flight_toggle(&mut self, jump: bool) {
        // Double-tap Space (creative fly + C13) runs inside `onLivingUpdate`, AFTER mining/input (`C07`/`C0A`)!
        let send_c13 = self.double_tap.tick_fly_double_tap_with_riding(
            jump,
            self.physics.is_spectator,
            self.physics.is_riding,
            &mut self.capabilities,
        );
        self.capabilities.apply_to_physics(&mut self.physics);
        if send_c13 {
            self.send_player_abilities();
        }
    }

    fn send_player_abilities(&mut self) {
        let _ = self.client.send(ClientPacket::PlayerAbilities {
            flags: self.capabilities.to_c13_flags(),
            fly_speed: self.capabilities.fly_speed,
            walk_speed: self.capabilities.walk_speed,
        });
    }

    pub(super) fn tick_mounted_motion(
        &mut self,
        world: &mut ClientWorld,
        phys_input: PlayerInput,
        yaw_deg: f32,
        pitch_clamped: f32,
    ) {
        // Exact vanilla `Entity.updateRidden` (`Entity.java:549`): `this.onGround = false;`
        self.physics.on_ground = false;
        // Vanilla `EntityPlayerSP.onUpdate` still runs `super.onUpdate()` sprint/toggle timers while riding!
        self.physics.tick_riding_or_sleeping_timers(phys_input);
        // Vanilla `EntityPlayerSP.onUpdate` exact wire order: C0B RIDING_JUMP -> C05 Look -> C0C SteerVehicle!
        let r_in = RidingInput {
            forward: phys_input.forward,
            backward: phys_input.backward,
            left: phys_input.left,
            right: phys_input.right,
            jump: phys_input.jump,
            sneak: phys_input.sneak,
        };
        let r_out = self.riding.tick(r_in, yaw_deg, pitch_clamped, self.physics.on_ground);
        self.physics.yaw = yaw_deg;
        self.physics.pitch = pitch_clamped;
        self.physics.fall_distance = 0.0;
        // Exact vanilla 1.8.9 `EntityBoat.onUpdate()` (`EntityBoat.java:247-346`) for a
        // locally piloted boat (`isBoatEmpty == false`): client predicts buoyancy, WASD
        // steering, AABB wall collisions, drag, and ±20°/tick yaw alignment smoothly every
        // 20Hz tick instead of freezing until server updates exceed 1.0 block!
        if let Some(mount_id) = self.riding.mounted_vehicle_id()
            && let Some((boat_id, boat_physics)) = &mut self.local_boat_physics
            && *boat_id == mount_id
        {
            let rider_in = r_out.steer.map(|st| BoatRiderInput {
                yaw: yaw_deg,
                move_strafing: st.strafe,
                move_forward: st.forward,
            });
            boat_physics.tick(rider_in, world);
            if let Some(mount) = self.entities.get_mut(mount_id) {
                mount.prev_x = boat_physics.prev_pos_x;
                mount.prev_y = boat_physics.prev_pos_y;
                mount.prev_z = boat_physics.prev_pos_z;
                mount.x = boat_physics.pos_x;
                mount.y = boat_physics.pos_y;
                mount.z = boat_physics.pos_z;
                mount.prev_yaw = boat_physics.prev_yaw;
                mount.yaw = boat_physics.yaw;
                mount.prev_pitch = boat_physics.prev_pitch;
                mount.pitch = boat_physics.pitch;
                mount.vx = boat_physics.motion_x;
                mount.vy = boat_physics.motion_y;
                mount.vz = boat_physics.motion_z;
                mount.on_ground = boat_physics.on_ground;
            }
        }
        if let Some(mount_id) = self.riding.mounted_vehicle_id()
            && let Some(mount) = self.entities.get(mount_id)
        {
            let off = Self::vehicle_mounted_offset(&mount.kind, mount.height, mount.yaw);
            self.physics.prev_pos_x = self.physics.pos_x;
            self.physics.prev_pos_y = self.physics.pos_y;
            self.physics.prev_pos_z = self.physics.pos_z;
            let nx = mount.x + off[0];
            let ny = mount.y + off[1];
            let nz = mount.z + off[2];
            self.physics.pos_x = nx;
            self.physics.pos_y = ny;
            self.physics.pos_z = nz;
            self.physics.bb = Aabb::for_entity(nx, ny, nz, self.physics.width, self.physics.height);
            self.physics.motion_x = 0.0;
            self.physics.motion_y = 0.0;
            self.physics.motion_z = 0.0;
        }
        self.physics.sneaking = false;
        // Smoothly decay view-bobbing tilt toward 0.0 while mounted so camera never freezes tilted
        self.decay_camera_bob();
        if let Some(act) = r_out.horse_jump {
            let _ = self.client.send(ClientPacket::EntityAction {
                entity_id: act.entity_id,
                action_id: act.action_id,
                action_param: act.action_param,
            });
        }
        // Exact vanilla 1.8.9 `EntityPlayerSP.onUpdate` (`EntityPlayerSP.java:109-111`):
        // while riding, send `C05 PlayerLook(yaw, pitch, onGround)` followed by `C0C SteerVehicle`.
        let _ = self.client.send(ClientPacket::PlayerLook {
            yaw: yaw_deg,
            pitch: pitch_clamped,
            on_ground: self.physics.on_ground,
        });
        if let Some(steer) = r_out.steer {
            let _ = self.client.send(ClientPacket::SteerVehicle {
                sideways: steer.strafe,
                forward: steer.forward,
                flags: steer.flags_byte(),
            });
        }
        self.tick_active_fov();
    }

    pub(super) fn tick_walking(
        &mut self,
        world: &mut ClientWorld,
        phys_input: PlayerInput,
        yaw_deg: f32,
        pitch_clamped: f32,
        is_current_view: bool,
    ) {
        let eff_phys_input = if is_current_view {
            phys_input
        } else {
            PlayerInput::default()
        };
        self.physics.yaw = yaw_deg;
        self.physics.pitch = pitch_clamped;
        // Exact vanilla 1.8.9 `EntityBoat.getCollisionBoundingBox()` + `World.getCollidingBoundingBoxes`:
        // inject full 6-face solid Boat AABBs directly into `moveEntity` collision (never client entity push!).
        let boat_aabbs: Vec<Aabb> = if is_current_view && self.gamemode != 3 {
            self.entities
                .iter()
                .filter(|(_, ent)| ent.id != self.self_entity_id && matches!(ent.kind, EntityKind::Object(1)))
                .map(|(_, ent)| {
                    let (bmin, bmax) = boat_solid_aabb_189([ent.x, ent.y, ent.z]);
                    Aabb::new(bmin[0], bmin[1], bmin[2], bmax[0], bmax[1], bmax[2])
                })
                .collect()
        } else {
            Vec::new()
        };
        let pre_tick_on_ground = self.physics.on_ground;
        self.physics.tick_with_extra_aabbs(eff_phys_input, world, &boat_aabbs);
        self.tick_landing_and_sprint(world);
        let sneak_clamped = pre_tick_on_ground && self.physics.is_sneaking();
        if DoubleTapController::check_landing_disable_fly(&mut self.capabilities, &mut self.physics) {
            self.send_player_abilities();
        }
        self.tick_walking_feedback(world, sneak_clamped);
        self.tick_active_fov();
        self.send_walking_packets(is_current_view);
    }

    fn tick_landing_and_sprint(&mut self, world: &ClientWorld) {
        // Exact vanilla `EntityLivingBase.fall` (`EntityLivingBase.java:818-830`) +
        // `EntityPlayerSP.playSound`: server broadcasts fall crunch via `playSoundToNearExcept`,
        // so the local player plays fall crunch + landing block step (`vol * 0.5, pitch * 0.75`) locally!
        if self.physics.last_fall_damage > 0.0 {
            let fall_snd = if self.physics.last_fall_damage > 4.0 {
                "game.player.hurt.fall.big"
            } else {
                "game.player.hurt.fall.small"
            };
            let ppos = [self.physics.pos_x, self.physics.pos_y, self.physics.pos_z];
            self.audio
                .play_sound_event(fall_snd, SoundCategory::Players, Some(ppos), 1.0, 1.0);
            let fx = self.physics.pos_x.floor() as i32;
            let fy = (self.physics.pos_y - 0.20000000298023224).floor() as i32;
            let fz = self.physics.pos_z.floor() as i32;
            let under_bid = blocks::block_id(world.get_block(fx, fy, fz));
            if under_bid != 0 && !matches!(under_bid, 8..=11) {
                self.audio.play_fall_step(under_bid, ppos);
            }
        }
        // Exact vanilla `Entity.onEntityUpdate` -> `spawnRunningParticles` (`Entity.java:329-331, 801-827`):
        // spawn `BLOCK_CRACK` underfoot particles every tick while sprinting out of water!
        if self.physics.sprinting
            && !self.physics.in_water
            && !self.physics.is_spectator
            && self.should_spawn_ambient_particle()
        {
            let rx = self.physics.pos_x.floor() as i32;
            let ry = (self.physics.pos_y - 0.20000000298023224).floor() as i32;
            let rz = self.physics.pos_z.floor() as i32;
            let rstate = world.get_block(rx, ry, rz);
            let rbid = blocks::block_id(rstate);
            if rbid != 0 && rbid != 166 && !matches!(rbid, 8..=11) {
                let rmeta = blocks::meta(rstate);
                let packed = i32::from(rbid & 0x0FFF) | (i32::from(rmeta & 0x0F) << 12);
                let ox = (self.world_event_rng.next_float() - 0.5) * self.physics.width;
                let oz = (self.world_event_rng.next_float() - 0.5) * self.physics.width;
                self.vanilla_particles.handle_s2a_packet(
                    37, // BLOCK_CRACK
                    false,
                    [
                        self.physics.pos_x as f32 + ox,
                        (self.physics.bb.min_y + 0.1) as f32,
                        self.physics.pos_z as f32 + oz,
                    ],
                    [
                        (-self.physics.motion_x * 4.0) as f32,
                        1.5,
                        (-self.physics.motion_z * 4.0) as f32,
                    ],
                    1.0,
                    0,
                    &[packed],
                );
            }
        }
    }

    fn tick_walking_feedback(&mut self, world: &ClientWorld, sneak_clamped: bool) {
        // Update view bobbing & dynamic FOV state for EntityRenderer camera_fx
        let dx = self.physics.pos_x - self.physics.prev_pos_x;
        let dy = self.physics.pos_y - self.physics.prev_pos_y;
        let dz = self.physics.pos_z - self.physics.prev_pos_z;
        let horiz_dist = (dx * dx + dz * dz).sqrt() as f32;
        // Vanilla 1.8.9 `Entity.resetHeight` water splash (`game.player.swim.splash`) on water entry!
        if !self.riding.is_riding() && self.physics.in_water && !self.prev_in_water {
            let impact = ((self.physics.motion_x * self.physics.motion_x * 0.2
                + self.physics.motion_y * self.physics.motion_y
                + self.physics.motion_z * self.physics.motion_z * 0.2)
                .sqrt()
                * 0.2)
                .min(1.0) as f32;
            let pitch = 1.0 + (self.world_event_rng.next_float() - self.world_event_rng.next_float()) * 0.4;
            if impact > 0.01 {
                self.audio.play_sound_event(
                    "game.player.swim.splash",
                    SoundCategory::Players,
                    Some([self.physics.pos_x, self.physics.pos_y, self.physics.pos_z]),
                    impact,
                    pitch,
                );
            }
        }
        self.prev_in_water = self.physics.in_water;
        // Vanilla 1.8.9 `Entity.moveEntity` (`Entity.java:577-605`): gated on `ridingEntity == null`
        // and uses horizontal distance for swimming (vertical `dy` only on ladders).
        if !self.riding.is_riding() {
            if self.physics.in_water && horiz_dist > 0.01 {
                self.swim_dist_accum += horiz_dist * 0.6;
                if self.swim_dist_accum >= 1.0 {
                    self.swim_dist_accum -= 1.0;
                    let spd = ((self.physics.motion_x * self.physics.motion_x * 0.2
                        + self.physics.motion_y * self.physics.motion_y
                        + self.physics.motion_z * self.physics.motion_z * 0.2)
                        .sqrt()
                        * 0.35)
                        .min(1.0) as f32;
                    let pitch = 1.0 + (self.world_event_rng.next_float() - self.world_event_rng.next_float()) * 0.4;
                    if spd > 0.01 {
                        self.audio.play_sound_event(
                            "game.player.swim",
                            SoundCategory::Players,
                            Some([self.physics.pos_x, self.physics.pos_y, self.physics.pos_z]),
                            spd,
                            pitch,
                        );
                    }
                }
            } else if self.on_ladder_cached && !self.physics.on_ground && dy.abs() > 0.01 {
                self.ladder_dist_accum += dy.abs() as f32 * 0.6;
                if self.ladder_dist_accum >= 1.0 {
                    self.ladder_dist_accum -= 1.0;
                    self.audio.play_sound_event(
                        "step.ladder",
                        SoundCategory::Players,
                        Some([self.physics.pos_x, self.physics.pos_y, self.physics.pos_z]),
                        0.15,
                        1.0,
                    );
                }
            }
            if self.physics.on_ground
                && !self.physics.sneaking
                && !self.physics.in_water
                && !self.capabilities.is_flying
                && !self.physics.is_spectator
                && horiz_dist > 0.001
            {
                self.step_dist_accum += horiz_dist * 0.6;
                if self.step_dist_accum >= 1.0 {
                    self.step_dist_accum -= 1.0;
                    let block_x = self.physics.pos_x.floor() as i32;
                    let block_y = (self.physics.pos_y - 0.2).floor() as i32;
                    let block_z = self.physics.pos_z.floor() as i32;
                    let mut under = blocks::block_id(world.get_block(block_x, block_y, block_z));
                    // Check fence/wall/fence-gate 1.5-block underfoot (`Entity.java:556-562`)
                    if under == 0 {
                        let below = blocks::block_id(world.get_block(block_x, block_y - 1, block_z));
                        if matches!(below, 85 | 107 | 113 | 139 | 183..=192) {
                            under = below;
                        }
                    }
                    // Check snow layer override at feet (`Entity.java:678-680`)
                    let above = blocks::block_id(world.get_block(block_x, block_y + 1, block_z));
                    if above == 78 {
                        under = 78;
                    }
                    // Skip liquids (`Entity.java:681`)
                    if under != 0 && !matches!(under, 8..=11) {
                        self.audio
                            .play_footstep(under, [self.physics.pos_x, self.physics.pos_y, self.physics.pos_z]);
                    }
                }
            }
        }
        self.camera_fx.prev_distance_walked = self.camera_fx.distance_walked;
        // Exact vanilla 1.8.9 `Entity.moveEntity` (`Entity.java:394, 577-592`):
        // only advance `distanceWalkedModified` when `canTriggerWalking()` (`!isFlying`),
        // not sneak-clamped on ground, and not riding.
        if !self.capabilities.is_flying && !sneak_clamped && !self.riding.is_riding() {
            self.camera_fx.distance_walked += horiz_dist * 0.6;
        }
        self.camera_fx.prev_camera_yaw = self.camera_fx.camera_yaw;
        // Exact vanilla 1.8.9 `EntityPlayer.onLivingUpdate` (`EntityPlayer.java:469-484`):
        // `cameraYaw` tracks `sqrt(motionX^2 + motionZ^2).min(0.1)` on ground,
        // and `cameraPitch` tilts in air (`!onGround && health > 0`, NOT gated on `!isFlying`).
        let target_yaw = if self.physics.on_ground && self.health > 0.0 {
            let spd = (self.physics.motion_x * self.physics.motion_x + self.physics.motion_z * self.physics.motion_z)
                .sqrt() as f32;
            spd.min(0.1)
        } else {
            0.0
        };
        self.camera_fx.camera_yaw += (target_yaw - self.camera_fx.camera_yaw) * 0.4;
        if target_yaw == 0.0 && self.camera_fx.camera_yaw.abs() < 1e-4 {
            self.camera_fx.camera_yaw = 0.0;
        }
        self.camera_fx.prev_camera_pitch = self.camera_fx.camera_pitch;
        let target_pitch = if !self.physics.on_ground && self.health > 0.0 {
            ((-self.physics.motion_y * 0.20000000298023224).atan() as f32) * 15.0
        } else {
            0.0
        };
        self.camera_fx.camera_pitch += (target_pitch - self.camera_fx.camera_pitch) * 0.8;
        if target_pitch == 0.0 && self.camera_fx.camera_pitch.abs() < 1e-4 {
            self.camera_fx.camera_pitch = 0.0;
        }
    }

    fn tick_active_fov(&mut self) {
        let base_walk = self.capabilities.walk_speed as f64;
        let speed_attr = self.physics.ai_move_speed() as f64;
        let bow_ticks = if self.usable_items.active_action() == ItemUseAction::Bow {
            self.usable_items.ticks_used().max(0) as u32
        } else {
            0
        };
        self.camera_fx
            .tick_fov(speed_attr, base_walk, self.capabilities.is_flying, bow_ticks);
    }

    fn send_walking_packets(&mut self, is_current_view: bool) {
        for wp in self.physics.build_walking_packets_for_view(is_current_view) {
            let pkt = match wp {
                WalkingPacket::EntityAction(act) => {
                    let action_id = match act {
                        EntityAction::StartSneaking => 0,
                        EntityAction::StopSneaking => 1,
                        EntityAction::StartSprinting => 3,
                        EntityAction::StopSprinting => 4,
                    };
                    ClientPacket::EntityAction {
                        entity_id: self.self_entity_id,
                        action_id,
                        action_param: 0,
                    }
                }
                WalkingPacket::OnGroundOnly { on_ground } => ClientPacket::PlayerOnGround(on_ground),
                WalkingPacket::Position { x, y, z, on_ground } => ClientPacket::PlayerPosition { x, y, z, on_ground },
                WalkingPacket::Look { yaw, pitch, on_ground } => ClientPacket::PlayerLook { yaw, pitch, on_ground },
                WalkingPacket::PositionLook {
                    x,
                    y,
                    z,
                    yaw,
                    pitch,
                    on_ground,
                } => ClientPacket::PlayerPosLook {
                    x,
                    y,
                    z,
                    yaw,
                    pitch,
                    on_ground,
                },
            };
            let _ = self.client.send(pkt);
        }
    }

    fn decay_camera_bob(&mut self) {
        self.camera_fx.prev_distance_walked = self.camera_fx.distance_walked;
        self.camera_fx.prev_camera_yaw = self.camera_fx.camera_yaw;
        self.camera_fx.camera_yaw += (0.0 - self.camera_fx.camera_yaw) * 0.4;
        if self.camera_fx.camera_yaw.abs() < 1e-4 {
            self.camera_fx.camera_yaw = 0.0;
        }
        self.camera_fx.prev_camera_pitch = self.camera_fx.camera_pitch;
        self.camera_fx.camera_pitch += (0.0 - self.camera_fx.camera_pitch) * 0.8;
        if self.camera_fx.camera_pitch.abs() < 1e-4 {
            self.camera_fx.camera_pitch = 0.0;
        }
    }
}
