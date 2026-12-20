//! Equipment, item collection, riding, motion and entity removal.

use super::align_arrow_entity_rotation;
use crate::session::GameSession;
use crate::session::caches::{PickupFx, PickupFxVisual};
use crate::session::render_items::extract_skull_owner_profile;
use valkyria_entities::EntityKind;
use valkyria_nbt::ItemStack;
use valkyria_physics::player_sp::ActivePotionEffect;
use valkyria_physics::vehicles::{BoatPhysicsState, VehicleKind};

impl GameSession {
    pub(super) fn handle_entity_equipment_packet(&mut self, entity_id: i32, slot: i16, item: Option<ItemStack>) {
        if (0..=4).contains(&slot) {
            if let Some(ref st) = item
                && st.item_id == 397
                && st.damage == 3
            {
                self.request_skull_profile(extract_skull_owner_profile(st.nbt.as_ref()));
            }
            if slot == 0
                && let Some(ent) = self.entities.get_mut(entity_id)
            {
                ent.held_item_id = item.as_ref().map(|s| s.item_id).unwrap_or(0);
            }
            self.extended_entities.set_equipment(entity_id, slot, item);
        }
    }

    pub(super) fn handle_collect_item_packet(&mut self, collected_eid: i32, collector_eid: i32) {
        // Exact vanilla `NetHandlerPlayClient.handleCollectItem` (`NetHandlerPlayClient.java:634-654`):
        // play sound, snapshot collected item/XP orb for 3-tick `EntityPickupFX` flight,
        // then remove the collected entity immediately.
        if let Some(collected) = self.entities.get(collected_eid) {
            let is_xp = matches!(collected.kind, EntityKind::XpOrb);
            let start_pos = [collected.x, collected.y, collected.z];
            let collector_pos = if collector_eid == self.self_entity_id {
                [self.physics.pos_x, self.physics.pos_y, self.physics.pos_z]
            } else if let Some(e) = self.entities.get(collector_eid) {
                [e.x, e.y, e.z]
            } else {
                [self.physics.pos_x, self.physics.pos_y, self.physics.pos_z]
            };
            let visual_opt = if is_xp {
                Some(PickupFxVisual::XpOrb {
                    xp_value: collected.object_data.max(1) as i16,
                    age_ticks: collected.age_ticks as f32,
                })
            } else if matches!(collected.kind, EntityKind::Item) {
                let stack = self
                    .extended_entities
                    .state(collected_eid)
                    .and_then(|s| s.dropped_item.clone())
                    .unwrap_or(ItemStack {
                        item_id: 1,
                        count: 1,
                        damage: 0,
                        nbt: None,
                    });
                Some(PickupFxVisual::Item {
                    stack,
                    age_ticks: collected.age_ticks as f32,
                    hover_start: ((collected.id as f32) * 0.73).rem_euclid(std::f32::consts::TAU),
                })
            } else {
                None
            };
            if let Some(visual) = visual_opt {
                if self.pickup_fx.len() >= 64 {
                    self.pickup_fx.remove(0);
                }
                self.pickup_fx.push(PickupFx {
                    start_pos,
                    collector_eid,
                    fallback_target: collector_pos,
                    y_offset: 0.5,
                    age: 0,
                    max_age: 3,
                    visual,
                });
            }
            // Item/XP pickup sounds (`random.pop` / `random.orb`) are broadcast by the
            // server via `S29` to all players — do not double-play locally on `S0D`!
            self.entities.destroy_entities(&[collected_eid]);
            self.extended_entities.destroy_entities(&[collected_eid]);
        }
    }

