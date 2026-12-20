//! Entity-specific ambient particles from synchronized metadata.

use crate::session::GameSession;
use valkyria_audio::SoundCategory;
use valkyria_entities::EntityKind;
use valkyria_world::{ClientWorld, blocks};

impl GameSession {
    pub(super) fn tick_entity_particles(&mut self, world: &ClientWorld) {
        // Exact vanilla 1.8.9 `EntityTNTPrimed` smoke, `EntityEnderEye` trail,
        // `EntityLivingBase` potion swirls (DW 7/8), `EntityArrow` crit trail (DW 16), & `EntityBlaze` fire (DW 16)
        for (&eid, ent) in self.entities.iter() {
            if self.particle_setting < 2
                && let Some(ext) = self.extended_entities.state(eid)
            {
                // Remote entity potion swirls (`EntityLivingBase.updatePotionEffects`, DW 7 & 8)
                let pcol = ext.potion_effect_color;
                if pcol != 0 && eid != self.self_entity_id {
                    let chance = if ext.ambient_potion { 0.066 } else { 0.35 };
                    if self.world_event_rng.next_float() < chance {
                        let r = ((pcol >> 16) & 0xFF) as f32 / 255.0;
                        let g = ((pcol >> 8) & 0xFF) as f32 / 255.0;
                        let b = (pcol & 0xFF) as f32 / 255.0;
                        let ox = (self.world_event_rng.next_float() - 0.5) * ent.width;
                        let oy = self.world_event_rng.next_float() * ent.height;
                        let oz = (self.world_event_rng.next_float() - 0.5) * ent.width;
                        self.vanilla_particles.handle_s2a_packet(
                            if ext.ambient_potion { 16 } else { 15 },
                            false,
                            [ent.x as f32 + ox, ent.y as f32 + oy, ent.z as f32 + oz],
                            [r, g, b],
                            1.0,
                            0,
                            &[],
                        );
                    }
                }
                // Critical Arrow trail (`EntityArrow.onUpdate`, DW 16)
                if matches!(ent.kind, EntityKind::Object(60))
                    && !ent.in_ground
                    && ext.arrow().is_some_and(|a| a.critical)
                {
                    let speed_sq = ent.vx * ent.vx + ent.vy * ent.vy + ent.vz * ent.vz;
                    if speed_sq > 0.01 {
                        for k in 0..4 {
                            let frac = (k as f64) * 0.25;
                            self.vanilla_particles.handle_s2a_packet(
                                9, // CRIT
                                false,
                                [
                                    (ent.x + ent.vx * frac) as f32,
                                    (ent.y + ent.vy * frac) as f32,
                                    (ent.z + ent.vz * frac) as f32,
                                ],
                                [(-ent.vx) as f32, (-ent.vy + 0.2) as f32, (-ent.vz) as f32],
                                1.0,
                                0,
                                &[],
                            );
                        }
                    }
                }
                // Exact vanilla `EntityBlaze.onLivingUpdate` (`EntityBlaze.java:84-104`):
                // 1/24 ambient `"fire.fire"` crackle + 2× `SMOKE_LARGE` every tick!
                if matches!(ent.kind, EntityKind::Mob(61)) {
                    if !ext.silent && self.world_event_rng.next_float() < (1.0 / 24.0) {
                        let vol = 1.0 + self.world_event_rng.next_float();
                        let pitch = self.world_event_rng.next_float() * 0.7 + 0.3;
                        self.audio.play_sound_event(
                            "fire.fire",
                            SoundCategory::Hostile,
                            Some([ent.x + 0.5, ent.y + 0.5, ent.z + 0.5]),
                            vol,
                            pitch,
                        );
                    }
                    for _ in 0..2 {
                        let ox = (self.world_event_rng.next_float() - 0.5) * ent.width;
                        let oy = self.world_event_rng.next_float() * ent.height;
                        let oz = (self.world_event_rng.next_float() - 0.5) * ent.width;
                        self.vanilla_particles.handle_s2a_packet(
                            12, // SMOKE_LARGE
                            false,
                            [ent.x as f32 + ox, ent.y as f32 + oy, ent.z as f32 + oz],
                            [0.0, 0.0, 0.0],
                            1.0,
                            0,
                            &[],
                        );
                    }
                }
                // Exact vanilla `EntityEnderman.onLivingUpdate` (`EntityEnderman.java:104`)
                // & `EntityEndermite.onLivingUpdate` (`EntityEndermite.java:63`): 2× `PORTAL` per tick!
                if matches!(ent.kind, EntityKind::Mob(58 | 67)) {
                    for _ in 0..2 {
                        let ox = (self.world_event_rng.next_float() - 0.5) * ent.width;
                        let oy = self.world_event_rng.next_float() * ent.height
                            - if matches!(ent.kind, EntityKind::Mob(58)) {
                                0.25
                            } else {
                                0.0
                            };
                        let oz = (self.world_event_rng.next_float() - 0.5) * ent.width;
                        let vx = (self.world_event_rng.next_float() - 0.5) * 2.0;
                        let vy = -self.world_event_rng.next_float();
                        let vz = (self.world_event_rng.next_float() - 0.5) * 2.0;
                        self.vanilla_particles.handle_s2a_packet(
                            24, // PORTAL
                            false,
                            [ent.x as f32 + ox, ent.y as f32 + oy, ent.z as f32 + oz],
                            [vx, vy, vz],
                            1.0,
                            0,
                            &[],
                        );
                    }
                }
                // Exact vanilla `EntityGuardian.onLivingUpdate` (`EntityGuardian.java:244-335`):
                // water bubbles behind swimming guardian and along active laser beam!
                if matches!(ent.kind, EntityKind::Mob(68))
                    && let Some(g) = ext.guardian()
                {
                    let block_x = ent.x.floor() as i32;
                    let block_y = (ent.y + ent.height as f64 * 0.5).floor() as i32;
                    let block_z = ent.z.floor() as i32;
                    let in_water = matches!(blocks::block_id(world.get_block(block_x, block_y, block_z)), 8 | 9);
                    if in_water && g.is_retracting_spikes() {
                        let rad = ent.yaw.to_radians();
                        let fx = -rad.sin();
                        let fz = rad.cos();
                        for _ in 0..2 {
                            let ox = (self.world_event_rng.next_float() - 0.5) * 0.5;
                            let oy = self.world_event_rng.next_float() * ent.height;
                            let oz = (self.world_event_rng.next_float() - 0.5) * 0.5;
                            self.vanilla_particles.handle_s2a_packet(
                                4, // WATER_BUBBLE
                                false,
                                [
                                    ent.x as f32 - fx * 1.5 + ox,
                                    ent.y as f32 + oy,
                                    ent.z as f32 - fz * 1.5 + oz,
                                ],
                                [0.0, 0.0, 0.0],
                                1.0,
                                0,
                                &[],
                            );
                        }
                    }
                    if g.targeted_entity_id != 0 {
                        let target_pos_opt = if g.targeted_entity_id == self.self_entity_id {
                            Some([self.physics.pos_x, self.physics.pos_y + 1.0, self.physics.pos_z])
                        } else {
                            self.entities
                                .get(g.targeted_entity_id)
                                .map(|te| [te.x, te.y + te.height as f64 * 0.5, te.z])
                        };
                        if let Some(tpos) = target_pos_opt {
                            let dx = tpos[0] - ent.x;
                            let dy = tpos[1] - (ent.y + ent.height as f64 * 0.5);
                            let dz = tpos[2] - ent.z;
                            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                            if dist > 0.5 {
                                let step = self.world_event_rng.next_float() as f64;
                                self.vanilla_particles.handle_s2a_packet(
                                    4, // WATER_BUBBLE
                                    false,
                                    [
                                        (ent.x + dx * step) as f32,
                                        (ent.y + ent.height as f64 * 0.5 + dy * step) as f32,
                                        (ent.z + dz * step) as f32,
                                    ],
                                    [0.0, 0.0, 0.0],
                                    1.0,
                                    0,
                                    &[],
                                );
                            }
                        }
                    }
                }
                // Powered Furnace Minecart smoke (`EntityMinecartFurnace.java:53-55`, DW 16)
                if matches!(ent.kind, EntityKind::Object(10))
                    && ext.minecart().is_some_and(|mc| mc.furnace_powered)
                    && self.world_event_rng.next_float() < 0.25
                {
                    self.vanilla_particles.handle_s2a_packet(
                        12, // SMOKE_LARGE
                        false,
                        [ent.x as f32, (ent.y + 0.8) as f32, ent.z as f32],
                        [0.0, 0.0, 0.0],
                        1.0,
                        0,
                        &[],
                    );
                }
                // Ignited TNT Minecart fuse smoke (`EntityMinecartTNT.java:40-42`, S19 opcode 10)
                if matches!(ent.kind, EntityKind::Object(10)) && ext.minecart_tnt_fuse > 0 {
                    self.vanilla_particles.handle_s2a_packet(
                        11, // SMOKE_NORMAL
                        false,
                        [ent.x as f32, (ent.y + 0.5) as f32, ent.z as f32],
                        [0.0, 0.0, 0.0],
                        1.0,
                        0,
                        &[],
                    );
                }
                // Exact vanilla `EntityWither.onLivingUpdate` (`EntityWither.java:166-209`):
                // 3-head smoke plumes every tick, armor `SPELL_MOB` swirl at `<= 50% HP`,
                // and spawn invulnerability swirl (`DW 20 > 0`).
                if matches!(ent.kind, EntityKind::Mob(64)) {
                    let is_armored = ext.health_received && ext.health <= 150.0;
                    let body_rad = ent.render_yaw_offset.to_radians();
                    let head_positions = [
                        [ent.x as f32, ent.y as f32 + 3.0, ent.z as f32],
                        [
                            ent.x as f32 + body_rad.cos() * 1.3,
                            ent.y as f32 + 2.2,
                            ent.z as f32 + body_rad.sin() * 1.3,
                        ],
                        [
                            ent.x as f32 - body_rad.cos() * 1.3,
                            ent.y as f32 + 2.2,
                            ent.z as f32 - body_rad.sin() * 1.3,
                        ],
                    ];
                    for hp in head_positions {
                        let ox = (self.world_event_rng.next_float() - 0.5) * 0.6;
                        let oy = (self.world_event_rng.next_float() - 0.5) * 0.6;
                        let oz = (self.world_event_rng.next_float() - 0.5) * 0.6;
                        self.vanilla_particles.handle_s2a_packet(
                            11, // SMOKE_NORMAL
                            false,
                            [hp[0] + ox, hp[1] + oy, hp[2] + oz],
                            [0.0, 0.0, 0.0],
                            1.0,
                            0,
                            &[],
                        );
                        if is_armored && self.world_event_rng.next_float() < 0.25 {
                            let ax = (self.world_event_rng.next_float() - 0.5) * 0.6;
                            let ay = (self.world_event_rng.next_float() - 0.5) * 0.6;
                            let az = (self.world_event_rng.next_float() - 0.5) * 0.6;
                            self.vanilla_particles.handle_s2a_packet(
                                15, // SPELL_MOB
                                false,
                                [hp[0] + ax, hp[1] + ay, hp[2] + az],
                                [0.7, 0.7, 0.5],
                                1.0,
                                0,
                                &[],
                            );
                        }
                    }
                    if ext.wither().is_some_and(|w| w.invul_time > 0) {
                        for _ in 0..3 {
                            let ox = (self.world_event_rng.next_float() - 0.5) * 2.0;
                            let oy = self.world_event_rng.next_float() * 3.3;
                            let oz = (self.world_event_rng.next_float() - 0.5) * 2.0;
                            self.vanilla_particles.handle_s2a_packet(
                                15, // SPELL_MOB
                                false,
                                [ent.x as f32 + ox, ent.y as f32 + oy, ent.z as f32 + oz],
                                [0.7, 0.7, 0.9],
                                1.0,
                                0,
                                &[],
                            );
                        }
                    }
                }
                // Wolf shaking water droplets (`EntityWolf.java:208-218`, S19 opcode 8)
                if matches!(ent.kind, EntityKind::Mob(95)) && ext.wolf_is_shaking && ext.wolf_time_shaking > 0.4 {
                    let count = (((ext.wolf_time_shaking - 0.4) * std::f32::consts::PI).sin() * 7.0).max(0.0) as usize;
                    for _ in 0..count {
                        let ox = (self.world_event_rng.next_float() * 2.0 - 1.0) * ent.width * 0.5;
                        let oz = (self.world_event_rng.next_float() * 2.0 - 1.0) * ent.width * 0.5;
                        self.vanilla_particles.handle_s2a_packet(
                            5, // WATER_SPLASH
                            false,
                            [ent.x as f32 + ox, (ent.y + 0.8) as f32, ent.z as f32 + oz],
                            [ent.vx as f32, ent.vy as f32, ent.vz as f32],
                            1.0,
                            0,
                            &[],
                        );
                    }
                }
            }
            if matches!(ent.kind, EntityKind::Object(50)) {
                if self.particle_setting < 2 {
                    self.vanilla_particles.handle_s2a_packet(
                        11, // SMOKE_NORMAL
                        false,
                        [ent.x as f32, (ent.y + 0.5) as f32, ent.z as f32],
                        [0.0, 0.0, 0.0],
                        1.0,
                        0,
                        &[],
                    );
                }
            } else if matches!(ent.kind, EntityKind::Object(76)) {
                // Exact vanilla `EntityFireworkRocket.java:99-110`:
                // every tick spawn `FIREWORKS_SPARK` (ID 3) at `(x, y - 0.3, z)` with velocity
                // `(gaussian * 0.05, -vy * 0.5, gaussian * 0.05)`.
                let spawn_ok = match self.particle_setting {
                    0 => true,
                    1 => self.world_event_rng.next_float() < 0.5,
                    _ => false,
                };
                if spawn_ok {
                    let vx = (self.world_event_rng.next_gaussian() * 0.05) as f32;
                    let vy = (-ent.vy * 0.5) as f32;
                    let vz = (self.world_event_rng.next_gaussian() * 0.05) as f32;
                    self.vanilla_particles.handle_s2a_packet(
                        3, // FIREWORKS_SPARK
                        false,
                        [ent.x as f32, (ent.y - 0.3) as f32, ent.z as f32],
                        [vx, vy, vz],
                        1.0,
                        0,
                        &[],
                    );
                }
            } else if matches!(ent.kind, EntityKind::Object(63 | 64)) {
                // Exact vanilla `EntityFireball.java:168-193`:
                // 4× `WATER_BUBBLE` when inside water blocks (`8 | 9`), plus `SMOKE_NORMAL` at `(x, y + 0.5, z)`.
                let spawn_ok = match self.particle_setting {
                    0 => true,
                    1 => self.world_event_rng.next_float() < 0.5,
                    _ => false,
                };
                if spawn_ok {
                    let block_x = ent.x.floor() as i32;
                    let block_y = ent.y.floor() as i32;
                    let block_z = ent.z.floor() as i32;
                    let block_id = blocks::block_id(world.get_block(block_x, block_y, block_z));
                    if block_id == 8 || block_id == 9 {
                        let trail = 0.25f64;
                        let tx = (ent.x - ent.vx * trail) as f32;
                        let ty = (ent.y - ent.vy * trail) as f32;
                        let tz = (ent.z - ent.vz * trail) as f32;
                        for _ in 0..4 {
                            self.vanilla_particles.handle_s2a_packet(
                                4, // WATER_BUBBLE
                                false,
                                [tx, ty, tz],
                                [ent.vx as f32, ent.vy as f32, ent.vz as f32],
                                1.0,
                                0,
                                &[],
                            );
                        }
                    }
                    self.vanilla_particles.handle_s2a_packet(
                        11, // SMOKE_NORMAL
                        false,
                        [ent.x as f32, (ent.y + 0.5) as f32, ent.z as f32],
                        [0.0, 0.0, 0.0],
                        1.0,
                        0,
                        &[],
                    );
                }
            } else if matches!(ent.kind, EntityKind::Object(72)) {
                let spawn_ok = match self.particle_setting {
                    0 => true,
                    1 => self.world_event_rng.next_float() < 0.5,
                    _ => false,
                };
                if !spawn_ok {
                    continue;
                }
                let block_x = ent.x.floor() as i32;
                let block_y = ent.y.floor() as i32;
                let block_z = ent.z.floor() as i32;
                let block_id = blocks::block_id(world.get_block(block_x, block_y, block_z));
                let trail = 0.25f64;
                let tx = (ent.x - ent.vx * trail) as f32;
                let ty = (ent.y - ent.vy * trail) as f32;
                let tz = (ent.z - ent.vz * trail) as f32;
                if block_id == 8 || block_id == 9 {
                    for _ in 0..4 {
                        self.vanilla_particles.handle_s2a_packet(
                            4, // WATER_BUBBLE
                            false,
                            [tx, ty, tz],
                            [ent.vx as f32, ent.vy as f32, ent.vz as f32],
                            1.0,
                            0,
                            &[],
                        );
                    }
                } else {
                    let rx = (self.world_event_rng.next_double() * 0.6 - 0.3) as f32;
                    let rz = (self.world_event_rng.next_double() * 0.6 - 0.3) as f32;
                    self.vanilla_particles.handle_s2a_packet(
                        24, // PORTAL
                        false,
                        [tx + rx, ty - 0.5, tz + rz],
                        [ent.vx as f32, ent.vy as f32, ent.vz as f32],
                        1.0,
                        0,
                        &[],
                    );
                }
            }
        }
    }
}
