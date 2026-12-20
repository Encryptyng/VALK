//! Client-side entity store with exact Minecraft 1.8.9 server packet handlers.
//!
//! Matches `NetHandlerPlayClient.java` (`S0C`, `S0E`, `S0F`, `S11`, `S12`, `S13`, `S14`-`S17`, `S18`, `S19`).

use crate::FastIntMap;
use crate::entity::{
    EntityKind, TrackedEntity, VANILLA_INTERP_STEPS, VELOCITY_SCALE, angle_byte_to_deg,
    fixed_to_world, hanging_center_pos, painting_motive_pixels,
};
use crate::living_state::ExtendedEntityMap;

/// Vanilla 1.8.9 teleport horizontal jitter threshold (`0.03125` = `1/32` block).
const TELEPORT_XZ_THRESHOLD: f64 = 0.03125;

/// Vanilla 1.8.9 teleport vertical jitter threshold (`0.015625` = `1/64` block).
const TELEPORT_Y_THRESHOLD: f64 = 0.015625;

/// Client-side registry of tracked entities indexed by server entity ID.
///
/// Backed by a contiguous dense `Vec<TrackedEntity>` plus a compact `id -> idx` lookup map
/// (`8 bytes/entry`) so per-frame entity/shadow/nametag scans stream linearly through cache
/// with zero sparse hash-bucket overhead, while preserving O(1) lookup, spawn, and swap-remove.
#[derive(Debug, Default, Clone)]
pub struct EntityStore {
    dense: Vec<TrackedEntity>,
    dense_ids: Vec<i32>,
    id_to_idx: FastIntMap<i32, u32>,
    /// Monotonic version bumped on every spawn, despawn, clear, or general mutable borrow
    /// (unchanged by pure movement/look/velocity updates) so nametag caches can skip heap
    /// `String` comparisons across hundreds of hub holograms on steady frames.
    nametag_version: u64,
    /// Monotonic version bumped whenever any entity spawns, despawns, moves, changes velocity,
    /// or changes hitbox dimensions so static entity shadow caches can hit in O(1).
    pos_version: u64,
    /// Monotonic per-entity mutation generation stamped onto `TrackedEntity::meta_gen` on
    /// spawn or mutable borrow so unrelated entities never invalidate each other's GPU caches.
    next_entity_gen: u32,
    /// O(1) count of tracked `EntityKind::Item` entities so dropped-item caches can skip
    /// scanning the entity store completely when all non-items are absent.
    item_count: usize,
    /// O(1) count of tracked boss mobs (`EnderDragon = 63` / `Wither = 64`) so per-frame HUD
    /// caching skips scanning 500+ hub entities when no boss bar is active.
    boss_count: usize,
    /// Monotonic counter bumped on every `tick_all()` call so GPU-animated dropped-item caches
    /// invalidate exactly once per 20 TPS tick when `age_ticks` advances.
    tick_version: u64,
}

impl EntityStore {
    /// Create an empty entity store.
    #[inline]
    pub fn new() -> Self {
        Self {
            dense: Vec::new(),
            dense_ids: Vec::new(),
            id_to_idx: FastIntMap::default(),
            nametag_version: 1,
            pos_version: 1,
            next_entity_gen: 1,
            item_count: 0,
            boss_count: 0,
            tick_version: 1,
        }
    }

    /// Number of currently tracked dropped `EntityKind::Item` entities (`O(1)`).
    #[inline]
    pub fn item_count(&self) -> usize {
        self.item_count
    }

    /// Number of currently tracked boss mobs (`EnderDragon = 63`, `Wither = 64`) (`O(1)`).
    #[inline]
    pub fn boss_count(&self) -> usize {
        self.boss_count
    }

    /// Number of currently tracked non-item entities (`O(1)`).
    #[inline]
    pub fn non_item_count(&self) -> usize {
        self.dense.len().saturating_sub(self.item_count)
    }

    /// Monotonic version bumped on every `tick_all()` call.
    #[inline]
    pub fn tick_version(&self) -> u64 {
        self.tick_version
    }

    /// Monotonic version bumped whenever entities are spawned, removed, cleared, or mutated
    /// via `get_mut`/`iter_mut` (pure movement/look/velocity packets leave it unchanged).
    #[inline]
    pub fn nametag_version(&self) -> u64 {
        self.nametag_version
    }

    /// Monotonic version bumped whenever any entity position, presence, or dimension changes.
    #[inline]
    pub fn pos_version(&self) -> u64 {
        self.pos_version
    }

    #[inline]
    fn bump_nametag_version(&mut self) {
        self.nametag_version = self.nametag_version.wrapping_add(1).max(1);
    }

    #[inline]
    fn bump_pos_version(&mut self) {
        self.pos_version = self.pos_version.wrapping_add(1).max(1);
    }

    #[inline]
    fn next_meta_gen(&mut self) -> u32 {
        self.next_entity_gen = self.next_entity_gen.wrapping_add(1).max(1);
        self.next_entity_gen
    }

    #[inline]
    fn get_mut_raw(&mut self, id: i32) -> Option<&mut TrackedEntity> {
        let &idx = self.id_to_idx.get(&id)?;
        self.dense.get_mut(idx as usize)
    }

    #[inline]
    fn insert_entity(&mut self, id: i32, mut entity: TrackedEntity) -> &mut TrackedEntity {
        self.bump_nametag_version();
        self.bump_pos_version();
        entity.meta_gen = self.next_meta_gen();
        let is_new_item = matches!(entity.kind, EntityKind::Item);
        let is_new_boss = matches!(entity.kind, EntityKind::Mob(63 | 64));
        if let Some(&idx) = self.id_to_idx.get(&id) {
            let slot = &mut self.dense[idx as usize];
            let was_item = matches!(slot.kind, EntityKind::Item);
            if was_item != is_new_item {
                if is_new_item {
                    self.item_count += 1;
                } else {
                    self.item_count = self.item_count.saturating_sub(1);
                }
            }
            let was_boss = matches!(slot.kind, EntityKind::Mob(63 | 64));
            if was_boss != is_new_boss {
                if is_new_boss {
                    self.boss_count += 1;
                } else {
                    self.boss_count = self.boss_count.saturating_sub(1);
                }
            }
            *slot = entity;
            slot
        } else {
            if is_new_item {
                self.item_count += 1;
            }
            if is_new_boss {
                self.boss_count += 1;
            }
            let idx = self.dense.len();
            self.dense.push(entity);
            self.dense_ids.push(id);
            self.id_to_idx.insert(id, idx as u32);
            &mut self.dense[idx]
        }
    }

    #[inline]
    fn remove_entity(&mut self, id: i32) {
        if let Some(idx) = self.id_to_idx.remove(&id) {
            self.bump_nametag_version();
            self.bump_pos_version();
            let idx = idx as usize;
            let last = self.dense.len() - 1;
            let removed = self.dense.swap_remove(idx);
            if matches!(removed.kind, EntityKind::Item) {
                self.item_count = self.item_count.saturating_sub(1);
            }
            if matches!(removed.kind, EntityKind::Mob(63 | 64)) {
                self.boss_count = self.boss_count.saturating_sub(1);
            }
            self.dense_ids.swap_remove(idx);
            if idx != last {
                let moved_id = self.dense_ids[idx];
                self.id_to_idx.insert(moved_id, idx as u32);
            }
        }
    }

    /// Number of currently tracked entities.
    #[inline]
    pub fn len(&self) -> usize {
        self.dense.len()
    }

