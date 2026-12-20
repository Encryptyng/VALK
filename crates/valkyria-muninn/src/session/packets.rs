//! Protocol 47 packet routing. The exhaustive match preserves delivery order.
//! Packet-specific mutations live in sibling handlers grouped by responsibility.

mod effects;
mod entities;
mod entity_status;
mod hud;
mod lifecycle;
mod metadata;
mod payload;
mod player;
mod spawn;
mod windows;
mod world;

use crate::session::GameSession;
use valkyria_chat::spans_to_plain_text;
use valkyria_entities::TrackedEntity;
use valkyria_protocol::{ClientPacket, ServerPacket};
use valkyria_world::ClientWorld;

impl GameSession {
    /// Drain all pending packets from the server and apply them to world/entities/inventory/HUD.
    pub fn pump_packets(&mut self, world: &mut ClientWorld) -> Option<(f64, f64, f64, f32, f32)> {
        let mut teleport = None;
        while let Some(pkt) = self.client.try_recv() {
            match pkt {
                // S00 - Join, time and local player
                ServerPacket::KeepAlive(id) => {
                    let _ = self.client.send(ClientPacket::KeepAlive(id));
                }
                ServerPacket::JoinGame {
                    entity_id,
                    gamemode,
                    dimension,
                    difficulty,
                    level_type,
                    reduced_debug_info,
                    ..
                } => {
                    self.handle_join_game_packet(
                        world,
                        entity_id,
                        gamemode,
                        dimension,
                        difficulty,
                        level_type,
                        reduced_debug_info,
                    );
                }
                ServerPacket::Chat { json, position } => self.handle_chat_packet(json, position),
                ServerPacket::TimeUpdate { time_of_day, .. } => {
                    // Exact vanilla `WorldClient.setWorldTime`: negative `time_of_day` signals `doDaylightCycle = false`!
                    self.do_daylight_cycle = time_of_day >= 0;
                    self.time_of_day = time_of_day.saturating_abs();
                }
                ServerPacket::EntityEquipment { entity_id, slot, item } => {
                    self.handle_entity_equipment_packet(entity_id, slot, item)
                }
                ServerPacket::SpawnPosition(pos) => {
                    self.spawn_pos = [pos.x as f64 + 0.5, pos.y as f64, pos.z as f64 + 0.5];
                    self.flipbook_item_sync_needed = true;
                }
                ServerPacket::UpdateHealth {
                    health,
                    food,
                    saturation,
                } => self.handle_update_health_packet(health, food, saturation),
                ServerPacket::Respawn {
                    dimension,
                    difficulty,
                    gamemode,
                    level_type,
                } => {
                    self.handle_respawn_packet(world, dimension, difficulty, gamemode, level_type);
                }
                ServerPacket::PlayerPosLook {
                    x,
                    y,
                    z,
                    yaw,
                    pitch,
                    flags,
                } => {
                    if let Some(position) = self.handle_player_pos_look_packet(x, y, z, yaw, pitch, flags) {
                        teleport = Some(position);
                    }
                }
                ServerPacket::HeldItemChange(slot) => self.handle_held_item_change_packet(slot),
                ServerPacket::UseBed { entity_id, pos } => self.handle_use_bed_packet(world, entity_id, pos),

                // S0B - Entity spawning, motion and metadata
                ServerPacket::EntityAnimation { entity_id, animation } => {
                    self.handle_entity_animation_packet(entity_id, animation)
                }
                ServerPacket::SpawnPlayer {
                    entity_id,
                    uuid,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                    yaw,
                    pitch,
                    current_item,
                    metadata,
                } => self.handle_spawn_player_packet(
                    entity_id,
                    uuid,
                    [x_fixed, y_fixed, z_fixed],
                    yaw,
                    pitch,
                    current_item,
                    metadata,
                ),
                ServerPacket::CollectItem {
                    collected_eid,
                    collector_eid,
                } => self.handle_collect_item_packet(collected_eid, collector_eid),
                ServerPacket::SpawnObject {
                    entity_id,
                    obj_type,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                    pitch,
                    yaw,
                    data,
                    vx,
                    vy,
                    vz,
                } => self.handle_spawn_object_packet(
                    entity_id,
                    obj_type,
                    [x_fixed, y_fixed, z_fixed],
                    pitch,
                    yaw,
                    data,
                    [vx, vy, vz],
                ),
                ServerPacket::SpawnMob {
                    entity_id,
                    mob_type,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                    yaw,
                    pitch,
                    head_pitch,
                    vx,
                    vy,
                    vz,
                    metadata,
                } => self.handle_spawn_mob_packet(
                    entity_id,
                    mob_type,
                    [x_fixed, y_fixed, z_fixed],
                    yaw,
                    pitch,
                    head_pitch,
                    [vx, vy, vz],
                    metadata,
                ),
                ServerPacket::SpawnPainting {
                    entity_id,
                    title,
                    pos,
                    direction,
                } => self.handle_spawn_painting_packet(entity_id, title, pos, direction),
                ServerPacket::SpawnXpOrb {
                    entity_id,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                    count,
                } => self.handle_spawn_xp_orb_packet(entity_id, [x_fixed, y_fixed, z_fixed], count),
                ServerPacket::EntityVelocity { entity_id, vx, vy, vz } => {
                    self.handle_entity_velocity_packet(entity_id, [vx, vy, vz])
                }
                ServerPacket::DestroyEntities(ids) => self.handle_destroy_entities_packet(ids),
                ServerPacket::EntityIdle { entity_id } => {
                    // Vanilla `NetHandlerPlayClient.handleEntityMovement(S14PacketEntity)`:
                    // refresh 3-tick server-position interpolation target with zero delta.
                    self.entities.apply_entity_idle(entity_id);
                }
                ServerPacket::EntityRelMove {
                    entity_id,
                    dx,
                    dy,
                    dz,
                    on_ground,
                } => self.handle_entity_rel_move_packet(entity_id, [dx, dy, dz], on_ground),
                ServerPacket::EntityLook {
                    entity_id,
                    yaw,
                    pitch,
                    on_ground,
                } => {
                    self.entities.apply_look(entity_id, yaw, pitch, on_ground);
                }
                ServerPacket::EntityLookMove {
                    entity_id,
                    dx,
                    dy,
                    dz,
                    yaw,
                    pitch,
                    on_ground,
                } => self.handle_entity_look_move_packet(entity_id, [dx, dy, dz], yaw, pitch, on_ground),
                ServerPacket::EntityTeleport {
                    entity_id,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                    yaw,
                    pitch,
                    on_ground,
                } => self.handle_entity_teleport_packet(entity_id, [x_fixed, y_fixed, z_fixed], yaw, pitch, on_ground),
                ServerPacket::EntityHeadLook { entity_id, head_yaw } => {
                    self.entities.apply_head_look(entity_id, head_yaw);
                }
                ServerPacket::EntityStatus { entity_id, status } => {
                    self.handle_entity_status_packet(world, entity_id, status)
                }
                ServerPacket::EntityAttach {
                    entity_id,
                    vehicle_id,
                    leash,
                } => self.handle_entity_attach_packet(entity_id, vehicle_id, leash),
                ServerPacket::EntityMetadata { entity_id, entries } => {
                    self.apply_raw_entity_metadata(entity_id, entries);
                }
                ServerPacket::EntityEffect {
                    entity_id,
                    effect_id,
                    amplifier,
                    duration,
                    hide_particles,
                } => self.handle_entity_effect_packet(entity_id, effect_id, amplifier, duration, hide_particles),
                ServerPacket::RemoveEntityEffect { entity_id, effect_id } => {
                    self.handle_remove_entity_effect_packet(entity_id, effect_id)
                }
                ServerPacket::SetExperience { bar, level, .. } => self.handle_set_experience_packet(bar, level),
                ServerPacket::EntityProperties { entity_id, properties } => {
                    self.handle_entity_properties_packet(entity_id, properties)
                }

                // S21 - Chunks, block changes and world events
                ServerPacket::ChunkData {
                    chunk_x,
                    chunk_z,
                    ground_up,
                    bitmask,
                    data,
                } => self.handle_chunk_data_packet(world, chunk_x, chunk_z, ground_up, bitmask, data),
                ServerPacket::MultiBlockChange {
                    chunk_x,
                    chunk_z,
                    records,
                } => self.handle_multi_block_change_packet(world, chunk_x, chunk_z, records),
                ServerPacket::BlockChange { pos, state_id } => self.handle_block_change_packet(world, pos, state_id),
                ServerPacket::BlockAction {
                    pos,
                    byte1,
                    byte2,
                    block_id,
                } => self.handle_block_action_packet(world, pos, byte1, byte2, block_id),
                ServerPacket::BlockBreakAnim {
                    breaker_id,
                    pos,
                    destroy_stage,
                } => self.handle_block_break_anim_packet(breaker_id, pos, destroy_stage),
                ServerPacket::MapChunkBulk { has_sky, chunks } => {
                    self.handle_map_chunk_bulk_packet(world, has_sky, chunks)
                }
                ServerPacket::Explosion {
                    x,
                    y,
                    z,
                    radius,
                    affected_blocks,
                    player_motion,
                } => {
                    self.handle_explosion_packet(world, x, y, z, radius, affected_blocks, player_motion);
                }
                ServerPacket::Effect {
                    effect_id,
                    pos,
                    data,
                    disable_relative_volume,
                } => self.handle_effect_packet(world, effect_id, pos, data, disable_relative_volume),
                ServerPacket::SoundEffect {
                    sound_name,
                    x_fixed8,
                    y_fixed8,
                    z_fixed8,
                    volume,
                    pitch,
                } => self.handle_sound_effect_packet(sound_name, [x_fixed8, y_fixed8, z_fixed8], volume, pitch),
                ServerPacket::Particles {
                    particle_id,
                    long_distance,
                    x,
                    y,
                    z,
                    offset_x,
                    offset_y,
                    offset_z,
                    particle_data,
                    count,
                    extra_args,
                } => self.handle_particles_packet(
                    particle_id,
                    long_distance,
                    [x, y, z],
                    [offset_x, offset_y, offset_z],
                    particle_data,
                    count,
                    extra_args,
                ),
                ServerPacket::ChangeGameState { reason, value } => self.handle_change_game_state_packet(reason, value),
                ServerPacket::SpawnGlobalEntity {
                    entity_id,
                    kind,
                    x_fixed,
                    y_fixed,
                    z_fixed,
                } => self.handle_spawn_global_entity_packet(entity_id, kind, [x_fixed, y_fixed, z_fixed]),

                // S2D - Container state and transactions
                ServerPacket::OpenWindow {
                    window_id,
                    window_type,
                    title_json,
                    slot_count,
                    entity_id,
                } => {
                    self.handle_open_window_packet(window_id, window_type, title_json, slot_count, entity_id);
                }
                ServerPacket::CloseWindow(_wid) => self.close_server_window(),
                ServerPacket::SetSlot { window_id, slot, item } => {
                    self.handle_set_slot_packet(window_id, slot, item);
                }
                ServerPacket::WindowItems { window_id, items } => {
                    self.handle_window_items_packet(window_id, items);
                }
                ServerPacket::WindowProperty {
                    window_id,
                    property,
                    value,
                } => {
                    self.handle_window_property_packet(window_id, property, value);
                }
                ServerPacket::ConfirmTransaction {
                    window_id,
                    action_number,
                    accepted,
                } => self.handle_confirm_transaction_packet(window_id, action_number, accepted),

                // S33 - Signs, maps, player list and scoreboard
                ServerPacket::UpdateSign { pos, lines_json } => self.handle_update_sign_packet(pos, lines_json),
                ServerPacket::MapData {
                    map_id,
                    scale,
                    raw_tail,
                } => {
                    self.handle_map_data_packet(map_id, scale, raw_tail);
                }
                ServerPacket::UpdateTileEntity { pos, action, nbt } => {
                    self.handle_update_tile_entity_packet(world, pos, action, nbt)
                }
                ServerPacket::SignEditorOpen(pos) => self.handle_sign_editor_open_packet(world, pos),
                ServerPacket::Statistics(entries) => self.handle_statistics_packet(entries),
                ServerPacket::PlayerListUpdate { action, entries } => {
                    self.handle_player_list_update_packet(action, entries);
                }
                ServerPacket::PlayerAbilities {
                    flags,
                    fly_speed,
                    walk_speed,
                } => {
                    self.capabilities.apply_s39_flags(flags, fly_speed, walk_speed);
                    self.capabilities.apply_to_physics(&mut self.physics);
                }
                ServerPacket::TabComplete(matches) => self.handle_tab_complete_packet(matches),
                ServerPacket::ScoreboardObjective {
                    name,
                    mode,
                    value,
                    render_type,
                } => self.handle_scoreboard_objective_packet(name, mode, value, render_type),
                ServerPacket::UpdateScore {
                    item_name,
                    action,
                    objective_name,
                    value,
                } => self.handle_update_score_packet(item_name, action, objective_name, value),
                ServerPacket::DisplayScoreboard { position, score_name } => {
                    self.handle_display_scoreboard_packet(position, score_name)
                }
                ServerPacket::Teams {
                    name,
                    mode,
                    display_name,
                    prefix,
                    suffix,
                    friendly_flags,
                    name_tag_visibility,
                    color,
                    players,
                } => self.handle_teams_packet(
                    name,
                    mode,
                    display_name,
                    prefix,
                    suffix,
                    friendly_flags,
                    name_tag_visibility,
                    color,
                    players,
                ),

                // S3F - Plugin channels and session controls
                ServerPacket::CustomPayload { channel, data } => {
                    self.handle_custom_payload_packet(channel, data);
                }
                ServerPacket::Disconnect(reason) => {
                    let plain = spans_to_plain_text(&self.parse_chat_json_localized(&reason));
                    log::error!("Disconnected by server: {}", plain);
                    self.disconnect_reason = Some(plain);
                    self.quit_requested = true;
                }
                ServerPacket::ServerDifficulty(diff) => {
                    self.difficulty = diff;
                }
                ServerPacket::CombatEvent { event, raw_tail } => self.handle_combat_event_packet(event, raw_tail),
                ServerPacket::Camera(eid) => {
                    // Exact vanilla `NetHandlerPlayClient.handleCamera` (`NetHandlerPlayClient.java:1182-1188`):
                    // only switch renderViewEntity when target entity actually exists in client world!
                    if eid == self.self_entity_id {
                        self.camera_entity_id = None;
                    } else if self.entities.get(eid).is_some() {
                        self.camera_entity_id = Some(eid);
                    }
                }
                ServerPacket::WorldBorder { action, raw_tail } => {
                    self.apply_world_border_packet(action, &raw_tail);
                }
                ServerPacket::Title {
                    action,
                    text_json,
                    fade_in,
                    stay,
                    fade_out,
                } => self.handle_title_packet(action, text_json, fade_in, stay, fade_out),
                ServerPacket::SetCompression(threshold) => {
                    // Vanilla `S46PacketSetCompressionLevel` (`0x46`): wire framing updates zlib threshold;
                    // record active play compression threshold on session state.
                    self.compression_threshold = threshold;
                    log::debug!("Play compression threshold updated: {}", threshold);
                }
                ServerPacket::PlayerListHeaderFooter {
                    header_json,
                    footer_json,
                } => self.handle_player_list_header_footer_packet(header_json, footer_json),
                ServerPacket::ResourcePackSend { url, hash } => {
                    self.handle_resource_pack_send_with_saves_dir(url, hash, &crate::paths().saves);
                }
                ServerPacket::UpdateEntityNbt { entity_id, nbt } => {
                    self.handle_update_entity_nbt_packet(entity_id, nbt);
                }
                ServerPacket::Unknown { id, len } => {
                    log::debug!("Skipping unknown Play S->C packet 0x{:02X} ({} bytes)", id, len);
                }
            }
        }
        teleport
    }
}

/// Align an Arrow (`EntityKind::Object(60)`) entity's `yaw`/`pitch` to its velocity vector
/// matching vanilla `EntityArrow.setVelocity` / `EntityArrow.onUpdate`:
/// `yaw = atan2(vx, vz)`, `pitch = atan2(vy, sqrt(vx^2 + vz^2))`.
fn align_arrow_entity_rotation(ent: &mut TrackedEntity, snap: bool) {
    let v_sq = ent.vx * ent.vx + ent.vy * ent.vy + ent.vz * ent.vz;
    if v_sq <= 1e-8 {
        return;
    }
    let horiz = (ent.vx * ent.vx + ent.vz * ent.vz).sqrt();
    let yaw = (ent.vx.atan2(ent.vz).to_degrees()) as f32;
    let pitch = (ent.vy.atan2(horiz).to_degrees()) as f32;
    ent.yaw = yaw;
    ent.pitch = pitch;
    if snap {
        ent.prev_yaw = yaw;
        ent.prev_pitch = pitch;
    }
}
