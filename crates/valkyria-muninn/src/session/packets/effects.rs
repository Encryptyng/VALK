//! Explosions, world events, particles and sounds.

use crate::session::GameSession;
use crate::session::render_world_fx::is_critical_particle_id;
use valkyria_audio::SoundCategory;
use valkyria_core::{BlockPos, Face};
use valkyria_particles::vanilla_particles::EnumParticleTypes;
use valkyria_world::ClientWorld;
use valkyria_world::lighting::relight_at;
use valkyria_world::world_events::{SoundCueKind, WorldEventContext, handle_s28_effect};

impl GameSession {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_explosion_packet(
        &mut self,
        world: &mut ClientWorld,
        x: f32,
        y: f32,
        z: f32,
        radius: f32,
        affected_blocks: Vec<(i8, i8, i8)>,
        player_motion: [f32; 3],
    ) {
        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
            return;
        }
        // Vanilla Explosion.java uses (int) truncation toward zero, NOT .floor()!
        // Sound `"random.explode"` is broadcast by the server via `S29` to all players.
        let block_x = x as i32;
        let block_y = y as i32;
        let block_z = z as i32;
        // Exact vanilla 1.8.9 `Explosion.doExplosionB(true)` (`Explosion.java:135-143`):
        // `radius >= 2.0 && isSmoking` -> `EXPLOSION_HUGE` (emits 48 large blast clouds
        // over 8 ticks in ±4.0 blocks); otherwise single `EXPLOSION_LARGE`.
        if radius >= 2.0 {
            self.vanilla_particles.handle_s2a_packet(
                2, // EXPLOSION_HUGE
                true,
                [x, y, z],
                [1.0, 0.0, 0.0],
                1.0,
                0,
                &[],
            );
        } else {
            self.vanilla_particles.handle_s2a_packet(
                1, // EXPLOSION_LARGE
                true,
                [x, y, z],
                [0.0, 0.0, 0.0],
                1.0,
                0,
                &[],
            );
        }
        let rad_f64 = f64::from(radius.max(0.1));
        for (dx, dy, dz) in affected_blocks {
            let world_x = block_x + dx as i32;
            let world_y = block_y + dy as i32;
            let world_z = block_z + dz as i32;
            // Exact vanilla `Explosion.java:152-167`: billowing `EXPLOSION_NORMAL`
            // and `SMOKE_NORMAL` radiating outward from each affected block.
            let d0 = f64::from(world_x) + f64::from(self.world_event_rng.next_float());
            let d1 = f64::from(world_y) + f64::from(self.world_event_rng.next_float());
            let d2 = f64::from(world_z) + f64::from(self.world_event_rng.next_float());
            let mut d3 = d0 - f64::from(x);
            let mut d4 = d1 - f64::from(y);
            let mut d5 = d2 - f64::from(z);
            let d6 = (d3 * d3 + d4 * d4 + d5 * d5).sqrt().max(1e-4);
            d3 /= d6;
            d4 /= d6;
            d5 /= d6;
            let rf = f64::from(self.world_event_rng.next_float());
            let d7 = (0.5 / (d6 / rad_f64 + 0.1)) * (rf * rf + 0.3);
            d3 *= d7;
            d4 *= d7;
            d5 *= d7;
            let mid = [
                ((d0 + f64::from(x)) * 0.5) as f32,
                ((d1 + f64::from(y)) * 0.5) as f32,
                ((d2 + f64::from(z)) * 0.5) as f32,
            ];
            let vel = [d3 as f32, d4 as f32, d5 as f32];
            self.vanilla_particles.handle_s2a_packet(0, true, mid, vel, 1.0, 0, &[]);
            self.vanilla_particles
                .handle_s2a_packet(11, false, [d0 as f32, d1 as f32, d2 as f32], vel, 1.0, 0, &[]);
            let prev = world.get_block(world_x, world_y, world_z);
            if prev != 0 {
                world.apply_block_change(world_x, world_y, world_z, 0);
                relight_at(world, world_x, world_y, world_z);
            }
        }
        self.physics.motion_x += player_motion[0] as f64;
        self.physics.motion_y += player_motion[1] as f64;
        self.physics.motion_z += player_motion[2] as f64;
    }

    pub(super) fn handle_effect_packet(
        &mut self,
        world: &mut ClientWorld,
        effect_id: i32,
        pos: BlockPos,
        data: i32,
        disable_relative_volume: bool,
    ) {
        let target_state = world.get_block(pos.x, pos.y, pos.z);
        // Exact vanilla `RenderGlobal.broadcastSound` (`RenderGlobal.java:1894-1896`) uses
        // `renderViewEntity.{posX,posY,posZ}` (feet position), and `ItemDye.spawnBonemealParticles`
        // (`ItemDye.java:117`) uses `block.getBlockBoundsMaxY()`!
        let target_block_max_y = self
            .selection_bounds(world, pos)
            .map(|b| f64::from((b[4] - pos.y as f32).clamp(0.0, 1.0)))
            .unwrap_or(1.0);
        let ctx = WorldEventContext {
            viewer_pos: Some([self.physics.pos_x, self.physics.pos_y, self.physics.pos_z]),
            target_block_is_air: target_state == 0,
            target_block_max_y,
        };
        let out = handle_s28_effect(
            effect_id,
            [pos.x, pos.y, pos.z],
            data,
            disable_relative_volume,
            &ctx,
            &mut self.world_event_rng,
        );
        for s in out.sounds {
            match s.kind {
                SoundCueKind::Positioned | SoundCueKind::Broadcast => {
                    self.audio
                        .play_sound_event(&s.sound, SoundCategory::Blocks, Some(s.pos), s.volume, s.pitch);
                }
                SoundCueKind::PlayRecord { record_item_id, .. } => {
                    let block_pos = [
                        s.pos[0].floor() as i32,
                        s.pos[1].floor() as i32,
                        s.pos[2].floor() as i32,
                    ];
                    self.audio.play_record_at(block_pos, &s.sound);
                    let disc_label = match record_item_id {
                        2256 => "C418 - 13",
                        2257 => "C418 - cat",
                        2258 => "C418 - blocks",
                        2259 => "C418 - chirp",
                        2260 => "C418 - far",
                        2261 => "C418 - mall",
                        2262 => "C418 - mellohi",
                        2263 => "C418 - stal",
                        2264 => "C418 - strad",
                        2265 => "C418 - ward",
                        2266 => "C418 - 11",
                        2267 => "C418 - wait",
                        _ => "Music Disc",
                    };
                    self.record_is_playing = true;
                    self.titles.show_action_bar(format!("Now playing: {disc_label}"));
                }
                SoundCueKind::StopRecord { .. } => {
                    let block_pos = [
                        s.pos[0].floor() as i32,
                        s.pos[1].floor() as i32,
                        s.pos[2].floor() as i32,
                    ];
                    self.audio.stop_record_at(block_pos);
                    self.record_is_playing = false;
                }
            }
        }
        if effect_id == 2001 {
            let block_id = (data & 0x0FFF) as u16;
            let meta = ((data >> 12) & 0x0F) as u16;
            let block_state = (block_id << 4) | meta;
            if block_id != 0 {
                let (uv, tint) =
                    self.block_particle_uv_and_tint_at(Some(world), Some((pos.x, pos.y, pos.z)), block_state, Face::Up);
                self.particles
                    .spawn_block_break([pos.x as f32, pos.y as f32, pos.z as f32], uv, tint);
            }
        } else {
            // S28 splash potions shade colored spell particles; other particles use the same path as S2A.
            for p in out.particles {
                let wid = p.kind.wire_id() as i32;
                if !is_critical_particle_id(wid) && !self.should_spawn_ambient_particle() {
                    continue;
                }
                let pos = [p.pos[0] as f32, p.pos[1] as f32, p.pos[2] as f32];
                let velocity = [p.velocity[0] as f32, p.velocity[1] as f32, p.velocity[2] as f32];
                if effect_id == 2002 && matches!(wid, 13 | 14) {
                    let kind = if wid == 14 {
                        EnumParticleTypes::SpellInstant
                    } else {
                        EnumParticleTypes::Spell
                    };
                    let rgb = p.color_rgb.unwrap_or([0.22, 0.36, 0.79]);
                    self.vanilla_particles
                        .spawn_colored_spell(kind, pos, velocity, p.velocity_multiplier, rgb);
                } else {
                    self.vanilla_particles.handle_s2a_packet(
                        wid,
                        false,
                        pos,
                        velocity,
                        p.velocity_multiplier,
                        0,
                        &p.data,
                    );
                }
            }
        }
    }

    pub(super) fn handle_sound_effect_packet(
        &mut self,
        sound_name: String,
        [x_fixed8, y_fixed8, z_fixed8]: [i32; 3],
        volume: f32,
        pitch: u8,
    ) {
        let pos = [x_fixed8 as f64 / 8.0, y_fixed8 as f64 / 8.0, z_fixed8 as f64 / 8.0];
        let pitch_f = (pitch as f32) / 63.0;
        if volume.is_finite() && pitch_f.is_finite() {
            self.audio
                .play_sound_event(&sound_name, SoundCategory::Blocks, Some(pos), volume, pitch_f);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_particles_packet(
        &mut self,
        particle_id: i32,
        long_distance: bool,
        [x, y, z]: [f32; 3],
        [offset_x, offset_y, offset_z]: [f32; 3],
        particle_data: f32,
        count: i32,
        extra_args: Vec<i32>,
    ) {
        if particle_id == 41 {
            // Vanilla `MobAppearance` (particle ID 41): 30-tick translucent Elder Guardian zoom-in!
            self.mob_appearance_age = Some(0);
        }
        if long_distance || is_critical_particle_id(particle_id) || self.should_spawn_ambient_particle() {
            self.vanilla_particles.handle_s2a_packet(
                particle_id,
                long_distance,
                [x, y, z],
                [offset_x, offset_y, offset_z],
                particle_data,
                count,
                &extra_args,
            );
        }
    }
}
