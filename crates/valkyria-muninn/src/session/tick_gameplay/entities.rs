//! Remote entity movement, riding, collision, audio and animation ticks.

use super::{guardian_beam_loop_vol_pitch, minecart_base_loop_volume};
use crate::session::GameSession;
use valkyria_audio::SoundCategory;
use valkyria_entities::EntityKind;
use valkyria_mesher::smooth_light::SmoothLightSource;
use valkyria_models::armor_layers::CapePhysicsState;
use valkyria_particles::sky_mesh::{BiomePrecipitation, biome_precipitation};
use valkyria_world::{ClientWorld, blocks, raycast_blocks};
use std::collections::HashSet;

impl GameSession {
    pub(in crate::session) fn tick_world_entities_and_collisions(&mut self, world: &ClientWorld) {
        let mounted_vehicle_id = self.riding.mounted_vehicle_id();
        for (&eid, ent) in self.entities.iter_mut() {
            ent.is_riding = self.extended_entities.riding().is_riding(eid);
            ent.is_locally_ridden = mounted_vehicle_id == Some(eid);
        }
        self.entities.tick_all();
        self.tick_entity_sounds(mounted_vehicle_id);
        self.tick_remote_capes();
        self.track_lightning();
        self.tick_entity_motion(world);
        self.sync_passenger_positions(mounted_vehicle_id);
        self.tick_entity_particles(world);
        self.extended_entities.tick_all();
        self.tick_mob_animations(world);
    }

    fn tick_entity_sounds(&mut self, mounted_vehicle_id: Option<i32>) {
        // Exact vanilla 1.8.9 moving/looping entity sounds (`MovingSoundMinecart`,
        // `MovingSoundMinecartRiding`, `GuardianSound`).
        let mut active_audio_keys: HashSet<(i32, u8)> = HashSet::new();
        let mut active_guardian_eids: HashSet<i32> = HashSet::new();
        for (&eid, ent) in self.entities.iter() {
            if matches!(ent.kind, EntityKind::Object(10)) {
                let horiz_spd = (ent.vx * ent.vx + ent.vz * ent.vz).sqrt() as f32;
                let vol = minecart_base_loop_volume(horiz_spd);
                active_audio_keys.insert((eid, 0));
                self.audio.update_entity_loop_sound(
                    (eid, 0),
                    "minecart.base",
                    SoundCategory::Neutral,
                    Some([ent.x, ent.y, ent.z]),
                    vol,
                    1.0,
                );
                if mounted_vehicle_id == Some(eid) {
                    let inside_vol = if horiz_spd >= 0.01 {
                        horiz_spd.clamp(0.0, 1.0) * 0.75
                    } else {
                        0.0
                    };
                    active_audio_keys.insert((eid, 1));
                    self.audio.update_entity_loop_sound(
                        (eid, 1),
                        "minecart.inside",
                        SoundCategory::Neutral,
                        None,
                        inside_vol,
                        1.0,
                    );
                }
            } else if matches!(ent.kind, EntityKind::Mob(68))
                && let Some(g) = self.extended_entities.state(eid).and_then(|st| st.guardian())
                && g.targeted_entity_id != 0
            {
                active_guardian_eids.insert(eid);
                let duration_ticks: u16 = if g.is_elder() { 60 } else { 80 };
                let entry = self.guardian_beam_ticks.entry(eid).or_insert((g.targeted_entity_id, 0));
                if entry.0 != g.targeted_entity_id {
                    *entry = (g.targeted_entity_id, 0);
                }
                entry.1 = entry.1.saturating_add(1).min(duration_ticks);
                let (vol, pitch) = guardian_beam_loop_vol_pitch(entry.1, g.is_elder());
                active_audio_keys.insert((eid, 2));
                self.audio.update_entity_loop_sound(
                    (eid, 2),
                    "mob.guardian.attack",
                    SoundCategory::Hostile,
                    None,
                    vol,
                    pitch,
                );
            }
        }
        self.guardian_beam_ticks
            .retain(|eid, _| active_guardian_eids.contains(eid));
        self.audio.retain_entity_loop_sounds(|k| active_audio_keys.contains(k));
    }

    fn tick_remote_capes(&mut self) {
        // Tick persistent 20-TPS `LayerCape` chasing spring physics for all remote players!
        for (&eid, ent) in self.entities.iter() {
            if matches!(ent.kind, EntityKind::Player { .. }) {
                let state = self
                    .remote_cape_states
                    .entry(eid)
                    .or_insert_with(|| CapePhysicsState::at_position([ent.x, ent.y, ent.z], ent.render_yaw_offset));
                state.tick([ent.x, ent.y, ent.z], ent.render_yaw_offset, ent.on_ground);
            }
        }
    }

