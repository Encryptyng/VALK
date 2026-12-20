use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::Ordering;

use valkyria_core::{BlockPos, ChunkPos};
use valkyria_nbt::ItemStack;
use valkyria_nbt::combat_and_enchants::DamageSourceKind;
use valkyria_physics::entity_physics::{FallLandingSurface, compute_fall_damage};

use crate::*;

pub(crate) fn handle_client_packet(
    conn_id: u64,
    packet: DecodedClientPacket,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
    shared: &SharedServerState,
    lan_ctx: &LanPublishCtx,
) {
    let cur_tick = shared.tick_count.load(Ordering::Acquire);
    if let Some(p) = players.get_mut(&conn_id) {
        p.last_rx_tick = cur_tick;
    }
    match packet {
        DecodedClientPacket::KeepAlive(id) => {
            if let Some(p) = players.get_mut(&conn_id)
                && id == p.last_keep_alive_id
            {
                let rtt = p.last_keep_alive_sent.elapsed().as_millis() as i32;
                p.ping_ms = (p.ping_ms * 3 + rtt) / 4;
                p.keep_alive_pending = false;
                p.last_keep_alive_ack_tick = cur_tick;
            }
        }
        DecodedClientPacket::PlayerOnGround(on_ground) => {
            update_player_move(conn_id, None, None, on_ground, world, players, next_entity_id);
        }
        DecodedClientPacket::PlayerPosition { x, y, z, on_ground } => {
            update_player_move(
                conn_id,
                Some((x, y, z)),
                None,
                on_ground,
                world,
                players,
                next_entity_id,
            );
            if !players.contains_key(&conn_id) {
                sync_player_snapshot(players, shared);
            }
        }
        DecodedClientPacket::PlayerLook {
            yaw,
            pitch,
            on_ground,
        } => {
            update_player_move(
                conn_id,
                None,
                Some((yaw, pitch)),
                on_ground,
                world,
                players,
                next_entity_id,
            );
        }
        DecodedClientPacket::PlayerPosLook {
            x,
            y,
            z,
            yaw,
            pitch,
            on_ground,
        } => {
            update_player_move(
                conn_id,
                Some((x, y, z)),
                Some((yaw, pitch)),
                on_ground,
                world,
                players,
                next_entity_id,
            );
            if !players.contains_key(&conn_id) {
                sync_player_snapshot(players, shared);
            }
        }
        DecodedClientPacket::PlayerDigging { status, pos, face } => {
            handle_player_digging_with_face(
                conn_id,
                status,
                pos,
                face,
                world,
                players,
                next_entity_id,
            );
        }
        DecodedClientPacket::PlayerBlockPlacement {
            pos,
            face,
            held_item,
            cursor_x,
            cursor_y,
            cursor_z,
        } => {
            handle_block_placement(
                conn_id,
                pos,
                face,
                held_item,
                cursor_x,
                cursor_y,
                cursor_z,
                world,
                players,
                next_entity_id,
            );
        }
        DecodedClientPacket::HeldItemChange(slot) => {
            if (0..9).contains(&slot) {
                select_player_hotbar(conn_id, slot as u8, world, players);
            }
        }
        DecodedClientPacket::Animation => {
            if let Some(p) = players.get(&conn_id) {
                let anim = pkt_entity_animation(p.entity_id, 0);
                broadcast_dim_except(players, p.dimension, conn_id, &anim);
            }
        }
        DecodedClientPacket::EntityAction {
            action_id,
            action_param,
        } => {
            if action_id == 6 {
                // OPEN_INVENTORY while riding a tamed Horse / Donkey / Mule (C-P0-3).
                if let Some(heid) = players.get(&conn_id).and_then(|p| p.riding_entity_id) {
                    open_horse_gui(conn_id, heid, world, players);
                }
            } else if action_id == 2 {
                // STOP_SLEEPING (`EntityPlayer.wakeUpPlayer(false, true, false)`):
                // clear bed occupied bit, find `BlockBed.getSafeExitLocation`, teleport waking player,
                // and broadcast `S0B(eid, 2)` (`LEAVE_BED`) to dimension!
                wake_player_from_bed(conn_id, world, players);
            } else if action_id == 5 {
                // RIDING_JUMP -> charge horse jump velocity when riding a tamed saddled horse (`EntityHorse.java:966-983, 1230-1245`)
                let riding_info = players
                    .get(&conn_id)
                    .and_then(|p| p.riding_entity_id.map(|eid| (eid, p.dimension, p.yaw)));
                if let Some((heid, dim, rider_yaw)) = riding_info {
                    let jump_boost_bonus = world
                        .mob_extra
                        .get(&heid)
                        .and_then(|e| e.effects.get(&8))
                        .map(|ef| 0.1 * f64::from(ef.amplifier.saturating_add(1)))
                        .unwrap_or(0.0);
                    let jumped = if let Some(horse) = world
                        .mobs
                        .iter_mut()
                        .find(|m| m.entity_id == heid && m.mob_type == 100 && m.tamed && m.saddled)
                        && horse.on_ground
                    {
                        let power = action_param.clamp(0, 100);
                        let jump_frac = if power >= 90 {
                            1.0
                        } else {
                            0.4 + 0.4 * f64::from(power) / 90.0
                        };
                        horse.yaw = rider_yaw;
                        horse.head_yaw = rider_yaw;
                        let yaw_rad = f64::from(horse.yaw).to_radians();
                        let strength = world.mob_extra.get(&heid)
                            .and_then(|ex| ex.horse_attributes.as_deref())
                            .map_or(0.7, |stats| stats.jump_strength);
                        horse.vy = strength * jump_frac + jump_boost_bonus;
                        horse.vx += -0.4 * yaw_rad.sin() * jump_frac;
                        horse.vz += 0.4 * yaw_rad.cos() * jump_frac;
                        horse.on_ground = false;
                        Some((horse.x, horse.y, horse.z, horse.vx, horse.vy, horse.vz))
                    } else {
                        None
                    };
                    if let Some((hx, hy, hz, vx, vy, vz)) = jumped {
                        {
                            let extra = world.mob_extra.entry(heid).or_default();
                            extra.horse_rearing_ticks = 20;
                            extra.horse_eating_ticks = 0;
                        }
                        if let Some(h) = world.mobs.iter().find(|m| m.entity_id == heid) {
                            let flags = horse_dw16_flags(h, world);
                            broadcast_dim(players, dim, &pkt_md_int(heid, 16, flags));
                        }
                        broadcast_sound_near(players, dim, "mob.horse.jump", hx, hy, hz, 0.4, 1.0);
                        broadcast_dim(players, dim, &pkt_entity_velocity(heid, vx, vy, vz));
                    }
                }
            } else if let Some(p) = players.get_mut(&conn_id) {
                let mut changed = false;
                match action_id {
                    0 => {
                        p.is_sneaking = true;
                        changed = true;
                    }
                    1 => {
                        p.is_sneaking = false;
                        changed = true;
                    }
                    3 => {
                        p.is_sprinting = true;
                        changed = true;
                    }
                    4 => {
                        p.is_sprinting = false;
                        changed = true;
                    }
                    _ => {}
                }
                if changed {
                    sync_player_flags_now(conn_id, world, players);
                }
            }
        }
        DecodedClientPacket::SteerVehicle {
            sideways,
            forward,
            flags,
        } => {
            handle_steer_vehicle(conn_id, sideways, forward, flags, world, players);
        }
        DecodedClientPacket::CloseWindow(window_id) => {
            handle_close_window(conn_id, window_id, world, players, next_entity_id);
        }
        DecodedClientPacket::ClickWindow {
            window_id,
            slot,
            button,
            action_number,
            mode,
            ..
        } => {
            let mismatched_window = players.get(&conn_id).is_some_and(|p| {
                p.gamemode != 3
                    && p.open_window
                        .as_ref()
                        .map(|w| w.window_id)
                        .unwrap_or(0)
                        != window_id
            });
            if mismatched_window {
                let world_key = (world as *const ServerWorld) as usize;
                PLAYER_PENDING_TX.with(|cell| {
                    cell.borrow_mut()
                        .entry((world_key, conn_id))
                        .or_default()
                        .insert(window_id as i8, action_number);
                });
            }
            handle_click_window(
                conn_id,
                window_id,
                slot,
                button,
                action_number,
                mode,
                world,
                players,
                next_entity_id,
            );
        }
        DecodedClientPacket::ConfirmTransaction {
            window_id,
            action_number,
            accepted,
        } => {
            // Exact vanilla `NetHandlerPlayServer.processConfirmTransaction` (`NetHandlerPlayServer.java:893-903`):
            // match pending transaction UID against the player's currently open container window
            // (when not spectating) and clear the pending transaction lock.
            let world_key = (world as *const ServerWorld) as usize;
            if let Some(p) = players.get_mut(&conn_id)
                && p.gamemode != 3
            {
                let cur_wid = p
                    .open_window
                    .as_ref()
                    .map(|w| w.window_id as i8)
                    .unwrap_or(0);
                if cur_wid == window_id {
                    let matched_pending = PLAYER_PENDING_TX.with(|cell| {
                        let mut map = cell.borrow_mut();
                        if let Some(per_win) = map.get_mut(&(world_key, conn_id))
                            && per_win.get(&window_id).copied() == Some(action_number)
                        {
                            per_win.remove(&window_id);
                            return true;
                        }
                        false
                    });
                    if !accepted && !matched_pending {
                        if window_id == 0 {
                            p.send(pkt_window_items(0, &p.inventory));
                        } else {
                            let items = collect_open_window_items(p, world);
                            p.send(pkt_window_items(window_id as u8, &items));
                        }
                    }
                }
            }
        }
        DecodedClientPacket::CreativeInventoryAction { slot, item } => {
            handle_creative_inventory_action(conn_id, slot, item, world, players, next_entity_id);
        }
        DecodedClientPacket::EnchantItem {
            window_id,
            enchantment,
        } => {
            if players.get(&conn_id).is_some_and(|p| p.gamemode != 3) {
                handle_enchant_item(conn_id, window_id, enchantment, world, players);
            }
        }
        DecodedClientPacket::UpdateSign { pos, lines_json } => {
            // Exact vanilla `NetHandlerPlayServer.processUpdateSign` (`NetHandlerPlayServer.java:906-932`):
            // verify sign is loaded, within reach, still editable, and owned by this player (`TileEntitySign.isEditable`).
            let Some((dim, px, py, pz, in_loaded)) = players.get(&conn_id).map(|p| {
                let chunk_pos = pos.chunk_pos();
                (
                    p.dimension,
                    p.x,
                    p.y,
                    p.z,
                    p.loaded_chunks.contains(&(chunk_pos.x, chunk_pos.z)),
                )
            }) else {
                return;
            };
            let ddx = (f64::from(pos.x) + 0.5) - px;
            let ddy = (f64::from(pos.y) + 0.5) - py;
            let ddz = (f64::from(pos.z) + 0.5) - pz;
            if !in_loaded || (ddx * ddx + ddy * ddy + ddz * ddz) > 64.0 {
                return;
            }
            let block_id = world.get_block_in_dim(dim, pos) >> 4;
            if (block_id == 63 || block_id == 68)
                && world.sign_editors.get(&(dim as i8, pos)).copied() == Some(conn_id)
            {
                world.sign_editors.remove(&(dim as i8, pos));
                let clean: [String; 4] =
                    std::array::from_fn(|i| sign_line_to_vanilla_json(&lines_json[i]));
                world.sign_lines.insert((dim as i8, pos), clean.clone());
                world.mark_chunk_dirty_at(dim as i8, pos);
                let pkt = pkt_update_sign(pos, &clean);
                broadcast_dim(players, dim, &pkt);
            }
        }
        DecodedClientPacket::PlayerAbilities { flags } => {
            if let Some(p) = players.get_mut(&conn_id) {
                let can_fly = p.gamemode == 1 || p.gamemode == 3;
                p.is_flying = can_fly && ((flags & 0x02) != 0);
            }
        }
        DecodedClientPacket::ClientSettings {
            view_distance,
            chat_mode,
            skin_parts,
        } => {
            let server_max = MAX_SERVER_VIEW_DISTANCE;
            let mut skin_sync: Option<(i32, i32)> = None;
            if let Some(p) = players.get_mut(&conn_id) {
                let effective = i32::from(view_distance).clamp(1, server_max);
                if effective != p.view_distance {
                    p.view_distance = effective;
                    let center = p.last_chunk;
                    let unloads = p.enqueue_chunks_around(center);
                    for (cx, cz) in unloads {
                        p.send(pkt_chunk_unload(cx, cz));
                    }
                }
                p.chat_mode = chat_mode;
                p.skin_parts = skin_parts;
                skin_sync = Some((p.entity_id, p.dimension));
            }
            if let Some((eid, dim)) = skin_sync {
                broadcast_dim(players, dim, &pkt_entity_metadata_byte(eid, 10, skin_parts));
            }
        }
        DecodedClientPacket::ClientStatus(status) => {
            handle_client_status(conn_id, status, world, players);
            if !players.contains_key(&conn_id) {
                sync_player_snapshot(players, shared);
            }
        }
        DecodedClientPacket::ChatMessage(msg) => {
            handle_chat_message(conn_id, &msg, world, players, next_entity_id, shared, lan_ctx);
        }
        DecodedClientPacket::TabComplete {
            text,
            looked_at_block,
        } => {
            handle_tab_complete(conn_id, &text, looked_at_block, world, players);
        }
        DecodedClientPacket::UseEntity {
            target_id,
            action,
            hit_vec,
        } => {
            handle_use_entity_at(conn_id, target_id, action, hit_vec, world, players, next_entity_id);
        }
        DecodedClientPacket::CustomPayload { channel, data } => {
            handle_custom_payload(conn_id, &channel, &data, world, players);
        }
        DecodedClientPacket::Spectate { target_uuid } => {
            // Exact vanilla `NetHandlerPlayServer.handleSpectate` (`NetHandlerPlayServer.java:539-588`):
            // Spectators teleport to the entity matching `target_uuid` across dimensions with FULL entity & state sync!
            let is_spectator = players.get(&conn_id).is_some_and(|p| p.gamemode == 3);
            if is_spectator {
                let target_info = players
                    .values()
                    .find(|other| other.uuid_bytes == target_uuid && other.conn_id != conn_id)
                    .map(|other| (other.dimension, other.x, other.y, other.z, other.yaw, other.pitch));
                if let Some((target_dim, tx, ty, tz, tyaw, tpitch)) = target_info {
                    let old_dim_and_entity_id = players.get(&conn_id).map(|p| (p.dimension, p.entity_id));
                    if let Some((old_dim, spec_eid)) = old_dim_and_entity_id {
                        let cross_dim = old_dim != target_dim;
                        let target_others = if cross_dim {
                            broadcast_dim_except(
                                players,
                                old_dim,
                                conn_id,
                                &pkt_destroy_entities(&[spec_eid]),
                            );
                            collect_dim_other_players(conn_id, target_dim, world, players)
                        } else {
                            Vec::new()
                        };
                        let mut arriving_broadcast: Option<(WirePacket, [Option<ItemStack>; 5], u8)> = None;
                        if let Some(p) = players.get_mut(&conn_id) {
                            p.send(pkt_camera(p.entity_id));
                            p.riding_entity_id = None;
                            p.x = tx;
                            p.y = ty;
                            p.z = tz;
                            p.yaw = tyaw;
                            p.pitch = tpitch;
                            let dest_chunk =
                                ChunkPos::new((tx.floor() as i32) >> 4, (tz.floor() as i32) >> 4);
                            if cross_dim {
                                p.dimension = target_dim;
                                p.loaded_chunks.clear();
                                p.pending_chunks.clear();
                                let level_type = world.level_type().to_owned();
                                p.send(pkt_respawn(
                                    target_dim,
                                    world.config.difficulty,
                                    p.gamemode,
                                    &level_type,
                                ));
                                p.send(pkt_spawn_position(world.spawn_pos));
                                p.send(pkt_world_border_initialize_for_dim(&world.world_border, target_dim));
                                p.send(pkt_player_abilities_full(
                                    p.gamemode,
                                    p.is_flying,
                                    p.fly_speed,
                                    p.walk_speed,
                                ));
                                p.last_chunk = dest_chunk;
                                let _ = p.enqueue_chunks_around(dest_chunk);
                                send_pending_chunk_batch(p, world, target_dim, 25, false, true);
                                sync_dimension_entities_to_player(p, target_dim, &target_others, world);
                                p.send(pkt_time_update_with_cycle(
                                    world.world_age,
                                    world.time_of_day,
                                    world.gamerules.do_daylight_cycle,
                                ));
                                send_weather_to_player(
                                    p,
                                    if target_dim == 0 {
                                        world.weather
                                    } else {
                                        WeatherKind::Clear
                                    },
                                );
                                p.send(pkt_window_items(0, &p.inventory));
                                for (&eff_id, eff) in &p.effects {
                                    p.send(pkt_entity_effect(
                                        p.entity_id,
                                        eff_id as i8,
                                        eff.amplifier as i8,
                                        eff.duration,
                                        !eff.show_particles,
                                    ));
                                }
                                p.send(pkt_player_movement_speed(p));
                                let max_hp = player_max_health(p);
                                if max_hp > 20.0 {
                                    p.send(pkt_entity_max_health(p.entity_id, f64::from(max_hp)));
                                }
                                let held_id = p.held_item().map(|s| s.item_id).unwrap_or(0);
                                let spkt = pkt_spawn_player(
                                    p.entity_id,
                                    &p.uuid_bytes,
                                    p.x,
                                    p.y,
                                    p.z,
                                    p.yaw,
                                    p.pitch,
                                    held_id,
                                    p.health,
                                );
                                arriving_broadcast = Some((spkt, current_player_equipment(p), p.skin_parts));
                            } else if dest_chunk != p.last_chunk {
                                p.last_chunk = dest_chunk;
                                let unloads = p.enqueue_chunks_around(dest_chunk);
                                for (cx, cz) in unloads {
                                    p.send(pkt_chunk_unload(cx, cz));
                                }
                            }
                            p.send(pkt_player_pos_look(tx, ty, tz, tyaw, tpitch, 0));
                        }
                        if let Some((spkt, equip, skin_parts)) = arriving_broadcast {
                            broadcast_dim_except(players, target_dim, conn_id, &spkt);
                            for (slot_i, eq) in equip.iter().enumerate() {
                                if eq.is_some() {
                                    broadcast_dim_except(
                                        players,
                                        target_dim,
                                        conn_id,
                                        &pkt_entity_equipment(spec_eid, slot_i as i16, eq.as_ref()),
                                    );
                                }
                            }
                            broadcast_dim_except(
                                players,
                                target_dim,
                                conn_id,
                                &pkt_entity_metadata_byte(spec_eid, 10, skin_parts),
                            );
                        }
                    }
                }
            }
        }
        DecodedClientPacket::ResourcePackStatus { hash, status } => {
            // Exact vanilla `NetHandlerPlayServer.handleResourcePackStatus` (`NetHandlerPlayServer.java:591-592`):
            // accepts `C19` status reports (`0=LOADED, 1=DECLINED, 2=FAILED, 3=ACCEPTED`) and records latest state.
            let world_key = (world as *const ServerWorld) as usize;
            PLAYER_RESOURCE_PACK_STATUS.with(|cell| {
                cell.borrow_mut().insert((world_key, conn_id), (hash, status));
            });
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct PlayerSwimState {
    was_in_water: bool,
    swim_dist: f64,
    last_swim_tick: i64,
}

thread_local! {
    pub(super) static PLAYER_SWIM_STATES: RefCell<HashMap<(usize, u64), PlayerSwimState>> =
        RefCell::new(HashMap::new());
    /// Vanilla `NetHandlerPlayServer.field_147372_n` pending rejected `S32` transaction UIDs per `(world, conn, window_id)`.
    pub(super) static PLAYER_PENDING_TX: RefCell<HashMap<(usize, u64), HashMap<i8, i16>>> =
        RefCell::new(HashMap::new());
    /// Latest `C19PacketResourcePackStatus` `(hash, status_ordinal)` per `(world, conn)`.
    pub(super) static PLAYER_RESOURCE_PACK_STATUS: RefCell<HashMap<(usize, u64), (String, i32)>> =
        RefCell::new(HashMap::new());
}

pub(crate) fn select_player_hotbar(
    conn_id: u64,
    slot: u8,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
) {
    let Some(p) = players.get_mut(&conn_id) else { return };
    if slot >= 9 || p.held_slot == slot {
        return;
    }
    world.player_extra.entry(conn_id).or_default().pending_attack_equipment
        .get_or_insert_with(|| p.held_item().cloned());
    p.held_slot = slot;
    p.item_use_start_tick = None;
    sync_player_flags_now(conn_id, world, players);
    sync_player_equipment(conn_id, world, players);
}

/// Server motion is updated by EntityPlayerMP.onUpdateEntity before a C03
/// position is accepted. A network position delta is not a velocity impulse.
fn advance_server_motion(
    conn_id: u64,
    p: &ConnectedPlayer,
    position: Option<(f64, f64, f64)>,
    reported_ground: bool,
    world: &mut ServerWorld,
) {
    if p.riding_entity_id.is_some() {
        return;
    }
    use valkyria_physics::Aabb;
    let (water, web, lava) = check_player_fall_aabb(world, p.dimension, p.x, p.y, p.z);
    let at = BlockPos::new(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
    let feet = world.get_block_in_dim(p.dimension, at);
    let support = world.get_block_in_dim(p.dimension, BlockPos::new(at.x, at.y.saturating_sub(1), at.z));
    let body = Aabb::for_entity(p.x, p.y, p.z, 0.6, 1.8);
    let prior = world.player_extra.entry(conn_id).or_default();
    let (mut vx, mut vy, mut vz) = (prior.vx, prior.vy, prior.vz);
    for value in [&mut vx, &mut vy, &mut vz] {
        if web || value.abs() < 0.005 || !value.is_finite() {
            *value = 0.0;
        }
    }
    let ladder = !water && !lava && matches!(feet >> 4, 65 | 106);
    if ladder {
        vx = vx.clamp(-0.15, 0.15);
        vz = vz.clamp(-0.15, 0.15);
        vy = vy.max(if p.is_sneaking { 0.0 } else { -0.15 });
    }
    // Sweep the entire player, including the fraction overhanging a ledge.
    // The local server's motion is separate from the position in the packet.
    let mut clip = |bb: Aabb, axis: usize, delta: f64| {
        if delta == 0.0 || p.gamemode == 3 || !delta.is_finite() || delta.abs() > 10.0 {
            return delta;
        }
        entity_axis_offset(world, p.dimension, bb, axis, delta).0
    };
    let dy = clip(body, 1, vy);
    let dx = clip(body.offset(0., dy, 0.), 0, vx);
    let dz = clip(body.offset(dx, dy, 0.), 2, vz);
    let grounded_after_update = dy != vy && vy < 0.;
    let wall = dx != vx || dz != vz;
    if dx != vx { vx = 0.; }
    if dz != vz { vz = 0.; }
    if dy != vy {
        vy = if grounded_after_update && support >> 4 == 165 && !p.is_sneaking { -vy } else { 0. };
    }
    let horizontal = if p.is_flying {
        vy *= 0.6;
        0.91
    } else if water || lava {
        let drag = if water { 0.8_f32 } else { 0.5 };
        vy = vy * f64::from(drag) - 0.02;
        drag
    } else {
        if ladder && wall { vy = 0.2; }
        vy = (vy - 0.08) * f64::from(0.98_f32);
        if p.on_ground { 0.91 * valkyria_world::block_props(support).slipperiness } else { 0.91 }
    };
    vx *= f64::from(horizontal);
    vz *= f64::from(horizontal);
    // NetHandlerPlayServer checks the ground collision from onUpdateEntity, not
    // the old C03 flag. An initial upward packet may have no previous gravity tick.
    if let Some((x, y, z)) = position {
        if grounded_after_update && !reported_ground && y > p.y {
            vy = f64::from(0.42_f32);
            if let Some(boost) = p.effects.get(&8) {
                vy += f64::from((f32::from(boost.amplifier as i8) + 1.) * 0.1);
            }
            if p.is_sprinting {
                let yaw = p.yaw * 0.017_453_292;
                vx -= f64::from(valkyria_core::jmath::sin(yaw) * 0.2);
                vz += f64::from(valkyria_core::jmath::cos(yaw) * 0.2);
            }
        }
        // The accepted movement is replayed after resetting to the previous
        // position. An axis stopped by a solid face loses its velocity.
        let (mx, my, mz) = (x - p.x, y - p.y, z - p.z);
        if my * my + mx * mx + mz * mz <= 100. {
            let allowed_y = clip(body, 1, my);
            let aligned = body.offset(0., allowed_y, 0.);
            let allowed_x = if vx != 0. || vz != 0. { clip(aligned, 0, mx) } else { mx };
            if allowed_y != my { vy = 0.; }
            if allowed_x != mx { vx = 0.; }
            if vz != 0. && clip(aligned.offset(allowed_x, 0., 0.), 2, mz) != mz { vz = 0.; }
        }
    }
    let motion = world.player_extra.entry(conn_id).or_default();
    (motion.vx, motion.vy, motion.vz) = (vx, vy, vz);
}

pub(crate) fn update_player_move(
    conn_id: u64,
    pos: Option<(f64, f64, f64)>,
    rot: Option<(f32, f32)>,
    on_ground: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    // Vanilla `NetHandlerPlayServer.processPlayer` (`NetHandlerPlayServer.java:282-285`):
    // kick immediately on `|x| > 3.0E7 || |z| > 3.0E7` ("Illegal position").
    if let Some((x, _, z)) = pos
        && (!x.is_finite() || !z.is_finite() || x.abs() > 3.0e7 || z.abs() > 3.0e7)
    {
        if let Some(p) = players.get(&conn_id) {
            let _ = p.tx.send(WriterCmd::DisconnectAndClose(pkt_disconnect(
                r#"{"text":"Illegal position"}"#,
            )));
        }
        disconnect_player_cleanup(conn_id, world, players, None);
        return;
    }

    let mut fall_damage_to_apply: Option<(f32, u16, f64, f64, f64, i32)> = None;
    let mut fall_dust_particle: Option<(i32, f64, f64, f64, i32, i32)> = None;
    let mut portal_trigger: Option<u16> = None;
    let mut water_sound: Option<(i32, &'static str, f64, f64, f64, f32, f32)> = None;
    let mut trampled_farmland: Option<(i32, BlockPos)> = None;
    let mut lit_redstone_ore: Option<(i32, BlockPos)> = None;
    let world_key = (world as *const ServerWorld) as usize;

    {
        let Some(p) = players.get_mut(&conn_id) else {
            return;
        };
        if p.is_dead {
            return;
        }
        world.player_extra.entry(conn_id).or_default().pending_attack_equipment = None;
        // Exact vanilla `NetHandlerPlayServer.processPlayer` (`NetHandlerPlayServer.java:257-263`):
        // while sleeping, only rotation updates are accepted; position stays pinned to bed!
        if p.sleeping {
            if let Some((yaw, pitch)) = rot
                && yaw.is_finite()
                && pitch.is_finite()
            {
                p.yaw = yaw;
                p.pitch = pitch;
            }
            return;
        }
        let dimension = p.dimension;
        if let Some((yaw, pitch)) = rot
            && yaw.is_finite()
            && pitch.is_finite()
        {
            p.yaw = yaw;
            p.pitch = pitch;
        }

        advance_server_motion(conn_id, p, pos, on_ground, world);
        let old_x = p.x;
        let old_y = p.y;
        let old_z = p.z;
        let was_on_ground = p.on_ground;
        let mut moved_horiz = 0.0f64;
        let mut moved_3d = 0.0f64;
        if let Some((x, y, z)) = pos
            && x.is_finite()
            && y.is_finite()
            && z.is_finite()
        {
            let dx = x - p.x;
            let dy = y - p.y;
            let dz = z - p.z;
            let horiz_dist = (dx * dx + dz * dz).sqrt();
            let dist_3d = (dx * dx + dy * dy + dz * dz).sqrt();
            let dist_cm = (horiz_dist * 100.0).round() as i32;
            if dist_cm > 0 && dist_cm < 10_000 {
                p.walk_cm = p.walk_cm.saturating_add(dist_cm);
                moved_horiz = horiz_dist;
                moved_3d = dist_3d;
            } else if dist_3d > 0.0 && dist_3d < 100.0 {
                // Vertical-only movement (e.g. diving straight down/up in water) still counts for 3D underwater exhaustion.
                moved_3d = dist_3d;
            }
            p.x = x;
            p.y = y;
            p.z = z;

            let new_chunk = ChunkPos::new((x.floor() as i32) >> 4, (z.floor() as i32) >> 4);
            if new_chunk != p.last_chunk {
                p.last_chunk = new_chunk;
                let unloads = p.enqueue_chunks_around(new_chunk);
                for (cx, cz) in unloads {
                    p.send(pkt_chunk_unload(cx, cz));
                }
                // Immediately send a few closest newly entered chunks in vanilla `0x26 MapChunkBulk` batches.
                send_pending_chunk_batch(p, world, dimension, 8, false, true);
            }
        }

        let feet_pos = BlockPos::new(p.x.floor() as i32, p.y.floor() as i32, p.z.floor() as i32);
        let feet_id = world.get_block_in_dim(dimension, feet_pos) >> 4;
        let (aabb_water, aabb_cobweb, aabb_lava) =
            check_player_fall_aabb(world, dimension, p.x, p.y, p.z);
        let on_ladder = matches!(feet_id, 65 | 106);
        let eye_in_water = is_eye_in_water_in_dim(dimension, p.x, p.y + p.eye_height(), p.z, world);
        if p.gamemode != 3 {
            let in_water = aabb_water;
            // Exact vanilla 1.8.9 `EntityPlayer.addMovementStat` (`EntityPlayer.java:1246-1286`) + `EntityPlayer.jump`:
            // - Riding vehicle: 0 exhaustion
            // - Eye submerged (`isInsideOfMaterial(water)`): 0.015 * round(dist_3d * 100) * 0.01
            // - Feet/body in water (`isInWater`): 0.015 * round(horiz_dist * 100) * 0.01 (2D horizontal!)
            // - On ladder/vine (`isOnLadder`): 0 exhaustion
            // - On ground: 0.099999994 (sprint) / 0.01 (walk) * round(horiz_dist * 100) * 0.01
            // - Real jump (ground -> air with jump-like upward dy, excluding stairs/knockback/pistons): +0.2 / +0.8 sprint!
            if (p.gamemode == 0 || p.gamemode == 2) && p.riding_entity_id.is_none() {
                if eye_in_water && moved_3d > 0.0 {
                    let cm = (moved_3d * 100.0).round() as i32;
                    if cm > 0 {
                        p.add_exhaustion(0.015_f32 * (cm as f32) * 0.01_f32);
                    }
                } else if in_water && moved_horiz > 0.0 {
                    let cm = (moved_horiz * 100.0).round() as i32;
                    if cm > 0 {
                        p.add_exhaustion(0.015_f32 * (cm as f32) * 0.01_f32);
                    }
                } else if !on_ladder && on_ground && moved_horiz > 0.0 {
                    let cm = (moved_horiz * 100.0).round() as i32;
                    if cm > 0 {
                        let mult = if p.is_sprinting { 0.099999994_f32 } else { 0.01_f32 };
                        p.add_exhaustion(mult * (cm as f32) * 0.01_f32);
                    }
                }
                let dy_move = p.y - old_y;
                // Jump impulse is 0.42 (+ 0.1 * (amp + 1) with Jump Boost). Checking `dy >= 0.35 && dy <= 1.2`
                // while `!on_ground && was_on_ground && !in_water && !on_ladder` and not just knocked back
                // cleanly excludes stairs (`on_ground == true`), tiny bumps, knockback, and piston shoves.
                if !in_water
                    && !on_ladder
                    && was_on_ground
                    && !on_ground
                    && p.hurt_resistant_ticks < 18
                    && (0.35..=1.2).contains(&dy_move)
                {
                    p.add_exhaustion(if p.is_sprinting { 0.8 } else { 0.2 });
                }
            }
            let (old_in_water, _, _) = check_player_fall_aabb(world, dimension, old_x, old_y, old_z);
            let move_dist = ((p.x - old_x).powi(2) + (p.y - old_y).powi(2) + (p.z - old_z).powi(2))
                .sqrt()
                .min(5.0);
            let world_age = world.world_age;
            let mut play_kind: Option<(&'static str, f32)> = None;
            PLAYER_SWIM_STATES.with(|cell| {
                let mut map = cell.borrow_mut();
                let st = map.entry((world_key, conn_id)).or_insert(PlayerSwimState {
                    was_in_water: old_in_water,
                    swim_dist: 0.0,
                    last_swim_tick: world_age.saturating_sub(10),
                });
                if !st.was_in_water && in_water {
                    let vol = (0.25 + move_dist as f32 * 0.4).clamp(0.25, 1.0);
                    play_kind = Some(("game.player.swim.splash", vol));
                    st.swim_dist = 0.0;
                    st.last_swim_tick = world_age;
                } else if in_water && pos.is_some() && move_dist > 0.02 {
                    st.swim_dist += move_dist;
                    if st.swim_dist >= 1.2 && world_age.saturating_sub(st.last_swim_tick) >= 6 {
                        let vol = (move_dist as f32 * 0.35).clamp(0.15, 0.5);
                        play_kind = Some(("game.player.swim", vol));
                        st.swim_dist = 0.0;
                        st.last_swim_tick = world_age;
                    }
                } else if !in_water {
                    st.swim_dist = 0.0;
                }
                st.was_in_water = in_water;
            });
            if let Some((snd, vol)) = play_kind {
                let pitch = 1.0 + (world.rng.next_float() - world.rng.next_float()) * 0.4;
                water_sound = Some((dimension, snd, p.x, p.y, p.z, vol, pitch));
            }
        }
        if p.portal_cooldown == 0 {
            if feet_id == 119 || (feet_id == 90 && p.gamemode == 1) {
                portal_trigger = Some(feet_id);
            }
        } else if feet_id == 90 {
            // Keep arrival portal cooldown refreshed while standing inside block `90` (`Entity.setPortal`).
            p.portal_cooldown = 10;
        }
        let resets_fall = aabb_water || aabb_cobweb || on_ladder || p.is_flying || p.gamemode == 1 || p.gamemode == 3;

        // Vanilla `BlockRedstoneOre.onEntityCollidedWithBlock` (`BlockRedstoneOre.java:41-44`):
        // stepping on unlit (`73`) or lit (`74`) Redstone Ore activates it (6-face REDSTONE particles + `73 -> 74`).
        if pos.is_some() && p.gamemode != 3 {
            let step_below = BlockPos::new(
                p.x.floor() as i32,
                (p.y - 0.2).floor() as i32,
                p.z.floor() as i32,
            );
            if (0..256).contains(&step_below.y)
                && matches!(world.get_block_in_dim(dimension, step_below) >> 4, 73 | 74)
            {
                lit_redstone_ore = Some((dimension, step_below));
            }
        }

        if resets_fall {
            p.fall_distance = 0.0;
        } else {
            if aabb_lava {
                p.fall_distance *= 0.5;
            }
            let dy = p.y - old_y;
            // Exact vanilla `Entity.updateFallState` (`Entity.java:674-688`):
            // when `on_ground`, apply damage for already-accumulated `fall_distance` and reset to 0;
            // ONLY accumulate `-dy` in the `else` branch (`!on_ground`)!
            if on_ground {
                if p.fall_distance > 0.0 {
                    let below_pos = BlockPos::new(
                        p.x.floor() as i32,
                        (p.y - 0.2).floor() as i32,
                        p.z.floor() as i32,
                    );
                    let below_state = world.get_block_in_dim(dimension, below_pos);
                    let below_id = below_state >> 4;
                    let below_meta = below_state & 0x0F;
                    // Exact vanilla `EntityLivingBase.updateFallState` (`EntityLivingBase.java:154-168`):
                    // high falls `> 3.0F` spawn `BLOCK_DUST` (`38`) particles server-side!
                    if p.fall_distance > 3.0 && below_id != 0 {
                        let f_ceil = (p.fall_distance - 3.0).ceil();
                        let scale = (f64::from((0.2_f32 + f_ceil / 15.0_f32).min(10.0_f32))).min(2.5);
                        let dust_count = (150.0 * scale) as i32;
                        let packed = i32::from(below_id & 0x0FFF) | (i32::from(below_meta & 0x0F) << 12);
                        if dust_count > 0 {
                            fall_dust_particle = Some((dimension, p.x, p.y, p.z, dust_count, packed));
                        }
                    }
                    // Vanilla `BlockFarmland.onFallenUpon` (`BlockFarmland.java:58-70`):
                    // landing on Farmland (`60`) with `fall_distance > 0.5` reverts it to Dirt (`3`)
                    // when `rand.nextFloat() < fall_distance - 0.5`!
                    if below_id == 60
                        && p.fall_distance > 0.5
                        && world.rng.next_float() < (p.fall_distance - 0.5)
                    {
                        trampled_farmland = Some((dimension, below_pos));
                    }
                    // Vanilla 1.8.9 `FallLandingSurface` (Note: Hay Bale `170` is `Solid` in 1.8.9;
                    // 80% reduction was only added in 1.9).
                    let surface = match (feet_id, below_id) {
                        (8 | 9, _) | (_, 8 | 9) => FallLandingSurface::Water,
                        (30, _) | (_, 30) => FallLandingSurface::Cobweb,
                        (_, 165) => FallLandingSurface::SlimeBlock,
                        _ => FallLandingSurface::Solid,
                    };
                    // Vanilla `EntityLivingBase.fall`: amplifier is signed byte (`i8`), so amp 128..=255 wraps negative!
                    let jump_boost_amp = p.effects.get(&8).map(|e| i32::from(e.amplifier as i8));
                    let allow_flying = p.is_flying || p.gamemode == 1 || p.gamemode == 3;
                    let raw = compute_fall_damage(
                        p.fall_distance,
                        jump_boost_amp,
                        surface,
                        p.is_sneaking,
                        allow_flying,
                    );
                    if raw > 0.0 {
                        fall_damage_to_apply = Some((raw, below_id, p.x, p.y, p.z, dimension));
                    }
                    p.fall_distance = 0.0;
                }
            } else if dy < 0.0 {
                p.fall_distance += (-dy) as f32;
            }
        }
        p.on_ground = on_ground;
    }

    if let Some((rdim, rpos)) = lit_redstone_ore {
        activate_redstone_ore_in_dim(rdim, rpos, world, players);
    }

    if let Some((fdim, fpos)) = trampled_farmland {
        world.set_block_in_dim(fdim, fpos, block_states::DIRT);
        broadcast_dim(players, fdim, &pkt_block_change(fpos, block_states::DIRT));
        on_block_changed_in_dim(fdim, fpos, world, players, next_entity_id);
    }

    if let Some((wdim, snd, wx, wy, wz, vol, pitch)) = water_sound {
        broadcast_sound_near_except(players, wdim, conn_id, snd, wx, wy, wz, vol, pitch);
    }

    // Broadcast player position & head look to other LAN players in the same dimension (K-P1-7).
    if players.len() > 1
        && (pos.is_some() || rot.is_some())
        && let Some(p) = players.get(&conn_id)
        && !p.is_dead
    {
        let dimension = p.dimension;
        let tp = pkt_entity_teleport(p.entity_id, p.x, p.y, p.z, p.yaw, p.pitch, p.on_ground);
        let head = pkt_entity_head_look(p.entity_id, p.yaw);
        broadcast_dim_except(players, dimension, conn_id, &tp);
        broadcast_dim_except(players, dimension, conn_id, &head);
    }

    if let Some(portal_bid) = portal_trigger {
        handle_player_portal_teleport(conn_id, portal_bid, world, players, next_entity_id);
        return;
    }

    if let Some((ddim, dx, dy, dz, dust_count, packed)) = fall_dust_particle {
        broadcast_dim(
            players,
            ddim,
            &pkt_particles(
                38, // BLOCK_DUST
                false,
                dx as f32,
                dy as f32,
                dz as f32,
                0.0,
                0.0,
                0.0,
                0.15000000596046448,
                dust_count,
                &[packed],
            ),
        );
    }

    if let Some((raw_dmg, below_id, fx, fy, fz, fdim)) = fall_damage_to_apply {
        damage_player(
            conn_id,
            raw_dmg,
            DamageSourceKind::Fall,
            "fell from a high place",
            false,
            world,
            players,
            next_entity_id,
        );
        // Exact vanilla `EntityLivingBase.fall` (`EntityLivingBase.java:826-829`):
        // broadcast landing block step sound (`vol * 0.5, freq * 0.75`) to nearby players!
        if below_id != 0
            && let Some(g) = valkyria_world::world_events::block_sound_type(below_id)
        {
            broadcast_sound_near_except(
                players,
                fdim,
                conn_id,
                g.step_sound(),
                fx,
                fy,
                fz,
                g.volume() * 0.5,
                g.frequency() * 0.75,
            );
        }
    }

    // Re-evaluate weighted pressure plates & tripwire hooks immediately on player movement!
    if !world.weighted_plates.is_empty() || !world.tripwire_hooks.is_empty() {
        tick_redstone_sensors(world, players, next_entity_id);
    }
}