    pub(super) fn handle_entity_attach_packet(&mut self, entity_id: i32, vehicle_id: i32, leash: bool) {
        self.extended_entities.apply_attach(entity_id, vehicle_id, leash);
        if leash {
            if vehicle_id >= 0 {
                self.leashed_entities.insert(entity_id, vehicle_id);
            } else {
                self.leashed_entities.remove(&entity_id);
            }
        }
        if entity_id == self.self_entity_id && !leash {
            let prev_vid = self.riding.mounted_vehicle_id();
            // Vanilla `NetHandlerPlayClient.java:745-769` + `Entity.mountEntity`:
            // if `vehicle_id < 0` OR `vehicle_id` does not exist in `self.entities`,
            // dismount cleanly and relocate player to `(veh.x, veh.y + veh.height, veh.z)`.
            let resolved_vehicle = if vehicle_id < 0 {
                None
            } else {
                self.entities.get(vehicle_id).map(|ent| match ent.kind {
                    EntityKind::Mob(100) => {
                        let saddled = self
                            .extended_entities
                            .state(vehicle_id)
                            .and_then(|st| st.horse())
                            .is_some_and(|h| h.is_saddled());
                        VehicleKind::Horse { saddled }
                    }
                    EntityKind::Object(1) => VehicleKind::Boat,
                    EntityKind::Object(10) => VehicleKind::Minecart,
                    EntityKind::Mob(90) => VehicleKind::Pig,
                    _ => VehicleKind::Other,
                })
            };
            if let Some(vkind) = resolved_vehicle {
                if let Some(old_vid) = prev_vid
                    && old_vid != vehicle_id
                    && let Some(old_veh) = self.entities.get_mut(old_vid)
                {
                    old_veh.is_locally_ridden = false;
                }
                if let Some(new_veh) = self.entities.get_mut(vehicle_id) {
                    new_veh.is_locally_ridden = true;
                    if matches!(vkind, VehicleKind::Boat) {
                        let mut boat_physics = BoatPhysicsState::new(new_veh.x, new_veh.y, new_veh.z);
                        boat_physics.prev_pos_x = new_veh.prev_x;
                        boat_physics.prev_pos_y = new_veh.prev_y;
                        boat_physics.prev_pos_z = new_veh.prev_z;
                        boat_physics.yaw = new_veh.yaw;
                        boat_physics.pitch = new_veh.pitch;
                        boat_physics.prev_yaw = new_veh.prev_yaw;
                        boat_physics.prev_pitch = new_veh.prev_pitch;
                        boat_physics.set_velocity(new_veh.vx, new_veh.vy, new_veh.vz);
                        boat_physics.on_ground = new_veh.on_ground;
                        boat_physics.set_is_boat_empty(false);
                        self.local_boat_physics = Some((vehicle_id, boat_physics));
                    } else {
                        self.local_boat_physics = None;
                    }
                } else {
                    self.local_boat_physics = None;
                }
                let newly_mounted = self.riding.on_entity_attach(entity_id, vehicle_id, false, vkind);
                if newly_mounted {
                    self.titles.show_action_bar("Press LSHIFT to dismount".to_string());
                }
            } else {
                if let Some(old_vid) = prev_vid
                    && let Some(mount) = self.entities.get_mut(old_vid)
                {
                    mount.is_locally_ridden = false;
                    let dx = mount.x;
                    let dy = mount.y + f64::from(mount.height);
                    let dz = mount.z;
                    self.physics.set_position(dx, dy, dz);
                }
                self.riding.on_entity_attach(entity_id, -1, false, VehicleKind::Other);
                self.local_boat_physics = None;
                self.physics.is_riding = false;
            }
        }
    }

    pub(super) fn handle_entity_effect_packet(
        &mut self,
        entity_id: i32,
        effect_id: i8,
        amplifier: i8,
        duration: i32,
        hide_particles: bool,
    ) {
        if entity_id == self.self_entity_id {
            // Exact vanilla `NetHandlerPlayClient.handleEntityEffect` (`NetHandlerPlayClient.java:1145-1153`):
            // `packets.rs` already decoded wire `showParticles != 0` into `hide_particles = !show_particles`,
            // so `ActivePotionEffect.show_particles` is `!hide_particles`!
            self.potions.add_effect(ActivePotionEffect::new(
                effect_id as u8,
                amplifier as u8,
                duration,
                !hide_particles,
            ));
        }
    }

    pub(super) fn handle_remove_entity_effect_packet(&mut self, entity_id: i32, effect_id: i8) {
        if entity_id == self.self_entity_id {
            self.potions.remove_effect(effect_id as u8);
        }
    }

    pub(super) fn handle_entity_velocity_packet(&mut self, entity_id: i32, [vx, vy, vz]: [i16; 3]) {
        if entity_id == self.self_entity_id {
            self.physics.motion_x = vx as f64 / 8000.0;
            self.physics.motion_y = vy as f64 / 8000.0;
            self.physics.motion_z = vz as f64 / 8000.0;
        } else {
            self.entities.apply_velocity(entity_id, vx, vy, vz);
            if let Some((boat_id, boat_physics)) = &mut self.local_boat_physics
                && *boat_id == entity_id
            {
                boat_physics.set_velocity(vx as f64 / 8000.0, vy as f64 / 8000.0, vz as f64 / 8000.0);
            }
            if let Some(ent) = self.entities.get_mut(entity_id)
                && matches!(ent.kind, EntityKind::Object(60))
            {
                align_arrow_entity_rotation(ent, ent.age_ticks <= 1);
            }
        }
    }

