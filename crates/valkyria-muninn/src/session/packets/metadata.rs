//! Data watcher fields, entity NBT and attribute updates.

use crate::session::GameSession;
use valkyria_entities::EntityKind;
use valkyria_entities::living_state::{MetadataEntry, MetadataValue};
use valkyria_nbt::NbtCompound;
use valkyria_protocol::packets::EntityProperty;
use valkyria_protocol::{EntityMetadataEntry, EntityMetadataValue};

impl GameSession {
    pub(super) fn apply_raw_entity_metadata(&mut self, entity_id: i32, entries: Vec<EntityMetadataEntry>) {
        if entries.is_empty() {
            return;
        }
        let mut converted = Vec::with_capacity(entries.len());
        for entry in entries {
            if entry.index == 0
                && let EntityMetadataValue::Byte(flags) = entry.value
            {
                let burning = (flags & 0x01) != 0;
                let sneaking = (flags & 0x02) != 0;
                let sprinting = (flags & 0x08) != 0;
                let using = (flags & 0x10) != 0;
                let invisible = (flags & 0x20) != 0;
                if entity_id == self.self_entity_id {
                    self.on_fire = burning;
                    self.self_invisible_flag = invisible;
                    // Exact vanilla `NetHandlerPlayClient.handleEntityMetadata` (`NetHandlerPlayClient.java:423`):
                    // `DataWatcher[0]` bit `0x08` updates `Entity.isSprinting()` for the local player.
                    // DataWatcher flags do not rewrite the attribute map.
                    self.physics.sprinting = sprinting;
                } else if let Some(ent) = self.entities.get_mut(entity_id) {
                    ent.burning = burning;
                    ent.sneaking = sneaking;
                    ent.sprinting = sprinting;
                    ent.using_item = using;
                    ent.invisible = invisible;
                }
            } else if entity_id == self.self_entity_id {
                match (entry.index, &entry.value) {
                    (1, EntityMetadataValue::Short(air)) => {
                        // Exact vanilla `EntityLivingBase.java:200-226`: allow air down to `-20`
                        // (drowning damage triggers at `-20` and spawns 8 WATER_BUBBLE particles).
                        let clamped = (*air as i32).clamp(-20, 300);
                        if clamped == -20 && self.air_ticks != -20 && self.eye_in_water {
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
                        self.air_ticks = clamped;
                    }
                    (17, EntityMetadataValue::Float(abs)) if abs.is_finite() => {
                        self.absorption_hearts = abs.max(0.0);
                    }
                    _ => {}
                }
            } else if entry.index == 16
                && let EntityMetadataValue::Byte(b) = entry.value
                && self
                    .entities
                    .get(entity_id)
                    .is_some_and(|e| matches!(e.kind, EntityKind::Mob(90)))
            {
                if (b & 1) != 0 {
                    self.saddled_pigs.insert(entity_id);
                } else {
                    self.saddled_pigs.remove(&entity_id);
                }
            } else if entry.index == 16
                && let EntityMetadataValue::Int(flags) = entry.value
                && self
                    .entities
                    .get(entity_id)
                    .is_some_and(|e| matches!(e.kind, EntityKind::Mob(100)))
                && self.riding.mounted_vehicle_id() == Some(entity_id)
            {
                self.riding.set_horse_saddled((flags & 0x04) != 0);
            }
            let val = match entry.value {
                EntityMetadataValue::Byte(v) => MetadataValue::Byte(v),
                EntityMetadataValue::Short(v) => MetadataValue::Short(v),
                EntityMetadataValue::Int(v) => MetadataValue::Int(v),
                EntityMetadataValue::Float(v) => MetadataValue::Float(v),
                EntityMetadataValue::String(v) => MetadataValue::String(v),
                EntityMetadataValue::ItemStack(v) => MetadataValue::ItemStack(v),
                EntityMetadataValue::BlockPos(v) => MetadataValue::BlockPos(v),
                EntityMetadataValue::Rotations(v) => MetadataValue::Rotations(v),
            };
            converted.push(MetadataEntry {
                index: entry.index,
                value: val,
            });
        }
        self.extended_entities.apply_metadata(entity_id, &converted);
        self.extended_entities.sync_to_entity_store(&mut self.entities);
    }

    /// Deduplicates `S20PacketEntityProperties` modifiers by UUID (last-write-wins, matching
    /// `NetHandlerPlayClient.handleEntityProperties` calling `removeModifier` before `applyModifier`)
    /// and discards non-finite amounts or operations outside vanilla `0..=2`.
    pub(crate) fn dedup_entity_attribute_modifiers(
        modifiers: &[valkyria_protocol::packets::EntityAttributeModifier],
    ) -> Vec<([u8; 16], f64, i8)> {
        let mut out: Vec<([u8; 16], f64, i8)> = Vec::with_capacity(modifiers.len());
        for m in modifiers {
            if !m.amount.is_finite() || !(0..=2).contains(&m.operation) {
                continue;
            }
            if let Some(existing) = out.iter_mut().find(|(u, _, _)| *u == m.uuid) {
                *existing = (m.uuid, m.amount, m.operation);
            } else {
                out.push((m.uuid, m.amount, m.operation));
            }
        }
        out
    }

    /// Exact vanilla 1.8.9 `ModifiableAttributeInstance.computeValue()` (`ModifiableAttributeInstance.java:138-156`).
    pub(crate) fn compute_vanilla_attribute_value(base: f64, dedup_mods: &[([u8; 16], f64, i8)]) -> f64 {
        let mut val = base;
        for &(_, amount, op) in dedup_mods {
            if op == 0 {
                val += amount;
            }
        }
        let mut val2 = val;
        for &(_, amount, op) in dedup_mods {
            if op == 1 {
                val2 += val * amount;
            }
        }
        for &(_, amount, op) in dedup_mods {
            if op == 2 {
                val2 *= 1.0 + amount;
            }
        }
        val2
    }

    pub(super) fn handle_update_entity_nbt_packet(&mut self, entity_id: i32, nbt: Option<NbtCompound>) {
        if let Some(compound) = nbt {
            let mut meta_entries: Vec<MetadataEntry> = Vec::new();
            if let Some(name) = compound.get_string("CustomName") {
                meta_entries.push(MetadataEntry {
                    index: 2,
                    value: MetadataValue::String(name.to_owned()),
                });
                if let Some(ent) = self.entities.get_mut(entity_id) {
                    ent.custom_name = if name.is_empty() { None } else { Some(name.to_owned()) };
                }
            }
            if let Some(vis) = compound.get_bool("CustomNameVisible") {
                meta_entries.push(MetadataEntry {
                    index: 3,
                    value: MetadataValue::Byte(if vis { 1 } else { 0 }),
                });
                if let Some(ent) = self.entities.get_mut(entity_id) {
                    ent.custom_name_visible = vis;
                }
            }
            if let Some(silent) = compound.get_bool("Silent") {
                meta_entries.push(MetadataEntry {
                    index: 4,
                    value: MetadataValue::Byte(if silent { 1 } else { 0 }),
                });
            }
            if let Some(no_ai) = compound.get_bool("NoAI") {
                meta_entries.push(MetadataEntry {
                    index: 15,
                    value: MetadataValue::Byte(if no_ai { 1 } else { 0 }),
                });
            }
            let hp = compound
                .get_float("HealF")
                .or_else(|| compound.get_float("Health"))
                .or_else(|| compound.get_short("Health").map(|v| v as f32));
            if let Some(hp) = hp
                && hp.is_finite()
            {
                meta_entries.push(MetadataEntry {
                    index: 6,
                    value: MetadataValue::Float(hp),
                });
                if entity_id == self.self_entity_id {
                    self.health = hp;
                }
            }
            if let Some(fire) = compound.get_short("Fire") {
                let burning = fire > 0;
                if entity_id == self.self_entity_id {
                    self.on_fire = burning;
                } else if let Some(ent) = self.entities.get_mut(entity_id) {
                    ent.burning = burning;
                }
            }
            if let Some(inv) = compound.get_bool("Invisible")
                && let Some(ent) = self.entities.get_mut(entity_id)
            {
                ent.invisible = inv;
            }
            if entity_id == self.self_entity_id
                && let Some(abs) = compound.get_float("AbsorptionAmount")
                && abs.is_finite()
            {
                self.absorption_hearts = abs.max(0.0);
            }
            if !meta_entries.is_empty() {
                self.extended_entities.apply_metadata(entity_id, &meta_entries);
                self.extended_entities.sync_to_entity_store(&mut self.entities);
            }
            self.entity_nbt.insert(entity_id, compound);
        }
    }

    pub(super) fn handle_entity_properties_packet(&mut self, entity_id: i32, properties: Vec<EntityProperty>) {
        for prop in properties {
            // Exact vanilla 1.8.9 `NetHandlerPlayClient.handleEntityProperties` +
            // `ModifiableAttributeInstance.computeValue` (`ModifiableAttributeInstance.java:78-91, 138-156`):
            // deduplicate modifiers by UUID (last-write-wins) and ignore invalid op / non-finite amounts.
            let dedup_mods = Self::dedup_entity_attribute_modifiers(&prop.modifiers);
            let val2 = Self::compute_vanilla_attribute_value(prop.base_value, &dedup_mods);
            match prop.key.as_str() {
                "generic.maxHealth" => {
                    if val2.is_finite() {
                        // Exact `SharedMonsterAttributes.maxHealth` range `[0.0, 1024.0]`
                        // (`SharedMonsterAttributes.java:17`).
                        let clamped = (val2 as f32).clamp(0.0, 1024.0);
                        if entity_id == self.self_entity_id {
                            self.max_health = clamped;
                        } else {
                            self.entity_max_health.insert(entity_id, clamped);
                        }
                    }
                }
                "generic.movementSpeed" if entity_id == self.self_entity_id => {
                    // Exact vanilla 1.8.9 `NetHandlerPlayClient.handleEntityProperties`:
                    // updates `SharedMonsterAttributes.movementSpeed` (base + custom UUID modifiers),
                    // never overwriting `capabilities.walkSpeed` (which is strictly S39 / FOV).
                    self.physics.set_movement_speed_attribute(prop.base_value, &dedup_mods);
                }
                "generic.attackDamage" if entity_id == self.self_entity_id => {
                    if val2.is_finite() {
                        self.self_attack_damage_attr = Some((val2 as f32).clamp(0.0, 2048.0));
                    }
                }
                "horse.jumpStrength" => {
                    if val2.is_finite() {
                        // Exact `EntityHorse.horseJumpStrength` range `[0.0, 2.0]` (`EntityHorse.java:81`).
                        self.entity_horse_jump_strength.insert(entity_id, val2.clamp(0.0, 2.0));
                    }
                }
                _ => {}
            }
        }
    }
}