    /// Returns `true` if no entities are currently tracked.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.dense.is_empty()
    }

    /// Look up a tracked entity by ID.
    #[inline]
    pub fn get(&self, id: i32) -> Option<&TrackedEntity> {
        let &idx = self.id_to_idx.get(&id)?;
        self.dense.get(idx as usize)
    }

    /// Look up a mutable tracked entity by ID.
    #[inline]
    pub fn get_mut(&mut self, id: i32) -> Option<&mut TrackedEntity> {
        let &idx = self.id_to_idx.get(&id)?;
        self.bump_nametag_version();
        self.bump_pos_version();
        let gen_id = self.next_meta_gen();
        let ent = self.dense.get_mut(idx as usize)?;
        ent.meta_gen = gen_id;
        Some(ent)
    }

    /// Iterate over all `(entity_id, &TrackedEntity)` pairs linearly over contiguous storage.
    #[inline]
    pub fn iter(&self) -> impl Iterator<Item = (&i32, &TrackedEntity)> {
        self.dense.iter().map(|e| (&e.id, e))
    }

    /// Contiguous dense entity slice for O(1) indexed spatial raycast lookups.
    #[inline]
    pub fn dense_slice(&self) -> &[TrackedEntity] {
        &self.dense
    }

    /// Iterate mutably over all `(entity_id, &mut TrackedEntity)` pairs linearly over contiguous storage.
    #[inline]
    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&i32, &mut TrackedEntity)> {
        self.bump_nametag_version();
        self.bump_pos_version();
        let gen_id = self.next_meta_gen();
        self.dense_ids.iter().zip(self.dense.iter_mut().map(move |e| {
            e.meta_gen = gen_id;
            e
        }))
    }

    /// Remove all entities (e.g. on world change or disconnect).
    #[inline]
    pub fn clear(&mut self) {
        self.dense.clear();
        self.dense_ids.clear();
        self.id_to_idx.clear();
        self.item_count = 0;
        self.boss_count = 0;
        self.bump_nametag_version();
        self.bump_pos_version();
    }

    /// Handle `S0CPacketSpawnPlayer` (0x0C).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_player(
        &mut self,
        id: i32,
        uuid: [u8; 16],
        name: String,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
        yaw_byte: i8,
        pitch_byte: i8,
    ) -> &mut TrackedEntity {
        let yaw = angle_byte_to_deg(yaw_byte);
        let pitch = angle_byte_to_deg(pitch_byte);
        let entity = TrackedEntity::new(
            id,
            EntityKind::Player { uuid, name },
            x_fixed,
            y_fixed,
            z_fixed,
            yaw,
            pitch,
            yaw,
        );
        self.insert_entity(id, entity)
    }

    /// Handle `S0FPacketSpawnMob` (0x0F).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_mob(
        &mut self,
        id: i32,
        mob_type: u8,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
        yaw_byte: i8,
        pitch_byte: i8,
        head_yaw_byte: i8,
        vx_i16: i16,
        vy_i16: i16,
        vz_i16: i16,
    ) -> &mut TrackedEntity {
        let yaw = angle_byte_to_deg(yaw_byte);
        let pitch = angle_byte_to_deg(pitch_byte);
        let head_yaw = angle_byte_to_deg(head_yaw_byte);
        // Exact vanilla 1.8.9 `EntityList.java:243` + `NetHandlerPlayClient.handleSpawnMob`:
        // `EntityArmorStand` is registered with EntityList mob ID 30 (AND S0E object ID 78).
        // Spigot/Paper hologram & NPC plugins commonly spawn ArmorStands via `S0F SpawnMob(30)`
        // so DataWatcher metadata (invisible, marker, custom_name, poses) arrives in the spawn packet.
        let kind = if mob_type == 30 {
            EntityKind::Object(78)
        } else {
            EntityKind::Mob(mob_type)
        };
        let mut entity = TrackedEntity::new(
            id,
            kind,
            x_fixed,
            y_fixed,
            z_fixed,
            yaw,
            pitch,
            head_yaw,
        );
        entity.vx = vx_i16 as f64 / VELOCITY_SCALE;
        entity.vy = vy_i16 as f64 / VELOCITY_SCALE;
        entity.vz = vz_i16 as f64 / VELOCITY_SCALE;
        self.insert_entity(id, entity)
    }

    /// Handle `S0EPacketSpawnObject` (0x0E).
    ///
    /// Matches `NetHandlerPlayClient.handleSpawnObject`: object type `2` maps to [`EntityKind::Item`].
    /// To also supply `S0EPacketSpawnObject.data` directly, use [`Self::spawn_object_with_data`].
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_object(
        &mut self,
        id: i32,
        object_type: u8,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
        yaw_byte: i8,
        pitch_byte: i8,
        vx_i16: i16,
        vy_i16: i16,
        vz_i16: i16,
    ) -> &mut TrackedEntity {
        self.spawn_object_with_data(
            id,
            object_type,
            x_fixed,
            y_fixed,
            z_fixed,
            yaw_byte,
            pitch_byte,
            0,
            vx_i16,
            vy_i16,
            vz_i16,
        )
    }

    /// Handle `S0EPacketSpawnObject` (0x0E) with its full `data` field, matching
    /// `NetHandlerPlayClient.handleSpawnObject` 1-to-1:
    /// - Preserves `object_data = data` for every object type (`10` minecart type, `60` arrow shooter ID,
    ///   `70` falling block `id | (meta << 12)`, `71` item frame facing `0..=3`, `73` potion damage,
    ///   `90` fish hook angler ID).
    /// - `2` (`EntityItem`) maps to [`EntityKind::Item`].
    /// - `63` (`EntityLargeFireball`), `64` (`EntitySmallFireball`), `66` (`EntityWitherSkull`)
    ///   interpret `(vx, vy, vz) / 8000.0` as normalized fireball acceleration (`* 0.1`), with initial
    ///   velocity `0.0` (matching `NetHandlerPlayClient.java:299-313` + `EntityFireball.java:57-60`).
    /// - `70` (`EntityFallingBlock`), `71` (`EntityItemFrame`), `77` (`EntityLeashKnot`) keep
    ///   initial velocity `0.0` (`func_149002_g(0)`).
    /// - `76` (`EntityFireworkRocket`) uses initial `vy = 0.05` (`EntityFireworkRocket.java:46`)
    ///   when spawned with zero velocity, or `vel / 8000.0` when non-zero.
    /// - All other objects (`1, 2, 10, 50, 51, 60, 61, 62, 65, 72, 73, 75, 78, 90`) call
    ///   `set_velocity(vx / 8000.0, vy / 8000.0, vz / 8000.0)` when velocity is non-zero.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_object_with_data(
        &mut self,
        id: i32,
        object_type: u8,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
        yaw_byte: i8,
        pitch_byte: i8,
        data: i32,
        vx_i16: i16,
        vy_i16: i16,
        vz_i16: i16,
    ) -> &mut TrackedEntity {
        let yaw = angle_byte_to_deg(yaw_byte);
        let pitch = angle_byte_to_deg(pitch_byte);
        let kind = if object_type == 2 {
            EntityKind::Item
        } else {
            EntityKind::Object(object_type)
        };
        let mut entity =
            TrackedEntity::new(id, kind, x_fixed, y_fixed, z_fixed, yaw, pitch, yaw);
        entity.object_data = data;

        // Exact `EntityHanging.updateBoundingBox()` (`Object(71)` ItemFrame) & `EntityLeashKnot` (`Object(77)`):
        // S0E sends raw integer BlockPos * 32; center hanging entities on the wall/fence post!
        match object_type {
            71 => {
                let bx = entity.x.floor() as i32;
                let by = entity.y.floor() as i32;
                let bz = entity.z.floor() as i32;
                let center = hanging_center_pos(bx, by, bz, 12, 12, (data & 3) as u8);
                entity.x = center[0];
                entity.y = center[1];
                entity.z = center[2];
                entity.prev_x = entity.x;
                entity.prev_y = entity.y;
                entity.prev_z = entity.z;
                entity.target_x = entity.x;
                entity.target_y = entity.y;
                entity.target_z = entity.z;
            }
            77 => {
                entity.x = entity.x.floor() + 0.5;
                entity.y = entity.y.floor() + 0.5;
                entity.z = entity.z.floor() + 0.5;
                entity.prev_x = entity.x;
                entity.prev_y = entity.y;
                entity.prev_z = entity.z;
                entity.target_x = entity.x;
                entity.target_y = entity.y;
                entity.target_z = entity.z;
            }
            _ => {}
        }

        let vx = vx_i16 as f64 / VELOCITY_SCALE;
        let vy = vy_i16 as f64 / VELOCITY_SCALE;
        let vz = vz_i16 as f64 / VELOCITY_SCALE;

        match object_type {
            // Fireballs / WitherSkull: S0E speed is acceleration direction, not initial velocity.
            63 | 64 | 66 => {
                entity.set_fireball_acceleration(vx, vy, vz);
            }
            // Exact `NetHandlerPlayClient.handleSpawnObject`: these types clear `data` to 0
            // before the `if (data > 0) setVelocity(...)` check (`data` carries block/facing/potion/angler).
            70 | 71 | 73 | 75 | 77 | 90 => {}
            // EntityFireworkRocket constructor sets motionY = 0.05 if no explicit velocity provided.
            76 => {
                if data > 0 {
                    entity.set_velocity(vx, vy, vz);
                } else {
                    entity.vy = 0.05;
                }
            }
            _ => {
                // Exact NetHandlerPlayClient.java:354: setVelocity is guarded by data > 0.
                if data > 0 {
                    entity.set_velocity(vx, vy, vz);
                }
            }
        }

        self.insert_entity(id, entity)
    }

    /// Handle `S11PacketSpawnExperienceOrb` (0x11).
    pub fn spawn_xp_orb(
        &mut self,
        id: i32,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
    ) -> &mut TrackedEntity {
        let entity = TrackedEntity::new(
            id,
            EntityKind::XpOrb,
            x_fixed,
            y_fixed,
            z_fixed,
            0.0,
            0.0,
            0.0,
        );
        self.insert_entity(id, entity)
    }

    /// Handle `S10PacketSpawnPainting` (0x10).
    ///
    /// Normalizes `direction` via `direction & 0x03` (`EnumFacing.getHorizontal`) and stores both
    /// `title` (motive) and `direction` (`0..=3`) on `EntityKind::Painting`, `painting_title`,
    /// `painting_direction`, and `object_data`.
    pub fn spawn_painting(
        &mut self,
        id: i32,
        title: String,
        x: i32,
        y: i32,
        z: i32,
        direction: u8,
    ) -> &mut TrackedEntity {
        let dir = direction & 0x03;
        let yaw = (dir as f32) * 90.0;
        let (w_px, h_px) = painting_motive_pixels(&title);
        let center = hanging_center_pos(x, y, z, w_px, h_px, dir);
        let mut entity = TrackedEntity::new(
            id,
            EntityKind::Painting {
                title,
                direction: dir,
            },
            x.wrapping_mul(32),
            y.wrapping_mul(32),
            z.wrapping_mul(32),
            yaw,
            0.0,
            yaw,
        );
        entity.x = center[0];
        entity.y = center[1];
        entity.z = center[2];
        entity.prev_x = center[0];
        entity.prev_y = center[1];
        entity.prev_z = center[2];
        entity.target_x = center[0];
        entity.target_y = center[1];
        entity.target_z = center[2];
        entity.object_data = i32::from(dir);
        self.insert_entity(id, entity)
    }

    /// Handle `S2CPacketSpawnGlobalEntity` (0x2C, type `1` = lightning bolt).
    pub fn spawn_lightning(
        &mut self,
        id: i32,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
    ) -> &mut TrackedEntity {
        let entity = TrackedEntity::new(
            id,
            EntityKind::Lightning,
            x_fixed,
            y_fixed,
            z_fixed,
            0.0,
            0.0,
            0.0,
        );
        self.insert_entity(id, entity)
    }

    /// Handle `S13PacketDestroyEntities` (0x13).
    pub fn destroy_entities(&mut self, ids: &[i32]) {
        for &id in ids {
            self.remove_entity(id);
        }
    }

    /// Handle `S14PacketEntity` (`0x14` idle / zero-delta movement heartbeat).
    ///
    /// Exact vanilla `NetHandlerPlayClient.handleEntityMovement`: refreshes the 3-tick
    /// client interpolation target to `server_pos_fixed / 32.0` with zero position delta,
    /// preserving yaw/pitch and existing `on_ground` state.
    pub fn apply_entity_idle(&mut self, id: i32) -> bool {
        let Some(on_ground) = self.get(id).map(|e| e.on_ground) else {
            return false;
        };
        self.apply_entity_idle_with_ground(id, on_ground)
    }

    /// Handle `S14PacketEntity` (`0x14` idle / zero-delta movement heartbeat) with its
    /// `on_ground` flag (`NetHandlerPlayClient.java:486-501`).
    pub fn apply_entity_idle_with_ground(&mut self, id: i32, on_ground: bool) -> bool {
        let Some(entity) = self.get_mut_raw(id) else {
            return false;
        };
        if entity.uses_vanilla_interp() {
            let tx = fixed_to_world(entity.server_pos_fixed[0]);
            let ty = fixed_to_world(entity.server_pos_fixed[1]);
            let tz = fixed_to_world(entity.server_pos_fixed[2]);
            let yaw = if entity.interp_steps > 0 {
                entity.target_yaw
            } else {
                entity.yaw
            };
            let pitch = if entity.interp_steps > 0 {
                entity.target_pitch
            } else {
                entity.pitch
            };
            entity.set_interp_target(tx, ty, tz, yaw, pitch, VANILLA_INTERP_STEPS);
        }
        entity.on_ground = on_ground;
        true
    }

    /// Handle `S15PacketEntityRelMove` (`S14PacketEntity` relative move).
    ///
    /// Accumulates signed `i8` fixed-point deltas directly into `server_pos_fixed` (`1/32` blocks)
    /// and schedules 3-tick vanilla client interpolation to `server_pos_fixed / 32.0`.
    pub fn apply_rel_move(
        &mut self,
        id: i32,
        dx_fixed: i8,
        dy_fixed: i8,
        dz_fixed: i8,
        on_ground: bool,
    ) -> bool {
        let Some(entity) = self.get_mut_raw(id) else {
            return false;
        };
        entity.server_pos_fixed[0] = entity.server_pos_fixed[0].wrapping_add(dx_fixed as i32);
        entity.server_pos_fixed[1] = entity.server_pos_fixed[1].wrapping_add(dy_fixed as i32);
        entity.server_pos_fixed[2] = entity.server_pos_fixed[2].wrapping_add(dz_fixed as i32);
        let tx = fixed_to_world(entity.server_pos_fixed[0]);
        let ty = fixed_to_world(entity.server_pos_fixed[1]);
        let tz = fixed_to_world(entity.server_pos_fixed[2]);
        // NetHandlerPlayClient.handleEntityMovement supplies the current
        // rotation to the dragon on an S15, including mid-turn. Leave other
        // entity interpolators' in-progress rotation targets intact.
        let keep_rotation_target = entity.interp_steps > 0 && entity.dragon.is_none();
        let yaw = if keep_rotation_target {
            entity.target_yaw
        } else {
            entity.yaw
        };
        let pitch = if keep_rotation_target {
            entity.target_pitch
        } else {
            entity.pitch
        };
        entity.set_interp_target(tx, ty, tz, yaw, pitch, VANILLA_INTERP_STEPS);
        entity.on_ground = on_ground;
        if dx_fixed != 0 || dy_fixed != 0 || dz_fixed != 0 {
            self.bump_pos_version();
        }
        true
    }

    /// Handle `S16PacketEntityLook` (`S14PacketEntity` rotation-only update).
    pub fn apply_look(
        &mut self,
        id: i32,
        yaw_byte: i8,
        pitch_byte: i8,
        on_ground: bool,
    ) -> bool {
        let Some(entity) = self.get_mut_raw(id) else {
            return false;
        };
        let yaw = angle_byte_to_deg(yaw_byte);
        let pitch = angle_byte_to_deg(pitch_byte);
        if entity.uses_vanilla_interp() {
            let tx = fixed_to_world(entity.server_pos_fixed[0]);
            let ty = fixed_to_world(entity.server_pos_fixed[1]);
            let tz = fixed_to_world(entity.server_pos_fixed[2]);
            entity.set_interp_target(tx, ty, tz, yaw, pitch, VANILLA_INTERP_STEPS);
        } else {
            // Do NOT pull velocity-integrated projectiles backwards to stale `server_pos_fixed` on S16 Look!
            entity.yaw = yaw;
            entity.pitch = pitch;
        }
        entity.on_ground = on_ground;
        true
    }

    /// Handle `S17PacketEntityLookMove` (`S14PacketEntity` combined relative move + look).
    #[allow(clippy::too_many_arguments)]
    pub fn apply_look_move(
        &mut self,
        id: i32,
        dx_fixed: i8,
        dy_fixed: i8,
        dz_fixed: i8,
        yaw_byte: i8,
        pitch_byte: i8,
        on_ground: bool,
    ) -> bool {
        let Some(entity) = self.get_mut_raw(id) else {
            return false;
        };
        entity.server_pos_fixed[0] = entity.server_pos_fixed[0].wrapping_add(dx_fixed as i32);
        entity.server_pos_fixed[1] = entity.server_pos_fixed[1].wrapping_add(dy_fixed as i32);
        entity.server_pos_fixed[2] = entity.server_pos_fixed[2].wrapping_add(dz_fixed as i32);
        let tx = fixed_to_world(entity.server_pos_fixed[0]);
        let ty = fixed_to_world(entity.server_pos_fixed[1]);
        let tz = fixed_to_world(entity.server_pos_fixed[2]);
        let yaw = angle_byte_to_deg(yaw_byte);
        let pitch = angle_byte_to_deg(pitch_byte);
        entity.set_interp_target(tx, ty, tz, yaw, pitch, VANILLA_INTERP_STEPS);
        entity.on_ground = on_ground;
        if dx_fixed != 0 || dy_fixed != 0 || dz_fixed != 0 {
            self.bump_pos_version();
        }
        true
    }

    /// Handle `S18PacketEntityTeleport` (0x18).
    ///
    /// Matches `NetHandlerPlayClient.handleEntityTeleport` verbatim, including the vanilla
    /// sub-pixel jitter threshold (`|dx| < 0.03125 && |dy| < 0.015625 && |dz| < 0.03125`).
    #[allow(clippy::too_many_arguments)]
    pub fn apply_teleport(
        &mut self,
        id: i32,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
        yaw_byte: i8,
        pitch_byte: i8,
        on_ground: bool,
    ) -> bool {
        let Some(entity) = self.get_mut_raw(id) else {
            return false;
        };
        entity.server_pos_fixed = [x_fixed, y_fixed, z_fixed];
        let tx = fixed_to_world(x_fixed);
        let ty = fixed_to_world(y_fixed);
        let tz = fixed_to_world(z_fixed);
        let yaw = angle_byte_to_deg(yaw_byte);
        let pitch = angle_byte_to_deg(pitch_byte);

        let keep_current_pos = (entity.x - tx).abs() < TELEPORT_XZ_THRESHOLD
            && (entity.y - ty).abs() < TELEPORT_Y_THRESHOLD
            && (entity.z - tz).abs() < TELEPORT_XZ_THRESHOLD;

        if keep_current_pos {
            let (cx, cy, cz) = (entity.x, entity.y, entity.z);
            entity.set_interp_target_ex(cx, cy, cz, yaw, pitch, VANILLA_INTERP_STEPS, true);
            entity.on_ground = on_ground;
        } else {
            entity.set_interp_target_ex(tx, ty, tz, yaw, pitch, VANILLA_INTERP_STEPS, true);
            entity.on_ground = on_ground;
            self.bump_pos_version();
        }
        true
    }

    /// Handle `S19PacketEntityHeadLook` (0x19) — exact vanilla `NetHandlerPlayClient.handleEntityHeadLook`
    /// (`NetHandlerPlayClient.java:504-511`) assigns `head_yaw` directly (sub-tick smoothing comes from
    /// `prev_head_yaw -> head_yaw`).
    pub fn apply_head_look(&mut self, id: i32, head_yaw_byte: i8) -> bool {
        let Some(entity) = self.get_mut_raw(id) else {
            return false;
        };
        let deg = angle_byte_to_deg(head_yaw_byte);
        if deg.is_finite() {
            entity.head_yaw = deg;
            entity.target_head_yaw = deg;
            entity.head_yaw_interp_steps = 0;
        }
        true
    }

    /// Handle `S12PacketEntityVelocity` (0x12) with exact `/ 8000.0` conversion and
    /// vanilla `Entity.setVelocity` rotation/clientMotion updates.
    pub fn apply_velocity(&mut self, id: i32, vx_i16: i16, vy_i16: i16, vz_i16: i16) -> bool {
        let Some(entity) = self.get_mut_raw(id) else {
            return false;
        };
        entity.set_velocity(
            vx_i16 as f64 / VELOCITY_SCALE,
            vy_i16 as f64 / VELOCITY_SCALE,
            vz_i16 as f64 / VELOCITY_SCALE,
        );
        true
    }

    /// Update an entity's hitbox `(width, height)` directly (e.g., after `DataWatcher` baby/slime/variant updates).
    pub fn sync_dimensions(&mut self, id: i32, width: f32, height: f32) -> bool {
        let Some(entity) = self.get_mut(id) else {
            return false;
        };
        entity.set_size(width, height);
        true
    }

    /// Synchronize hitbox `(width, height)` of all tracked entities from decoded `DataWatcher` state
    /// (baby `0.5x`, Slime/MagmaCube `0.51000005 * size`, Wither Skeleton, Elder Guardian, ArmorStand).
    pub fn sync_extended_dimensions(&mut self, extended: &ExtendedEntityMap) {
        let mut any_changed = false;
        for entity in &mut self.dense {
            if let Some((w, h)) = extended.effective_dimensions(entity.id)
                && (entity.width != w || entity.height != h)
            {
                entity.set_size(w, h);
                any_changed = true;
            }
        }
        if any_changed {
            self.bump_nametag_version();
            self.bump_pos_version();
        }
    }

    /// Advance all tracked entities by one 20 Hz client tick and remove expired client-side
    /// weather effects (`EntityLightningBolt.setDead()`).
    pub fn tick_all(&mut self) {
        self.tick_version = self.tick_version.wrapping_add(1).max(1);
        let mut i = 0;
        let mut removed_any = false;
        let mut moved_any = false;
        while i < self.dense.len() {
            let e = &mut self.dense[i];
            let was_moving = e.x != e.prev_x || e.y != e.prev_y || e.z != e.prev_z;
            e.tick();
            // Turning in place and the delayed tail motion also invalidate
            // GameSession's cached pick, even if the parent is stationary.
            if was_moving || e.x != e.prev_x || e.y != e.prev_y || e.z != e.prev_z
                || e.dragon.as_ref().is_some_and(|dragon| dragon.changed)
            {
                moved_any = true;
            }
            if e.is_expired_lightning() {
                let id = self.dense_ids[i];
                self.id_to_idx.remove(&id);
                let last = self.dense.len() - 1;
                self.dense.swap_remove(i);
                self.dense_ids.swap_remove(i);
                if i != last {
                    let moved_id = self.dense_ids[i];
                    self.id_to_idx.insert(moved_id, i as u32);
                }
                removed_any = true;
            } else {
                i += 1;
            }
        }
        if removed_any {
            self.bump_nametag_version();
            self.bump_pos_version();
        } else if moved_any {
            self.bump_pos_version();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::EntityKind;

    #[test]
    fn fixed_point_1_32_accumulation_has_zero_drift() {
        let mut store = EntityStore::new();
        // Spawn at (10.0, 64.0, -20.0) in 1/32 fixed-point units.
        store.spawn_player(7, [7u8; 16], "Target".into(), 320, 2048, -640, 0, 0);

        // Apply 100 relative moves of (+3, -1, +5) fixed-point units while ticking only once per move
        // (mid-interpolation!), ensuring server_pos_fixed accumulates without drift.
        for _ in 0..100 {
            assert!(store.apply_rel_move(7, 3, -1, 5, true));
            store.tick_all();
        }
        // Finish the remaining 2 interpolation ticks after the last packet.
        store.tick_all();
        store.tick_all();

        let e = store.get(7).unwrap();
        assert_eq!(e.server_pos_fixed, [320 + 300, 2048 - 100, -640 + 500]);
        assert!((e.x - (620.0 / 32.0)).abs() < 1e-12);
        assert!((e.y - (1948.0 / 32.0)).abs() < 1e-12);
        assert!((e.z - (-140.0 / 32.0)).abs() < 1e-12);
        assert_eq!(e.interp_steps, 0);
        assert!(e.on_ground);
    }

    #[test]
    fn velocity_divides_by_exact_8000() {
        let mut store = EntityStore::new();
        store.spawn_mob(10, 54, 0, 0, 0, 0, 0, 0, 4000, -2000, 8000);
        {
            let e = store.get(10).unwrap();
            assert_eq!(e.vx, 0.5);
            assert_eq!(e.vy, -0.25);
            assert_eq!(e.vz, 1.0);
        }

        // Standard 1.8.9 vertical knockback packet: vy = 3200 -> 0.4 blocks/tick, max = 31200 -> 3.9
        assert!(store.apply_velocity(10, -8000, 3200, 31200));
        let e = store.get(10).unwrap();
        assert_eq!(e.vx, -1.0);
        assert_eq!(e.vy, 3200.0 / 8000.0);
        assert_eq!(e.vz, 31200.0 / 8000.0);
    }

    #[test]
    fn teleport_jitter_threshold_and_head_look_and_destroy() {
        let mut store = EntityStore::new();
        store.spawn_player(42, [0u8; 16], "Bot".into(), 320, 640, 0, 0, 0);

        // Teleport to the exact same fixed-point coord (delta < 0.03125 / 0.015625) updates rotation & keeps pos.
        assert!(store.apply_teleport(42, 320, 640, 0, 64, -32, true));
        assert!(store.apply_head_look(42, -64));
        for _ in 0..3 {
            store.tick_all();
        }
        let e = store.get(42).unwrap();
        assert_eq!((e.x, e.y, e.z), (10.0, 20.0, 0.0));
        assert!((e.yaw - 90.0).abs() < 1e-5);
        assert!((e.pitch - -45.0).abs() < 1e-5);
        assert!((e.head_yaw - -90.0).abs() < 1e-5);

        // Large teleport interpolates over 3 ticks to the new target.
        assert!(store.apply_teleport(42, 640, 640, -320, 0, 0, false));
        assert_eq!(store.get(42).unwrap().interp_steps, 3);
        store.tick_all();
        assert!((store.get(42).unwrap().x - (10.0 + 10.0 / 3.0)).abs() < 1e-12);
        store.tick_all();
        store.tick_all();
        let e = store.get(42).unwrap();
        assert!((e.x - 20.0).abs() < 1e-12);
        assert!((e.z - -10.0).abs() < 1e-12);

        // Object type 2 spawns as Item; destroy removes multiple entities.
        store.spawn_object(99, 2, 0, 0, 0, 0, 0, 0, 0, 0);
        assert_eq!(store.get(99).unwrap().kind, EntityKind::Item);
        store.destroy_entities(&[42, 99]);
        assert!(store.is_empty());
    }

    #[test]
    fn sync_extended_dimensions_updates_baby_slime_and_variants() {
        use crate::living_state::{MetadataEntry, MetadataValue, mob_id};

        let mut store = EntityStore::new();
        let mut ext = ExtendedEntityMap::new();

        store.spawn_mob(1, mob_id::ZOMBIE, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        ext.register_entity(1, EntityKind::Mob(mob_id::ZOMBIE));
        ext.apply_metadata(1, &[MetadataEntry::new(12, MetadataValue::Byte(1))]);

        store.spawn_mob(2, mob_id::SLIME, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        ext.register_entity(2, EntityKind::Mob(mob_id::SLIME));
        ext.apply_metadata(2, &[MetadataEntry::new(16, MetadataValue::Byte(4))]);

        store.spawn_mob(3, mob_id::GUARDIAN, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        ext.register_entity(3, EntityKind::Mob(mob_id::GUARDIAN));
        ext.apply_metadata(3, &[MetadataEntry::new(16, MetadataValue::Int(0x04))]);

        store.sync_extended_dimensions(&ext);

        let z = store.get(1).unwrap();
        assert_eq!((z.width, z.height), (0.3, 0.975));

        let s = store.get(2).unwrap();
        assert!((s.width - 0.51000005 * 4.0).abs() < 1e-6);
        assert!((s.height - 0.51000005 * 4.0).abs() < 1e-6);

        let g = store.get(3).unwrap();
        assert_eq!((g.width, g.height), (1.9975, 1.9975));
    }

    #[test]
    fn spawn_painting_xp_orb_and_lightning() {
        let mut store = EntityStore::new();

        let p = store.spawn_painting(10, "Kebab".into(), 5, 65, -3, 2);
        assert_eq!(
            p.kind,
            EntityKind::Painting {
                title: "Kebab".into(),
                direction: 2,
            }
        );
        assert_eq!(p.painting_title.as_deref(), Some("Kebab"));
        assert_eq!(p.painting_title(), Some("Kebab"));
        assert_eq!(p.painting_direction, 2);
        assert_eq!(p.painting_direction(), 2);
        assert_eq!(p.painting_motive_and_direction(), Some(("Kebab", 2)));
        // Exact EntityHanging.updateBoundingBox(): 16x16 facing North (dir=2, fz=-1)
        assert!((p.x - 5.5).abs() < 1e-12);
        assert!((p.y - 65.5).abs() < 1e-12);
        assert!((p.z - (-3.0 + 0.5 + 0.46875)).abs() < 1e-12);
        let p_bb = p.bounding_box();
        assert!((p_bb.max_x - p_bb.min_x - 1.0).abs() < 1e-12);
        assert!((p_bb.max_y - p_bb.min_y - 1.0).abs() < 1e-12);
        assert!((p_bb.max_z - p_bb.min_z - 0.0625).abs() < 1e-12);
        assert_eq!(p.yaw, 180.0);
        assert_eq!(p.object_data, 2);
        assert!(p.can_be_collided_with());

        // Direction is masked to vanilla horizontal index 0..=3 (EnumFacing.getHorizontal)
        let p2 = store.spawn_painting(13, "Wither".into(), 1, 70, 2, 7);
        assert_eq!(p2.painting_title(), Some("Wither"));
        assert_eq!(p2.painting_direction(), 3);
        assert_eq!(p2.painting_motive_and_direction(), Some(("Wither", 3)));
        // Wither is 32x32 facing East (dir=3, fx=+1): thin along X (0.0625), 2x2 along Y/Z
        let p2_bb = p2.bounding_box();
        assert!((p2_bb.max_x - p2_bb.min_x - 0.0625).abs() < 1e-12);
        assert!((p2_bb.max_y - p2_bb.min_y - 2.0).abs() < 1e-12);
        assert!((p2_bb.max_z - p2_bb.min_z - 2.0).abs() < 1e-12);
        assert_eq!(p2.yaw, 270.0);
        assert_eq!(p2.object_data, 3);

        let orb = store.spawn_xp_orb(11, 320, 640, -160);
        assert_eq!(orb.kind, EntityKind::XpOrb);
        assert_eq!((orb.x, orb.y, orb.z), (10.0, 20.0, -5.0));
        assert!(!orb.can_be_collided_with());

        let bolt = store.spawn_lightning(12, 32, 2048, 64);
        assert_eq!(bolt.kind, EntityKind::Lightning);
        assert_eq!((bolt.x, bolt.y, bolt.z), (1.0, 64.0, 2.0));
        assert_eq!((bolt.width, bolt.height), (0.0, 0.0));
        assert!(!bolt.can_be_collided_with());

        store.tick_all();
        assert_eq!(store.get(10).unwrap().age_ticks, 1);
        assert_eq!(store.get(11).unwrap().age_ticks, 1);
        assert_eq!(store.get(12).unwrap().age_ticks, 1);

        // Vanilla EntityLightningBolt expires automatically after its 1..3 short flashes (never loops forever!).
        for _ in 0..40 {
            store.tick_all();
        }
        assert!(
            store.get(12).is_none(),
            "Lightning bolt must expire and be removed after vanilla flash cycle"
        );
        assert!(store.get(10).is_some(), "Non-lightning painting must remain alive");
    }

    #[test]
    fn ender_eye_72_and_s0e_object_data_and_velocity_lifecycle() {
        let mut store = EntityStore::new();

        // 1. EntityEnderEye (72): 0.25x0.25, receives S0E/S12 velocity, moves every tick, smooth rel-move & teleport
        let eye = store.spawn_object_with_data(100, 72, 0, 2048, 0, 0, 0, 1, 2000, 800, -2000);
        assert_eq!(eye.kind, EntityKind::Object(72));
        assert_eq!((eye.width, eye.height), (0.25, 0.25));
        assert_eq!(eye.object_data, 1);
        assert!((eye.vx - 0.25).abs() < 1e-12);
        assert!((eye.vy - 0.1).abs() < 1e-12);
        assert!((eye.vz - -0.25).abs() < 1e-12);

        // Client ticks integrate velocity without freezing
        store.tick_all();
        store.tick_all();
        let eye = store.get(100).unwrap();
        assert!((eye.x - 0.5).abs() < 1e-12);
        assert!((eye.y - 64.2).abs() < 1e-12);
        assert!((eye.z - -0.5).abs() < 1e-12);

        // Exact vanilla Entity.setPositionAndRotation2: non-living projectiles like EntityEnderEye(72)
        // snap immediately on S15/S18 so client velocity integration (`pos += v`) keeps running smoothly every tick!
        assert!(store.apply_velocity(100, 4000, 0, 0));
        assert!(store.apply_rel_move(100, 32, 0, 0, false));
        assert!((store.get(100).unwrap().x - 1.0).abs() < 1e-12);
        store.tick_all();
        assert!((store.get(100).unwrap().x - 1.5).abs() < 1e-12);

        // S18 EntityTeleport snaps immediately to new server coordinate (and resumes velocity on subsequent ticks)
        assert!(store.apply_teleport(100, 320, 2112, -320, 0, 0, false));
        let eye = store.get(100).unwrap();
        assert!((eye.x - 10.0).abs() < 1e-12);
        assert!((eye.y - 66.0).abs() < 1e-12);
        assert!((eye.z - -10.0).abs() < 1e-12);

        // 2. FallingBlock (70): preserves block_id | (meta << 12), initial velocity 0
        let red_sand_data = 12 | (1 << 12);
        let fb = store.spawn_object_with_data(101, 70, 0, 320, 0, 0, 0, red_sand_data, 1000, 0, 0);
        assert_eq!(fb.falling_block_id_and_meta(), Some((12, 1)));
        assert_eq!((fb.vx, fb.vy, fb.vz), (0.0, 0.0, 0.0));

        // 3. ItemFrame (71): preserves facing 0..=3, initial velocity 0
        let frame = store.spawn_object_with_data(102, 71, 0, 320, 0, 0, 0, 3, 500, 500, 500);
        assert_eq!(frame.item_frame_facing(), Some(3));
        assert_eq!((frame.vx, frame.vy, frame.vz), (0.0, 0.0, 0.0));

        // 4. ThrownPotion (73): preserves potion damage bitfield; exact NetHandlerPlayClient.java:318 calls func_149002_g(0)
        // so S0E velocity is skipped (server follows with S12 EntityVelocity).
        let pot = store.spawn_object_with_data(103, 73, 0, 320, 0, 0, 0, 16421, 4000, 1000, 0);
        assert_eq!(pot.potion_damage(), Some(16421));
        assert_eq!((pot.vx, pot.vy, pot.vz), (0.0, 0.0, 0.0));

        // 5. FishHook (90): preserves angler/owner entity ID; exact NetHandlerPlayClient.java:276 calls func_149002_g(0)
        // so S0E velocity is skipped (server follows with S12 EntityVelocity).
        let hook = store.spawn_object_with_data(104, 90, 0, 320, 0, 0, 0, 77, 4000, 2000, 0);
        assert_eq!(hook.fish_hook_owner_id(), Some(77));
        assert_eq!((hook.vx, hook.vy, hook.vz), (0.0, 0.0, 0.0));

        // 6. LargeFireball (63): S0E speed becomes normalized * 0.1 acceleration, initial velocity 0
        let fireball = store.spawn_object_with_data(105, 63, 0, 320, 0, 0, 0, 42, 8000, 0, 0);
        assert_eq!((fireball.vx, fireball.vy, fireball.vz), (0.0, 0.0, 0.0));
        assert!((fireball.accel_x - 0.1).abs() < 1e-12);
        assert_eq!(fireball.object_data, 42);
        // Ticking fireball accelerates and moves even from initial 0 velocity
        store.tick_all();
        assert!((store.get(105).unwrap().vx - 0.095).abs() < 1e-12);
        store.tick_all();
        assert!((store.get(105).unwrap().x - 0.095).abs() < 1e-12);

        // 7. FireworkRocket (76): default motionY = 0.05 when spawned with 0 velocity
        let fw = store.spawn_object_with_data(106, 76, 0, 320, 0, 0, 0, 0, 0, 0, 0);
        assert!((fw.vy - 0.05).abs() < 1e-12);
    }

    #[test]
    fn head_yaw_and_pitch_interpolate_smoothly_without_snapping_or_zeroing() {
        let mut store = EntityStore::new();
        // Spawn a zombie facing 0 deg yaw/pitch/head_yaw
        store.spawn_mob(200, 54, 0, 2048, 0, 0, 0, 0, 0, 0, 0);

        // S16 EntityLook sets yaw = +90 deg (64), pitch = -45 deg (-32),
        // followed IMMEDIATELY in the same tick by S15 EntityRelMove (which has no rotation bytes)
        // and S19 EntityHeadLook (-90 deg -> -64).
        assert!(store.apply_look(200, 64, -32, true));
        assert!(store.apply_rel_move(200, 8, 0, 0, true));
        assert!(store.apply_head_look(200, -64));

        // Exact vanilla `NetHandlerPlayClient.handleEntityHeadLook` (`EntityLivingBase.setRotationYawHead`):
        // S19 updates `head_yaw` immediately (while `prev_head_yaw` stays 0.0 for smooth partial-tick lerp),
        // and S15 `apply_rel_move` preserves S16's pending `target_pitch` (`-45 deg`) for 3-tick interp!
        let e0 = store.get(200).unwrap();
        assert!((e0.head_yaw - -90.0).abs() < 1e-4);
        assert_eq!(e0.head_yaw_interp_steps, 0);
        assert!((e0.interpolated_head_yaw(0.5) - -45.0).abs() < 1e-4);
        assert!((e0.target_pitch - -45.0).abs() < 1e-5);

        // Tick 1: moves 1/3 toward target pitch (-15 deg) & yaw (+30 deg); moving EntityBodyHelper
        // aligns render_yaw_offset = +30 deg and clamps head_yaw (-90 deg) to +30 - 75 = -45 deg!
        store.tick_all();
        let e1 = store.get(200).unwrap();
        assert!((e1.pitch - -15.0).abs() < 1e-4, "pitch after tick 1: {}", e1.pitch);
        assert!((e1.interpolated_pitch(0.5) - -7.5).abs() < 1e-4);
        assert!((e1.head_yaw - -45.0).abs() < 1e-4, "head_yaw after tick 1: {}", e1.head_yaw);

        // Ticks 2 & 3 finish smoothly at exact target pitch (-45 deg), yaw (+90 deg), and head_yaw (+15 deg = 90 - 75).
        store.tick_all();
        store.tick_all();
        let e3 = store.get(200).unwrap();
        assert!((e3.pitch - -45.0).abs() < 1e-4, "final pitch: {}", e3.pitch);
        assert!((e3.head_yaw - 15.0).abs() < 1e-4, "final head_yaw: {}", e3.head_yaw);
        assert_eq!(e3.head_yaw_interp_steps, 0);
    }

    #[test]
    fn entity_idle_s14_refreshes_interp_target_without_moving() {
        let mut store = EntityStore::new();
        store.spawn_mob(300, 90, 320, 2048, -640, 32, -16, 32, 0, 0, 0);
        assert!(!store.apply_entity_idle(999));
        assert!(store.apply_entity_idle(300));
        let e = store.get(300).unwrap();
        assert_eq!(e.interp_steps, 3);
        assert_eq!(e.server_pos_fixed, [320, 2048, -640]);
        for _ in 0..3 {
            store.tick_all();
        }
        let e_after = store.get(300).unwrap();
        assert!((e_after.x - 10.0).abs() < 1e-12);
        assert!((e_after.y - 64.0).abs() < 1e-12);
        assert!((e_after.z - -20.0).abs() < 1e-12);
        assert_eq!(e_after.interp_steps, 0);
        assert!(!e_after.on_ground);

        // apply_entity_idle_with_ground updates on_ground and refreshes 3-tick interp
        assert!(!store.apply_entity_idle_with_ground(999, true));
        assert!(store.apply_entity_idle_with_ground(300, true));
        let e_grounded = store.get(300).unwrap();
        assert!(e_grounded.on_ground);
        assert_eq!(e_grounded.interp_steps, 3);
        // Legacy apply_entity_idle preserves existing on_ground
        assert!(store.apply_entity_idle(300));
        assert!(store.get(300).unwrap().on_ground);
    }

    #[test]
    fn s0f_spawn_mob_30_normalizes_to_armor_stand_with_marker_and_poses() {
        let mut store = EntityStore::new();
        let ent = store.spawn_mob(777, 30, 320, 2048, -160, 0, 0, 0, 0, 0, 0);
        assert_eq!(ent.kind, EntityKind::Object(78));
        assert!((ent.width - 0.5).abs() < 1e-6);
        assert!((ent.height - 1.975).abs() < 1e-6);

        let mut ext = crate::living_state::ExtendedEntityMap::new();
        ext.register_entity(777, ent.kind.clone());
        // Apply invisible (DW 0 = 0x20), custom name (DW 2), custom_name_visible (DW 3 = 1),
        // and ArmorStand DW 10 = 0x11 (is_small | is_marker).
        let dw_entries = [
            crate::living_state::MetadataEntry {
                index: 0,
                value: crate::living_state::MetadataValue::Byte(0x20),
            },
            crate::living_state::MetadataEntry {
                index: 2,
                value: crate::living_state::MetadataValue::String("§bBlocksMC NPC".to_owned()),
            },
            crate::living_state::MetadataEntry {
                index: 3,
                value: crate::living_state::MetadataValue::Byte(1),
            },
            crate::living_state::MetadataEntry {
                index: 10,
                value: crate::living_state::MetadataValue::Byte(0x11),
            },
        ];
        ext.apply_metadata(777, &dw_entries);
        let state = ext.state(777).expect("armor stand extended state");
        let stand = state.armor_stand().expect("armor stand metadata");
        assert!(stand.is_small);
        assert!(stand.is_marker);
        assert_eq!(state.effective_dimensions(), Some((0.0, 0.0)));
        assert_eq!(state.custom_name(), Some("§bBlocksMC NPC"));
        assert!(state.always_show_name_tag);
    }

    #[test]
    fn fuzz_dense_entity_store_and_dropped_item_fast_oracle() {
        use std::collections::{BTreeMap, BTreeSet};
        use crate::living_state::{MetadataEntry, MetadataValue};
        use valkyria_nbt::{ItemStack, NbtCompound, NbtTag};

        let mut store = EntityStore::new();
        let mut ext = ExtendedEntityMap::new();
        let mut oracle_alive: BTreeMap<i32, EntityKind> = BTreeMap::new();
        let mut rng: u64 = 0x517C_C1B7_2722_0A95;
        let mut next_u64 = || -> u64 {
            rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            rng
        };

        let mob_pool: [u8; 10] = [30, 50, 51, 52, 54, 55, 68, 90, 91, 120];
        let obj_pool: [u8; 7] = [2, 60, 63, 70, 71, 78, 90];

        let mut ops_spawn = 0usize;
        let mut ops_destroy = 0usize;
        let mut ops_meta = 0usize;
        let mut ops_tick = 0usize;

        for step in 0..15_000usize {
            let op = (next_u64() >> 32) % 100;
            let id = ((next_u64() >> 32) % 192) as i32;

            match op {
                0..=27 => {
                    // Spawn (including deliberate overwrites of existing entity IDs!)
                    ops_spawn += 1;
                    let kind_pick = (next_u64() >> 32) % 6;
                    let fx = (((next_u64() >> 32) % 2000) as i32) - 1000;
                    let fy = (((next_u64() >> 32) % 2000) as i32) + 1024;
                    let fz = (((next_u64() >> 32) % 2000) as i32) - 1000;
                    let kind = match kind_pick {
                        0 => {
                            let e = store.spawn_player(id, [id as u8; 16], format!("P{id}"), fx, fy, fz, 10, -5);
                            e.kind.clone()
                        }
                        1 => {
                            let m = mob_pool[((next_u64() >> 32) as usize) % mob_pool.len()];
                            let e = store.spawn_mob(id, m, fx, fy, fz, 0, 0, 0, 100, 0, -100);
                            e.kind.clone()
                        }
                        2 | 3 => {
                            let o = if kind_pick == 2 {
                                2
                            } else {
                                obj_pool[((next_u64() >> 32) as usize) % obj_pool.len()]
                            };
                            let data = ((next_u64() >> 32) % 4) as i32;
                            let e = store.spawn_object_with_data(id, o, fx, fy, fz, 0, 0, data, 50, 100, -50);
                            e.kind.clone()
                        }
                        4 => {
                            let e = store.spawn_xp_orb(id, fx, fy, fz);
                            e.kind.clone()
                        }
                        _ => {
                            let e = store.spawn_lightning(id, fx, fy, fz);
                            e.kind.clone()
                        }
                    };
                    ext.register_entity(id, kind.clone());
                    oracle_alive.insert(id, kind);
                }
                28..=49 => {
                    // Movement / look / velocity / idle packets
                    match (next_u64() >> 32) % 6 {
                        0 => { store.apply_rel_move(id, 4, -2, 3, true); }
                        1 => { store.apply_look(id, 32, -16, false); }
                        2 => { store.apply_look_move(id, -3, 1, 2, -64, 16, true); }
                        3 => { store.apply_teleport(id, id * 32, 2048, -id * 16, 16, 8, true); }
                        4 => { store.apply_head_look(id, 48); }
                        _ => { store.apply_velocity(id, 800, 1600, -800); }
                    }
                }
                50..=72 => {
                    // Metadata + DroppedItemFast + Equipment + Riding
                    ops_meta += 1;
                    if let Some(kind) = oracle_alive.get(&id).cloned() {
                        match kind {
                            EntityKind::Item => {
                                let item_id = match (next_u64() >> 32) % 6 {
                                    0 => 1,
                                    1 => 276,
                                    2 => 298, // leather helmet (visual NBT)
                                    3 => 373, // potion (visual NBT)
                                    4 => 397, // skull (visual NBT)
                                    _ => 322, // golden apple (damage 1 = glint)
                                };
                                let count = (((next_u64() >> 32) % 64) + 1) as u8;
                                let damage = ((next_u64() >> 32) % 2) as i16;
                                let with_nbt = ((next_u64() >> 32) & 1) == 1;
                                let nbt = if with_nbt {
                                    let mut c = NbtCompound::new();
                                    if ((next_u64() >> 32) & 1) == 1 {
                                        c.insert("ench", NbtTag::List(vec![NbtTag::Compound(NbtCompound::new())]));
                                    } else {
                                        let mut disp = NbtCompound::new();
                                        disp.insert("color", NbtTag::Int(0x00FF_00AA));
                                        c.insert("display", NbtTag::Compound(disp));
                                    }
                                    Some(c)
                                } else {
                                    None
                                };
                                let stack_opt = if ((next_u64() >> 32) % 8) == 0 {
                                    None
                                } else {
                                    Some(ItemStack { item_id, count, damage, nbt })
                                };
                                ext.apply_metadata_with_kind(
                                    id,
                                    &EntityKind::Item,
                                    &[MetadataEntry::new(10, MetadataValue::ItemStack(stack_opt))],
                                );
                            }
                            EntityKind::Mob(55) => {
                                let sz = (((next_u64() >> 32) % 4) + 1) as i8;
                                ext.apply_metadata(id, &[MetadataEntry::new(16, MetadataValue::Byte(sz))]);
                            }
                            EntityKind::Object(78) => {
                                let flags = (((next_u64() >> 32) % 32) as i8) & 0x1F;
                                ext.apply_metadata(id, &[MetadataEntry::new(10, MetadataValue::Byte(flags))]);
                            }
                            _ => {
                                let slot = ((next_u64() >> 32) % 5) as i16;
                                let st = if ((next_u64() >> 32) & 1) == 1 {
                                    Some(ItemStack { item_id: 310, count: 1, damage: 0, nbt: None })
                                } else {
                                    None
                                };
                                ext.set_equipment(id, slot, st);
                            }
                        }
                    }
                }
                73..=91 => {
                    // Bulk destroy (with deliberate duplicates and missing IDs)
                    ops_destroy += 1;
                    let n = (((next_u64() >> 32) % 5) + 1) as usize;
                    let mut ids = Vec::with_capacity(n);
                    for _ in 0..n {
                        let did = ((next_u64() >> 32) % 192) as i32;
                        ids.push(did);
                        oracle_alive.remove(&did);
                    }
                    store.destroy_entities(&ids);
                    ext.destroy_entities(&ids);
                }
                _ => {
                    // Tick all (also exercises mid-iteration lightning expiry swap-remove!)
                    ops_tick += 1;
                    store.tick_all();
                    store.sync_extended_dimensions(&ext);
                    oracle_alive.retain(|eid, _| store.get(*eid).is_some());
                }
            }

            if step % 150 == 0 || step == 14_999 {
                // Full structural invariant verification
                assert_eq!(store.dense.len(), store.dense_ids.len());
                assert_eq!(store.dense.len(), store.id_to_idx.len());
                assert_eq!(store.len(), oracle_alive.len());

                let mut seen_ids = BTreeSet::new();
                for (i, e) in store.dense.iter().enumerate() {
                    assert_eq!(store.dense_ids[i], e.id);
                    assert_eq!(store.id_to_idx.get(&e.id).copied(), Some(i as u32));
                    assert!(seen_ids.insert(e.id), "duplicate entity id {}", e.id);
                    assert_eq!(oracle_alive.get(&e.id), Some(&e.kind));
                }
                for (&eid, ent) in store.iter() {
                    assert_eq!(eid, ent.id);
                    assert!(oracle_alive.contains_key(&eid));
                }
                let mut mut_count = 0usize;
                for (&eid, ent) in store.iter_mut() {
                    assert_eq!(eid, ent.id);
                    mut_count += 1;
                }
                assert_eq!(mut_count, oracle_alive.len());

                // Verify DroppedItemFast sidecar matches full `state(id).dropped_item` 100%!
                for (&eid, kind) in &oracle_alive {
                    if *kind == EntityKind::Item {
                        let full = ext.state(eid).and_then(|s| s.dropped_item.as_ref());
                        let fast = ext.dropped_item_fast(eid);
                        match (full, fast) {
                            (Some(st), Some(fi)) => {
                                assert_eq!(fi.item_id, st.item_id);
                                assert_eq!(fi.count, st.count.max(1));
                                assert_eq!(fi.damage, st.damage);
                                assert_eq!(fi.has_glint, ext.state(eid).unwrap().dropped_item_glint);
                                let expected_vis_nbt = st.nbt.is_some()
                                    && matches!(st.item_id, 298..=301 | 373 | 387 | 397 | 401 | 402 | 425);
                                assert_eq!(fi.has_visual_nbt, expected_vis_nbt);
                            }
                            (None, None) => {}
                            (l, r) => panic!("DroppedItemFast desync for id={eid}: full={l:?} fast={r:?}"),
                        }
                    } else {
                        assert!(
                            ext.dropped_item_fast(eid).is_none(),
                            "non-item entity {eid} ({kind:?}) leaked into dropped_items_fast!"
                        );
                    }
                }
            }
        }
        eprintln!(
            "FUZZ_7A4_PASS: 15000 dense EntityStore+DroppedItemFast ops (spawns={ops_spawn} destroys={ops_destroy} meta={ops_meta} ticks={ops_tick} live={})",
            store.len()
        );
    }

    #[test]
    fn per_entity_revs_isolated_across_unrelated_mutations_and_respawn() {
        use crate::living_state::{MetadataEntry, MetadataValue};
        use valkyria_nbt::ItemStack;

        let mut store = EntityStore::new();
        let mut ext = ExtendedEntityMap::new();
        store.spawn_player(10, [1u8; 16], "Alice".into(), 0, 64 * 32, 0, 0, 0);
        store.spawn_object(20, 78, 32, 64 * 32, 0, 0, 0, 0, 0, 0);

        let alice_gen_0 = store.get(10).unwrap().meta_gen;
        let alice_meta_0 = ext.entity_meta_rev(10);
        let alice_equip_0 = ext.entity_equip_rev(10);
        assert_ne!(alice_gen_0, 0);
        assert_eq!(alice_meta_0, 0);
        assert_eq!(alice_equip_0, 0);

        // Mutating hologram 20's custom name, metadata, and equipment must NOT invalidate Alice (10).
        store.get_mut(20).unwrap().custom_name = Some("§eTick 1".into());
        ext.apply_metadata(
            20,
            &[MetadataEntry {
                index: 2,
                value: MetadataValue::String("§eTick 1".into()),
            }],
        );
        ext.set_equipment(20, 4, Some(ItemStack::new(397, 1, 3)));
        assert_eq!(store.get(10).unwrap().meta_gen, alice_gen_0);
        assert_eq!(ext.entity_meta_rev(10), alice_meta_0);
        assert_eq!(ext.entity_equip_rev(10), alice_equip_0);
        assert_ne!(ext.entity_meta_rev(20), 0);
        assert_ne!(ext.entity_equip_rev(20), 0);

        // Mutating Alice's own equipment & respawning ID 10 MUST produce fresh monotonic revisions.
        ext.set_equipment(10, 0, Some(ItemStack::new(276, 1, 0)));
        let alice_equip_1 = ext.entity_equip_rev(10);
        assert_ne!(alice_equip_1, alice_equip_0);
        ext.set_equipment(10, 0, None);
        assert_eq!(ext.entity_equip_rev(10), 0);
        ext.set_equipment(10, 0, Some(ItemStack::new(276, 1, 0)));
        assert_ne!(ext.entity_equip_rev(10), alice_equip_1);

        store.destroy_entities(&[10]);
        store.spawn_player(10, [2u8; 16], "Bob".into(), 0, 64 * 32, 0, 0, 0);
        assert_ne!(store.get(10).unwrap().meta_gen, alice_gen_0);
    }
}

