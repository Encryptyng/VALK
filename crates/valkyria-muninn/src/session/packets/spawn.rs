//! Entity registration and initial position, velocity and metadata.

use super::align_arrow_entity_rotation;
use crate::session::GameSession;
use valkyria_core::BlockPos;
use valkyria_entities::EntityKind;
use valkyria_nbt::ItemStack;
use valkyria_protocol::EntityMetadataEntry;

impl GameSession {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_spawn_player_packet(
        &mut self,
        entity_id: i32,
        uuid: [u8; 16],
        [x_fixed, y_fixed, z_fixed]: [i32; 3],
        yaw: i8,
        pitch: i8,
        current_item: i16,
        metadata: Vec<EntityMetadataEntry>,
    ) {
        let name = self
            .player_names
            .get(&uuid)
            .cloned()
            .unwrap_or_else(|| format!("Player#{entity_id}"));
        let ent = self
            .entities
            .spawn_player(entity_id, uuid, name.clone(), x_fixed, y_fixed, z_fixed, yaw, pitch);
        ent.held_item_id = current_item;
        ent.is_spectator = self.tab_players.get(&uuid).is_some_and(|tp| tp.gamemode == 3);
        self.extended_entities
            .register_entity(entity_id, EntityKind::Player { uuid, name });
        if current_item > 0 {
            self.extended_entities
                .set_equipment(entity_id, 0, Some(ItemStack::new(current_item, 1, 0)));
        }
        self.apply_raw_entity_metadata(entity_id, metadata);
        self.skin_cache.request_skin(uuid);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_spawn_mob_packet(
        &mut self,
        entity_id: i32,
        mob_type: u8,
        [x_fixed, y_fixed, z_fixed]: [i32; 3],
        yaw: i8,
        pitch: i8,
        head_pitch: i8,
        [vx, vy, vz]: [i16; 3],
        metadata: Vec<EntityMetadataEntry>,
    ) {
        self.entities.spawn_mob(
            entity_id, mob_type, x_fixed, y_fixed, z_fixed, yaw, pitch, head_pitch, vx, vy, vz,
        );
        // Normalize `EntityList` ArmorStand mob ID 30 -> `EntityKind::Object(78)` so
        // hologram/NPC ArmorStands spawned via `S0F` receive full ArmorStand metadata,
        // poses, marker click-through, and invisible hologram nametag rendering.
        let ext_kind = if mob_type == 30 {
            EntityKind::Object(78)
        } else {
            EntityKind::Mob(mob_type)
        };
        self.extended_entities.register_entity(entity_id, ext_kind);
        self.apply_raw_entity_metadata(entity_id, metadata);
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_spawn_object_packet(
        &mut self,
        entity_id: i32,
        obj_type: u8,
        [x_fixed, y_fixed, z_fixed]: [i32; 3],
        pitch: i8,
        yaw: i8,
        data: i32,
        [vx, vy, vz]: [i16; 3],
    ) {
        // EntityStore::spawn_object_with_data matches NetHandlerPlayClient.handleSpawnObject 1-to-1!
        let ent = self.entities.spawn_object_with_data(
            entity_id, obj_type, x_fixed, y_fixed, z_fixed, yaw, pitch, data, vx, vy, vz,
        );
        if obj_type == 60 {
            align_arrow_entity_rotation(ent, true);
        } else if obj_type == 90 && data == self.self_entity_id {
            self.local_fishing_bobber_id = Some(entity_id);
            self.usable_items.set_fishing_bobber_active(true);
        }
        let kind = if obj_type == 2 {
            EntityKind::Item
        } else {
            EntityKind::Object(obj_type)
        };
        self.extended_entities.register_entity(entity_id, kind);
    }

    pub(super) fn handle_spawn_painting_packet(&mut self, entity_id: i32, title: String, pos: BlockPos, direction: u8) {
        self.entities
            .spawn_painting(entity_id, title, pos.x, pos.y, pos.z, direction);
    }

    pub(super) fn handle_spawn_xp_orb_packet(
        &mut self,
        entity_id: i32,
        [x_fixed, y_fixed, z_fixed]: [i32; 3],
        count: i16,
    ) {
        let ent = self.entities.spawn_xp_orb(entity_id, x_fixed, y_fixed, z_fixed);
        ent.object_data = count as i32;
    }

    pub(super) fn handle_spawn_global_entity_packet(
        &mut self,
        entity_id: i32,
        kind: i8,
        [x_fixed, y_fixed, z_fixed]: [i32; 3],
    ) {
        if kind == 1 {
            self.entities.spawn_lightning(entity_id, x_fixed, y_fixed, z_fixed);
            self.last_lightning_bolt_ticks = 2;
            // Thunder & lightning explode sounds are broadcast by the server via `S29`.
        }
    }
}