    fn track_lightning(&mut self) {
        if self
            .entities
            .iter()
            .any(|(_, e)| matches!(e.kind, EntityKind::Lightning) && e.lightning_state >= 0)
        {
            self.last_lightning_bolt_ticks = 2;
        }
    }

    fn tick_entity_motion(&mut self, world: &ClientWorld) {
        // Client-side Arrow block sticking/unsticking & Item/TNT/FallingBlock floor collision
        // matching `EntityArrow.onUpdate` (`EntityArrow.java:157-315`) and `Entity.moveEntity`.
        for (&eid, ent) in self.entities.iter_mut() {
            match ent.kind {
                EntityKind::Object(78) => {
                    // Vanilla `EntityArmorStand.hasNoGravity` (`EntityArmorStand.java:48, 170`):
                    // disable vertical gravity velocity when DW 10 bit `0x02` (`no_gravity`) is set.
                    if self
                        .extended_entities
                        .state(eid)
                        .and_then(|s| s.armor_stand())
                        .is_some_and(|st| st.no_gravity)
                    {
                        ent.vy = 0.0;
                    }
                }
                EntityKind::Mob(65) => {
                    // Exact vanilla `EntityBat.onUpdate` (`EntityBat.java:90-100`):
                    // ceiling-hanging Y snap and 0.6× fall damping.
                    let is_hanging = self
                        .extended_entities
                        .state(eid)
                        .and_then(|s| s.bat())
                        .is_some_and(|b| b.hanging);
                    ent.tick_bat_client(is_hanging);
                }
                EntityKind::Object(60) => {
                    if ent.in_ground {
                        if let Some([block_x, block_y, block_z]) = ent.in_tile_pos {
                            let cur = world.get_block(block_x, block_y, block_z);
                            if cur != ent.in_tile_state {
                                ent.in_ground = false;
                                ent.in_tile_pos = None;
                                ent.in_tile_state = 0;
                            }
                        } else {
                            ent.in_ground = false;
                        }
                    } else {
                        let dx = ent.x - ent.prev_x;
                        let dy = ent.y - ent.prev_y;
                        let dz = ent.z - ent.prev_z;
                        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                        if dist > 1e-4 {
                            let dir = [dx / dist, dy / dist, dz / dist];
                            if let Some(hit) = raycast_blocks(world, [ent.prev_x, ent.prev_y, ent.prev_z], dir, dist) {
                                let block_state = world.get_block(hit.pos.x, hit.pos.y, hit.pos.z);
                                if block_state != 0 && valkyria_world::block_props(block_state).solid_collision {
                                    ent.x = hit.hit_pos[0];
                                    ent.y = hit.hit_pos[1];
                                    ent.z = hit.hit_pos[2];
                                    ent.vx = 0.0;
                                    ent.vy = 0.0;
                                    ent.vz = 0.0;
                                    ent.in_ground = true;
                                    ent.on_ground = true;
                                    ent.in_tile_pos = Some([hit.pos.x, hit.pos.y, hit.pos.z]);
                                    ent.in_tile_state = block_state;
                                    ent.arrow_shake = 7;
                                }
                            }
                        }
                    }
                }
                EntityKind::Item | EntityKind::Object(50) | EntityKind::Object(70) => {
                    if ent.vy <= 0.0 {
                        let block_x = ent.x.floor() as i32;
                        let block_y = (ent.y - 0.02).floor() as i32;
                        let block_z = ent.z.floor() as i32;
                        let below = world.get_block(block_x, block_y, block_z);
                        if below != 0 && valkyria_world::block_props(below).solid_collision {
                            let floor_y = (block_y + 1) as f64;
                            if ent.y <= floor_y + 0.05 && ent.prev_y >= floor_y - 0.25 {
                                ent.y = floor_y;
                                ent.vy = 0.0;
                                ent.on_ground = true;
                                ent.vx *= 0.7;
                                ent.vz *= 0.7;
                            }
                        }
                    }
                    if matches!(ent.kind, EntityKind::Item) {
                        self.item_physics.update(ent, world, self.tick_count);
                    }
                }
                _ => {}
            }
        }
        self.item_physics.prune(self.tick_count);
    }