    pub(super) fn handle_destroy_entities_packet(&mut self, ids: Vec<i32>) {
        if let Some(mount_id) = self.riding.mounted_vehicle_id()
            && ids.contains(&mount_id)
        {
            if let Some(mount) = self.entities.get(mount_id) {
                let dx = mount.x;
                let dy = mount.y + f64::from(mount.height);
                let dz = mount.z;
                self.physics.set_position(dx, dy, dz);
            }
            self.riding.dismount();
            self.local_boat_physics = None;
            self.physics.is_riding = false;
        }
        if let Some((boat_id, _)) = self.local_boat_physics
            && ids.contains(&boat_id)
        {
            self.local_boat_physics = None;
        }
        if let Some(cam_id) = self.camera_entity_id
            && ids.contains(&cam_id)
        {
            self.camera_entity_id = None;
        }
        if let Some(bob_id) = self.local_fishing_bobber_id
            && ids.contains(&bob_id)
        {
            self.local_fishing_bobber_id = None;
            self.usable_items.set_fishing_bobber_active(false);
        }
        for id in &ids {
            self.leashed_entities.remove(id);
            self.leashed_entities.retain(|_, holder| *holder != *id);
            self.remote_cape_states.remove(id);
            self.entity_max_health.remove(id);
            self.entity_horse_jump_strength.remove(id);
            self.golem_rose_ticks.remove(id);
            self.creeper_swell_ticks.remove(id);
            self.guardian_beam_ticks.remove(id);
            self.entity_nbt.remove(id);
        }
        self.entities.destroy_entities(&ids);
        self.extended_entities.destroy_entities(&ids);
    }

    pub(super) fn handle_entity_rel_move_packet(&mut self, entity_id: i32, [dx, dy, dz]: [i8; 3], on_ground: bool) {
        self.entities.apply_rel_move(entity_id, dx, dy, dz, on_ground);
        self.sync_boat_after_move(entity_id, None);
    }

    pub(super) fn handle_entity_look_move_packet(
        &mut self,
        entity_id: i32,
        [dx, dy, dz]: [i8; 3],
        yaw: i8,
        pitch: i8,
        on_ground: bool,
    ) {
        self.entities
            .apply_look_move(entity_id, dx, dy, dz, yaw, pitch, on_ground);
        self.sync_boat_after_move(entity_id, Some((yaw, pitch)));
    }

    /// S15 moves without rotating. S17 provides angles in units of 1/256 turns.
    fn sync_boat_after_move(&mut self, entity_id: i32, angles: Option<(i8, i8)>) {
        if let Some((id, boat)) = &mut self.local_boat_physics
            && *id == entity_id
            && let Some(ent) = self.entities.get(entity_id)
        {
            let [x, y, z] = ent.server_pos_fixed.map(|v| v as f64 / 32.0);
            let (yaw, pitch) = match angles {
                Some((y, p)) => (y as f32 * 360.0 / 256.0, p as f32 * 360.0 / 256.0),
                None => (boat.yaw, boat.pitch),
            };
            boat.set_position_and_rotation2(x, y, z, yaw, pitch, 3, false, true);
        }
    }

    pub(super) fn handle_entity_teleport_packet(
        &mut self,
        entity_id: i32,
        [x_fixed, y_fixed, z_fixed]: [i32; 3],
        yaw: i8,
        pitch: i8,
        on_ground: bool,
    ) {
        self.entities
            .apply_teleport(entity_id, x_fixed, y_fixed, z_fixed, yaw, pitch, on_ground);
        if let Some((boat_id, boat_physics)) = &mut self.local_boat_physics
            && *boat_id == entity_id
        {
            boat_physics.set_position_and_rotation2(
                x_fixed as f64 / 32.0,
                y_fixed as f64 / 32.0,
                z_fixed as f64 / 32.0,
                (yaw as f32) * 360.0 / 256.0,
                (pitch as f32) * 360.0 / 256.0,
                3,
                true,
                true,
            );
            if let Some(ent) = self.entities.get_mut(entity_id) {
                ent.prev_x = boat_physics.prev_pos_x;
                ent.prev_y = boat_physics.prev_pos_y;
                ent.prev_z = boat_physics.prev_pos_z;
                ent.x = boat_physics.pos_x;
                ent.y = boat_physics.pos_y;
                ent.z = boat_physics.pos_z;
                ent.prev_yaw = boat_physics.prev_yaw;
                ent.yaw = boat_physics.yaw;
                ent.prev_pitch = boat_physics.prev_pitch;
                ent.pitch = boat_physics.pitch;
                ent.vx = boat_physics.motion_x;
                ent.vy = boat_physics.motion_y;
                ent.vz = boat_physics.motion_z;
            }
        }
    }
}