    fn sync_passenger_positions(&mut self, mounted_vehicle_id: Option<i32>) {
        // Sync remote riding entities to their mounted vehicles (`Entity.updateRiderPosition`)
        let rider_pairs: Vec<(i32, i32)> = self
            .entities
            .iter()
            .filter_map(|(&eid, _)| self.extended_entities.riding().vehicle_of(eid).map(|mount_id| (eid, mount_id)))
            .collect();
        for (rider_id, veh_id) in rider_pairs {
            if rider_id == self.self_entity_id {
                continue;
            }
            let veh_info = self.entities.get(veh_id).map(|v| {
                (
                    v.x,
                    v.y,
                    v.z,
                    v.prev_x,
                    v.prev_y,
                    v.prev_z,
                    v.kind.clone(),
                    v.height,
                    if matches!(v.kind, EntityKind::Mob(_) | EntityKind::Player { .. }) {
                        v.render_yaw_offset
                    } else {
                        v.yaw
                    },
                    if matches!(v.kind, EntityKind::Mob(_) | EntityKind::Player { .. }) {
                        v.prev_render_yaw_offset
                    } else {
                        v.prev_yaw
                    },
                )
            });
            let (horse_rearing, prev_horse_rearing) = self
                .extended_entities
                .state(veh_id)
                .map(|st| (st.horse_rearing_amount(1.0), st.horse_prev_rearing_amount()))
                .unwrap_or((0.0, 0.0));
            let rider_yaw_pitch = self.entities.get(rider_id).map(|r| (r.yaw, r.pitch));
            if let Some((vx, vy, vz, pvx, pvy, pvz, vkind, vheight, vyaw, pvyaw)) = veh_info {
                if matches!(vkind, EntityKind::Mob(100))
                    && let Some((ry, rp)) = rider_yaw_pitch
                    && let Some(mount) = self.entities.get_mut(veh_id)
                {
                    mount.sync_ridden_horse_yaw(ry, rp);
                }
                if let Some(rider) = self.entities.get_mut(rider_id) {
                    let off = Self::vehicle_mounted_offset_ex(
                        &vkind,
                        vheight,
                        vyaw,
                        horse_rearing,
                        &rider.kind,
                        rider.is_baby,
                    );
                    let prev_off = Self::vehicle_mounted_offset_ex(
                        &vkind,
                        vheight,
                        pvyaw,
                        prev_horse_rearing,
                        &rider.kind,
                        rider.is_baby,
                    );
                    rider.prev_x = pvx + prev_off[0];
                    rider.prev_y = pvy + prev_off[1];
                    rider.prev_z = pvz + prev_off[2];
                    rider.x = vx + off[0];
                    rider.y = vy + off[1];
                    rider.z = vz + off[2];
                    if matches!(vkind, EntityKind::Mob(_) | EntityKind::Player { .. }) {
                        rider.sync_rider_body_yaw(vyaw);
                    }
                }
            }
        }
        // Sync locally ridden horse yaw/pitch (`EntityHorse.moveEntityWithHeading`)
        if let Some(mount_id) = mounted_vehicle_id
            && let Some(mount) = self.entities.get_mut(mount_id)
            && matches!(mount.kind, EntityKind::Mob(100))
        {
            mount.sync_ridden_horse_yaw(self.physics.yaw, self.physics.pitch);
        }
    }

    fn tick_mob_animations(&mut self, world: &ClientWorld) {
        // Exact vanilla 1.8.9 client-side mob animation & fluid ticks:
        // Slime/MagmaCube squish, Squid swimming/beached pitch+yaw+tentacles,
        // Chicken airborne wing flap, Guardian tail/spikes/laser/flop, Wolf wet/shake!
        let is_entity_in_water = |x: f64, y: f64, z: f64, width: f32, height: f32| -> bool {
            let hw = (width as f64 * 0.5).max(0.1);
            let min_x = (x - hw).floor() as i32;
            let max_x = (x + hw).floor() as i32;
            let min_y = y.floor() as i32;
            let max_y = (y + height as f64 - 0.01).floor() as i32;
            let min_z = (z - hw).floor() as i32;
            let max_z = (z + hw).floor() as i32;
            for block_x in min_x..=max_x {
                for block_y in min_y..=max_y {
                    for block_z in min_z..=max_z {
                        if matches!(blocks::block_id(world.get_block(block_x, block_y, block_z)), 8 | 9) {
                            return true;
                        }
                    }
                }
            }
            false
        };
        let is_entity_in_rain = |x: f64, y: f64, z: f64, height: f32| -> bool {
            if self.dimension != 0 || self.weather.rain_strength <= 0.2 {
                return false;
            }
            let block_x = x.floor() as i32;
            let block_z = z.floor() as i32;
            if !matches!(
                biome_precipitation(world.get_biome_id(block_x, block_z)),
                BiomePrecipitation::Rain
            ) {
                return false;
            }
            let top_y = (y + height as f64).floor() as i32;
            ((top_y + 1).max(0)..256)
                .all(|yy| !valkyria_world::block_props(world.get_block(block_x, yy, block_z)).solid_collision)
        };
        let mut guardian_flops: Vec<[f64; 3]> = Vec::new();
        for (&eid, ent) in self.entities.iter_mut() {
            match ent.kind {
                EntityKind::Mob(mt @ (55 | 62)) => {
                    if let Some(ext) = self.extended_entities.state_mut(eid) {
                        ext.tick_slime_squish(ent.on_ground, mt == 62);
                    }
                }
                EntityKind::Mob(94) => {
                    // Exact vanilla `EntitySquid.onLivingUpdate`: swim pitch/yaw/tentacles + beached `-90°` flail.
                    let in_water = is_entity_in_water(ent.x, ent.y, ent.z, ent.width, ent.height);
                    let (motion_x, motion_y, motion_z) = if ent.vx.abs() > 1e-6 || ent.vy.abs() > 1e-6 || ent.vz.abs() > 1e-6 {
                        (ent.vx, ent.vy, ent.vz)
                    } else {
                        (ent.x - ent.prev_x, ent.y - ent.prev_y, ent.z - ent.prev_z)
                    };
                    if let Some(ext) = self.extended_entities.state_mut(eid) {
                        let new_yaw = ext.tick_squid_client(eid, in_water, motion_x, motion_y, motion_z, ent.render_yaw_offset);
                        ent.apply_squid_yaw(new_yaw);
                    }
                }
                EntityKind::Mob(93) => {
                    if let Some(ext) = self.extended_entities.state_mut(eid) {
                        ext.tick_chicken_wings(ent.on_ground);
                    }
                }
                EntityKind::Mob(68) => {
                    let in_water = is_entity_in_water(ent.x, ent.y, ent.z, ent.width, ent.height);
                    if let Some(ext) = self.extended_entities.state_mut(eid) {
                        let flop = ext.tick_guardian_client(eid, in_water, ent.on_ground);
                        if flop {
                            guardian_flops.push([ent.x, ent.y, ent.z]);
                        }
                        if ext.guardian().is_some_and(|g| g.targeted_entity_id != 0) {
                            ent.apply_guardian_target_yaw_lock();
                        }
                    }
                }
                EntityKind::Mob(95) => {
                    let wet = is_entity_in_water(ent.x, ent.y, ent.z, ent.width, ent.height)
                        || is_entity_in_rain(ent.x, ent.y, ent.z, ent.height);
                    if let Some(ext) = self.extended_entities.state_mut(eid) {
                        ext.tick_wolf_wet(wet);
                    }
                }
                _ => {}
            }
        }
        for pos in guardian_flops {
            let pitch = 1.0 + (self.world_event_rng.next_float() - self.world_event_rng.next_float()) * 0.2;
            self.audio.play_sound_event(
                "mob.guardian.flop",
                SoundCategory::Hostile,
                Some(pos),
                1.0,
                pitch.clamp(0.5, 2.0),
            );
        }
        self.extended_entities.sync_to_entity_store(&mut self.entities);
        // Smooth Creeper swell animation ticks (`EntityCreeper.onUpdate`, 0..=30; stops when dead!)
        {
            let mut creepers: Vec<(i32, bool)> = Vec::new();
            for (id, ent) in self.entities.iter() {
                if matches!(ent.kind, EntityKind::Mob(50)) {
                    let ext_opt = self.extended_entities.state(*id);
                    let swelling = !ent.is_dead
                        && ext_opt
                            .and_then(|e| e.creeper())
                            .is_some_and(|c| c.state > 0 || c.ignited);
                    creepers.push((*id, swelling));
                }
            }
            for (id, swelling) in creepers {
                let entry = self.creeper_swell_ticks.entry(id).or_insert((0.0, 0.0));
                entry.0 = entry.1;
                entry.1 = (entry.1 + if swelling { 1.0 } else { -1.0 }).clamp(0.0, 30.0);
                // Creeper fuse sound `"creeper.primed"` is broadcast by the server via `S29`.
            }
        }
    }
}
