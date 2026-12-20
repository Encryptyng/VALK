use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use valkyria_core::BlockPos;
use valkyria_nbt::ItemStack;
use valkyria_region::anvil_writer::load_player_dat;

use super::chunk_sync::{McaEntitySnapshot, sync_newly_imported_mca_entities};
use super::movement::{PLAYER_PENDING_TX, PLAYER_RESOURCE_PACK_STATUS, PLAYER_SWIM_STATES};
use crate::*;

// ============================================================================
// Main 20 TPS Integrated Server Loop
// ============================================================================

/// Finish held items before potion, hazard and hunger ticks (EntityPlayer.onUpdate).
/// The last swallow of milk can remove an effect due to hurt the player this tick.
pub(crate) fn tick_player_survival(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
) {
    tick_player_item_use(world, players, next_entity_id);
    tick_player_vitals(world, players, next_entity_id);
}

/// Advance a single unpaused vanilla 1.8.9 server simulation tick (20 TPS step) synchronously.
///
/// Shared by both [`run_server_loop`] (real-time 50ms TCP loop) and
/// [`crate::direct_harness::DirectServerHarness`] (zero-TCP, zero-sleep deterministic lockstep).
pub(crate) fn step_world_tick(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
    shared: &Arc<SharedServerState>,
    lan_ctx: &LanPublishCtx,
) {
    world.world_age += 1;
    if world.gamerules.do_daylight_cycle {
        world.time_of_day += 1;
    }
    let new_ticks = shared.tick_count.fetch_add(1, Ordering::AcqRel) + 1;
    shared.world_age.store(world.world_age, Ordering::Release);
    shared
        .world_time
        .store(world.time_of_day, Ordering::Release);

    for player in players.values_mut() {
        player.ticks_played += 1;
        if !player.is_dead {
            player.add_stat("stat.timeSinceDeath", 1);
        }
    }

    // Accumulate vanilla per-chunk `Level.InhabitedTime` for every unique chunk occupied by a player.
    if players.len() == 1 {
        if let Some(player) = players.values().next() {
            let dim_i8 = match player.dimension {
                -1 => -1i8,
                1 => 1i8,
                _ => 0i8,
            };
            let key = (
                dim_i8,
                (player.x.floor() as i32) >> 4,
                (player.z.floor() as i32) >> 4,
            );
            *world.chunk_inhabited_time.entry(key).or_insert(0) += 1;
            world.dirty_inhabited_chunks.insert(key);
        }
    } else if !players.is_empty() {
        let mut occupied_chunks: HashSet<(i8, i32, i32)> = HashSet::with_capacity(players.len());
        for player in players.values() {
            let dim_i8 = match player.dimension {
                -1 => -1i8,
                1 => 1i8,
                _ => 0i8,
            };
            occupied_chunks.insert((
                dim_i8,
                (player.x.floor() as i32) >> 4,
                (player.z.floor() as i32) >> 4,
            ));
        }
        for key in occupied_chunks {
            *world.chunk_inhabited_time.entry(key).or_insert(0) += 1;
            world.dirty_inhabited_chunks.insert(key);
        }
    }

    // Natural Overworld weather timer progression (`World.updateWeather()`).
    tick_weather(world, players, next_entity_id);
    // Advance live WorldBorder size interpolation (50ms per tick).
    world.world_border.tick();

    // Simulate survival vitals, sleep timer & morning wake, mobs, projectiles, dropped items, XP orbs,
    // furnaces, brewing stands, hoppers, beacons, random block ticks, vehicles,
    // fishing hooks, primed TNT, fluid spread, scheduled block updates, and eating.
    tick_player_survival(world, players, next_entity_id);
    tick_player_sleeping(world, players);
    tick_cave_ambience(world, players);
    tick_mob_spawning(world, players, next_entity_id);
    tick_mob_spawners(world, players, next_entity_id);
    tick_mobs(world, players, next_entity_id);
    {
        let mut vc = std::mem::take(&mut world.village_collection);
        vc.tick(world, players, next_entity_id);
        world.village_collection = vc;
    }
    world.player_last_hurt_by_mob.retain(|_, (_, t)| {
        *t = t.saturating_sub(1);
        *t > 0
    });
    world.player_last_attacked_mob.retain(|_, (_, t)| {
        *t = t.saturating_sub(1);
        *t > 0
    });
    for extra in world.player_extra.values_mut() {
        if let Some((killer, rem)) = extra.last_attacker_player {
            let next = rem.saturating_sub(1);
            extra.last_attacker_player = (next > 0).then_some((killer, next));
        }
    }
    tick_projectiles(world, players, next_entity_id);
    tick_falling_blocks(world, players, next_entity_id);
    tick_dropped_items(world, players);
    tick_xp_orbs(world, players);
    tick_furnaces(world, players);
    tick_brewing(world, players);
    tick_hoppers(world, players);
    tick_beacons(world, players);
    tick_random_blocks(world, players, next_entity_id);
    tick_vehicles(world, players, next_entity_id);
    tick_hanging_entities(world, players, next_entity_id);
    tick_ender_crystals(world, players);
    tick_maps(world, players);
    tick_fishing_hooks(world, players, next_entity_id);
    tick_primed_tnt(world, players, next_entity_id);
    tick_fluid_queue(world, players, next_entity_id);
    tick_scheduled_updates(world, players, next_entity_id);
    tick_moving_pistons(world, players, next_entity_id);
    tick_redstone_sensors(world, players, next_entity_id);
    if new_ticks.is_multiple_of(20) {
        tick_daylight_detectors(world, players, next_entity_id);
    }
    drain_pending_command_blocks(world, players, next_entity_id, shared, lan_ctx);

    // Broadcast S03TimeUpdate every 20 ticks (1 second, matching vanilla MinecraftServer).
    if new_ticks.is_multiple_of(20) {
        let time_pkt = pkt_time_update_with_cycle(
            world.world_age,
            world.time_of_day,
            world.gamerules.do_daylight_cycle,
        );
        broadcast_all(players, &time_pkt);
    }

    // Broadcast S38PacketPlayerListItem(UPDATE_LATENCY) every 600 ticks (30s, `ServerConfigurationManager.java:498-501`).
    if !players.is_empty() && new_ticks.is_multiple_of(600) {
        let entries: Vec<([u8; 16], i32)> = players
            .values()
            .map(|p| (p.uuid_bytes, p.ping_ms))
            .collect();
        let refs: Vec<(&[u8; 16], i32)> = entries.iter().map(|(u, ping)| (u, *ping)).collect();
        broadcast_all(players, &pkt_player_list_latency(&refs));
    }

    // Flush deduplicated chunk light & border BFS updates once per tick.
    world.flush_dirty_light_chunks();

    // Unload distant server chunks every 200 ticks (10s) when players are online.
    if !players.is_empty() && new_ticks.is_multiple_of(200) {
        let mut active_chunks_per_dim: HashMap<i32, HashSet<(i32, i32)>> = HashMap::new();
        for p in players.values() {
            let entry = active_chunks_per_dim.entry(p.dimension).or_default();
            entry.extend(p.loaded_chunks.iter().copied());
            entry.extend(p.pending_chunks.iter().copied());
            entry.insert((
                (p.x.floor() as i32).div_euclid(16),
                (p.z.floor() as i32).div_euclid(16),
            ));
        }
        world.unload_distant_chunks(&active_chunks_per_dim);
    }

    // Periodic world & player auto-save every 600 ticks (30s) when save_dir is configured.
    if world.save_dir.is_some() && new_ticks.is_multiple_of(AUTO_SAVE_INTERVAL_TICKS) {
        save_world_state(world, players, None);
    }
}

pub(crate) fn run_server_loop(
    config: IntegratedServerConfig,
    chunk_provider: Arc<dyn ChunkProvider>,
    save_dir: Option<PathBuf>,
    shared: Arc<SharedServerState>,
    event_rx: mpsc::Receiver<ServerEvent>,
    lan_ctx: LanPublishCtx,
) {
    let mut world = ServerWorld::new(config, chunk_provider, save_dir);
    world.access_control = Arc::clone(&shared.access_control);
    shared.world_age.store(world.world_age, Ordering::Release);
    shared
        .world_time
        .store(world.time_of_day, Ordering::Release);
    if let Ok(mut motd) = shared.motd.lock() {
        *motd = world.config.world_name.clone();
    }

    let mut players: HashMap<u64, ConnectedPlayer> = HashMap::new();
    let mut next_entity_id: i32 = (world.max_loaded_entity_id() + 1).max(1);
    let mut keep_alive_counter: i32 = 1;
    let mut last_keep_alive_tick: u64 = 0;
    let mut loop_tick: u64 = 0;
    let mut was_paused = world.config.paused;

    let mut next_tick_at = Instant::now() + SERVER_TICK_DURATION;

    while shared.running.load(Ordering::Acquire) {
        // Drain all available network / control events until next 50ms tick deadline.
        let mut should_stop = false;
        loop {
            let now = Instant::now();
            let timeout = next_tick_at.saturating_duration_since(now);
            if timeout.is_zero() {
                break;
            }
            match event_rx.recv_timeout(timeout) {
                Ok(ev) => {
                    if !handle_server_event(
                        ev,
                        &mut world,
                        &mut players,
                        &mut next_entity_id,
                        &shared,
                        &lan_ctx,
                    ) {
                        should_stop = true;
                        break;
                    }
                    drain_pending_command_blocks(
                        &mut world,
                        &mut players,
                        &mut next_entity_id,
                        &shared,
                        &lan_ctx,
                    );
                }
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    should_stop = true;
                    break;
                }
            }
        }
        if should_stop || !shared.running.load(Ordering::Acquire) {
            break;
        }

        // Also drain any events that arrived right at the tick boundary.
        while let Ok(ev) = event_rx.try_recv() {
            if !handle_server_event(
                ev,
                &mut world,
                &mut players,
                &mut next_entity_id,
                &shared,
                &lan_ctx,
            ) {
                should_stop = true;
                break;
            }
            drain_pending_command_blocks(
                &mut world,
                &mut players,
                &mut next_entity_id,
                &shared,
                &lan_ctx,
            );
        }
        if should_stop || !shared.running.load(Ordering::Acquire) {
            break;
        }

        loop_tick += 1;
        let is_paused = shared.paused.load(Ordering::Acquire);
        // Exact vanilla `IntegratedServer.tick` (`IntegratedServer.java:135-139`):
        // immediately persist players & chunks on transitioning `!isGamePaused -> isGamePaused` (Esc menu)!
        if !was_paused && is_paused {
            save_world_state(&mut world, &players, None);
        }
        was_paused = is_paused;

        // Advance world time & simulation only when NOT paused (vanilla Esc singleplayer pause).
        if !is_paused {
            step_world_tick(
                &mut world,
                &mut players,
                &mut next_entity_id,
                &shared,
                &lan_ctx,
            );
        }

        // Stream pending chunk rings to players (up to 16 chunks per tick per player).
        stream_pending_chunks(&mut world, &mut players, 16);

        // KeepAlive every 40 loop ticks (~2s, matching NetHandlerPlayServer.java:129),
        // even while paused so the local TCP client never times out on the pause screen.
        if loop_tick.saturating_sub(last_keep_alive_tick) >= 40 {
            last_keep_alive_tick = loop_tick;
            keep_alive_counter = keep_alive_counter.wrapping_add(1).max(1);
            let ka_id = keep_alive_counter;
            let ka_pkt = pkt_keep_alive(ka_id);
            let now = Instant::now();
            for player in players.values_mut() {
                if !player.keep_alive_pending {
                    player.keep_alive_pending = true;
                    player.last_keep_alive_ack_tick = loop_tick;
                }
                player.last_keep_alive_id = ka_id;
                player.last_keep_alive_sent = now;
                player.send(ka_pkt.clone());
            }
        }

        // Disconnect unresponsive players after 600 unpaused ticks (30s) without a KeepAlive response.
        check_keep_alive_timeouts(loop_tick, is_paused, &mut world, &mut players, &shared);

        // Schedule next 50ms tick without accumulating runaway drift.
        let now = Instant::now();
        next_tick_at += SERVER_TICK_DURATION;
        if next_tick_at + Duration::from_millis(250) < now {
            next_tick_at = now + SERVER_TICK_DURATION;
        }
    }

    // Persist world & connected players before shutting down.
    save_world_state(&mut world, &players, None);

    // Graceful shutdown: notify all connected players with S40Disconnect and close writers.
    let disc = pkt_disconnect(r#"{"text":"Server closed"}"#);
    for (_, player) in players.drain() {
        let _ = player.tx.send(WriterCmd::DisconnectAndClose(disc.clone()));
    }
    sync_player_snapshot(&players, &shared);
    shared.running.store(false, Ordering::Release);
}

/// Disconnect players whose pending KeepAlive has gone unacknowledged for `>= 600` unpaused ticks (30s).
pub(crate) fn check_keep_alive_timeouts(
    current_tick: u64,
    is_paused: bool,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    shared: &SharedServerState,
) {
    if is_paused {
        return;
    }
    let timed_out: Vec<u64> = players
        .values()
        .filter(|p| {
            p.keep_alive_pending
                && current_tick.saturating_sub(p.last_keep_alive_ack_tick) >= 600
        })
        .map(|p| p.conn_id)
        .collect();
    if timed_out.is_empty() {
        return;
    }
    let disc = pkt_disconnect(r#"{"translate":"disconnect.timeout"}"#);
    for cid in timed_out {
        if let Some(p) = players.get(&cid) {
            let _ = p.tx.send(WriterCmd::DisconnectAndClose(disc.clone()));
        }
        disconnect_player_cleanup(cid, world, players, Some(shared));
    }
}

/// Cleanly remove a disconnecting/kicked player, releasing beds, open windows, ridden vehicles/mobs,
/// persisting player state, and broadcasting `S13 DestroyEntities` + `S38 REMOVE_PLAYER` + leave chat.
pub(crate) fn disconnect_player_cleanup(
    conn_id: u64,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    shared: Option<&SharedServerState>,
) {
    let world_key = (world as *const ServerWorld) as usize;
    PLAYER_SWIM_STATES.with(|cell| {
        cell.borrow_mut().remove(&(world_key, conn_id));
    });
    PLAYER_PENDING_TX.with(|cell| {
        cell.borrow_mut().remove(&(world_key, conn_id));
    });
    PLAYER_RESOURCE_PACK_STATUS.with(|cell| {
        cell.borrow_mut().remove(&(world_key, conn_id));
    });
    // Release any vehicle or mob mount whose rider was `conn_id`!
    for v in &mut world.vehicles {
        if v.rider_conn_id == Some(conn_id) {
            v.rider_conn_id = None;
        }
    }
    for m in &mut world.mobs {
        if m.rider_conn_id == Some(conn_id) {
            m.rider_conn_id = None;
        }
    }
    if let Some(mut removed) = players.remove(&conn_id) {
        // Exact vanilla `NetHandlerPlayServer.onDisconnect` -> `EntityPlayerMP.mountEntityAndWakeUp`
        // (`EntityPlayerMP.java:729-737`): clear bed occupied bit and move saved pos to safe exit!
        if removed.sleeping
            && let Some(bpos) = removed.sleep_bed_pos.take()
        {
            removed.sleeping = false;
            removed.sleep_timer = 0;
            let block_state = world.get_block_in_dim(removed.dimension, bpos);
            if (block_state >> 4) == 26 {
                if (block_state & 4) != 0 {
                    world.set_block_in_dim(removed.dimension, bpos, block_state & !4);
                }
                let exit = if removed.dimension == 0 {
                    find_safe_bed_respawn(bpos, world)
                        .unwrap_or_else(|| BlockPos::new(bpos.x, bpos.y + 1, bpos.z))
                } else {
                    BlockPos::new(bpos.x, bpos.y + 1, bpos.z)
                };
                removed.x = f64::from(exit.x) + 0.5;
                removed.y = f64::from(exit.y) + 0.1;
                removed.z = f64::from(exit.z) + 0.5;
            }
        }
        if removed.counted_as_chest_viewer
            && let Some(ref win) = removed.open_window
        {
            notify_chest_window_closed(win, world, players);
        }
        // Exact vanilla `ServerConfigurationManager.playerLoggedOut` (`ServerConfigurationManager.java:281`):
        // increment `stat.leaveGame` BEFORE saving player stats & world state!
        removed.add_stat("stat.leaveGame", 1);
        // Persist chunks, level.dat, and disconnecting player state (including player_extra
        // absorption & motion!) BEFORE removing `player_extra`.
        save_world_state(world, players, Some(&removed));
        world.player_extra.remove(&conn_id);
        if let Some(sh) = shared {
            sync_player_snapshot(players, sh);
        }
        broadcast_dim(
            players,
            removed.dimension,
            &pkt_destroy_entities(&[removed.entity_id]),
        );
        let remove_pkt = pkt_player_list_remove(&removed.uuid_bytes);
        broadcast_all(players, &remove_pkt);
        let left_msg = pkt_chat_text(
            &format!("{} left the game", removed.username),
            Some("yellow"),
            0,
        );
        broadcast_all(players, &left_msg);
    } else {
        world.player_extra.remove(&conn_id);
    }
}

/// Snapshot of another player in a target dimension for `S0C` + `S04` + `DW 9/10` sync.
pub(crate) struct OtherPlayerSyncInfo {
    pub(crate) conn_id: u64,
    pub(crate) entity_id: i32,
    pub(crate) uuid_bytes: [u8; 16],
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) z: f64,
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    pub(crate) held_id: i16,
    pub(crate) health: f32,
    pub(crate) equipment: [Option<ItemStack>; 5],
    pub(crate) arrow_count: u8,
    pub(crate) skin_parts: u8,
}

pub(crate) fn collect_dim_other_players(
    exclude_conn_id: u64,
    target_dim: i32,
    world: &ServerWorld,
    players: &HashMap<u64, ConnectedPlayer>,
) -> Vec<OtherPlayerSyncInfo> {
    players
        .values()
        .filter(|op| op.conn_id != exclude_conn_id && op.dimension == target_dim && !op.is_dead)
        .map(|op| {
            let ac = world
                .player_extra
                .get(&op.conn_id)
                .map(|e| e.arrow_count)
                .unwrap_or(0);
            OtherPlayerSyncInfo {
                conn_id: op.conn_id,
                entity_id: op.entity_id,
                uuid_bytes: op.uuid_bytes,
                x: op.x,
                y: op.y,
                z: op.z,
                yaw: op.yaw,
                pitch: op.pitch,
                held_id: op.held_item().map(|s| s.item_id).unwrap_or(0),
                health: op.health,
                equipment: current_player_equipment(op),
                arrow_count: ac,
                skin_parts: op.skin_parts,
            }
        })
        .collect()
}

/// Complete target-dimension entity & world-state sync sent to `p` after `S07 Respawn`
/// (Respawn, Portal Teleport, and Cross-Dim Spectate).
pub(crate) fn sync_dimension_entities_to_player(
    player: &ConnectedPlayer,
    target_dim: i32,
    other_players: &[OtherPlayerSyncInfo],
    world: &mut ServerWorld,
) {
    // 1. Existing players in `target_dim` (`S0C` + `S04` equipment + `DW 9` arrows + `DW 10` skin parts).
    for o in other_players {
        player.send(pkt_spawn_player(
            o.entity_id,
            &o.uuid_bytes,
            o.x,
            o.y,
            o.z,
            o.yaw,
            o.pitch,
            o.held_id,
            o.health,
        ));
        for (slot_i, eq) in o.equipment.iter().enumerate() {
            if eq.is_some() {
                player.send(pkt_entity_equipment(o.entity_id, slot_i as i16, eq.as_ref()));
            }
        }
        if o.arrow_count > 0 {
            player.send(pkt_entity_metadata_byte(o.entity_id, 9, o.arrow_count));
        }
        player.send(pkt_entity_metadata_byte(o.entity_id, 10, o.skin_parts));
    }
    // 2. Leash knots (`S0E type=77`) BEFORE mobs so `S1B(leash=true)` resolves knot EID!
    for (&(kdim, kpos), &keid) in &world.leash_knots {
        if i32::from(kdim) == target_dim {
            player.send(pkt_spawn_object(
                keid,
                77,
                f64::from(kpos.x) + 0.5,
                f64::from(kpos.y) + 0.5,
                f64::from(kpos.z) + 0.5,
                0.0,
                0.0,
                0,
                0.0,
                0.0,
                0.0,
            ));
        }
    }
    // 3. Mobs + mob-riding-mob `S1B` + player-held leashes `S1B`!
    for mob in &world.mobs {
        if mob.dimension == target_dim {
            send_mob_spawn_to_player(player, mob, world);
        }
    }
    for mob in &world.mobs {
        if mob.dimension == target_dim {
            if let Some(mount_eid) = world
                .mob_extra
                .get(&mob.entity_id)
                .and_then(|e| e.riding_mob_id)
            {
                player.send(pkt_entity_attach(mob.entity_id, mount_eid, false));
            }
            if let Some(holder_cid) = mob.leashed_to_player
                && let Some(holder) = other_players.iter().find(|o| o.conn_id == holder_cid)
            {
                player.send(pkt_entity_attach(mob.entity_id, holder.entity_id, true));
            }
        }
    }
    // 4. Ender Crystals, Dropped Items, XP Orbs, Vehicles (+rider attach), Armor Stands (+equipment),
    //    Item Frames, Paintings, Primed TNT, and Projectiles!
    sync_newly_imported_mca_entities(
        player,
        world,
        target_dim,
        McaEntitySnapshot {
            mobs: world.mobs.len(),
            crystals: 0,
            items: 0,
            orbs: 0,
            vehicles: 0,
            stands: 0,
            item_frames: 0,
            paintings: 0,
            primed_tnts: 0,
            projectiles: 0,
        },
    );
    // 5. Framed map payloads (`S34`)
    sync_framed_maps_to_player(player, target_dim, world);
}

pub(crate) fn handle_server_event(
    event: ServerEvent,
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
    shared: &SharedServerState,
    lan_ctx: &LanPublishCtx,
) -> bool {
    match event {
        ServerEvent::Shutdown => return false,
        ServerEvent::SaveWorld => {
            save_world_state(world, players, None);
        }
        ServerEvent::UpdateLanSettings {
            gamemode,
            allow_cheats,
        } => {
            world.config.gamemode = gamemode & 0x03;
            world.config.allow_cheats = allow_cheats;
        }
        ServerEvent::SetDifficulty(diff) => {
            let clamped = diff.min(3);
            world.config.difficulty = clamped;
            let pkt = pkt_server_difficulty(clamped);
            for p in players.values() {
                p.send(pkt.clone());
            }
        }
        ServerEvent::PlayerJoined {
            conn_id,
            username,
            uuid_str,
            uuid_bytes,
            tx,
        } => {
            // Evict any existing session with the same username or UUID (`ServerConfigurationManager.createPlayerForUser`)!
            let dup_cids: Vec<u64> = players
                .values()
                .filter(|other| {
                    other.uuid_bytes == uuid_bytes || other.username.eq_ignore_ascii_case(&username)
                })
                .map(|other| other.conn_id)
                .collect();
            if !dup_cids.is_empty() {
                let dup_pkt = pkt_disconnect(r#"{"text":"You logged in from another location"}"#);
                for dup_cid in dup_cids {
                    if let Some(old_p) = players.get(&dup_cid) {
                        let _ = old_p.tx.send(WriterCmd::DisconnectAndClose(dup_pkt.clone()));
                    }
                    disconnect_player_cleanup(dup_cid, world, players, Some(shared));
                }
            }

            // Enforce `max_players` (`"The server is full!"`) even if two logins raced simultaneously.
            let max_p = shared.max_players.load(Ordering::Acquire);
            if players.len() >= max_p {
                let _ = tx.send(WriterCmd::DisconnectAndClose(pkt_disconnect(
                    r#"{"text":"The server is full!"}"#,
                )));
                return true;
            }

            let entity_id = *next_entity_id;
            *next_entity_id += 1;

            let spawn = world.spawn_pos;
            let spawn_chunk = spawn.chunk_pos();
            let view_dist = world.config.view_distance.clamp(1, 16);
            let gamemode = world.config.gamemode & 0x03;
            let is_flying = gamemode == 3;
            let cur_tick = shared.tick_count.load(Ordering::Acquire);

            let mut player = ConnectedPlayer {
                conn_id,
                entity_id,
                username: username.clone(),
                uuid_str,
                uuid_bytes,
                tx,
                gamemode,
                dimension: 0,
                portal_cooldown: 0,
                riding_entity_id: None,
                x: f64::from(spawn.x) + 0.5,
                y: f64::from(spawn.y),
                z: f64::from(spawn.z) + 0.5,
                yaw: 0.0,
                pitch: 0.0,
                on_ground: true,
                is_flying,
                is_sneaking: false,
                is_sprinting: false,
                sleeping: false,
                sleep_timer: 0,
                sleep_bed_pos: None,
                last_xp_sound_tick: -100,
                health: 20.0,
                food: 20,
                saturation: 5.0,
                fall_distance: 0.0,
                air_ticks: 300,
                fire_ticks: -20,
                hurt_resistant_ticks: 0,
                food_exhaustion: 0.0,
                food_tick_timer: 0,
                xp_level: 0,
                xp_total: 0,
                xp_bar: 0.0,
                score: 0,
                fly_speed: 0.05,
                walk_speed: 0.1,
                spawn_point: None,
                spawn_forced: false,
                enchant_xp_seed: allocate_enchant_xp_seed(&mut world.rng),
                effects: HashMap::new(),
                is_dead: false,
                held_slot: 0,
                inventory: vec![None; PLAYER_INVENTORY_SLOTS],
                cursor: None,
                drag_mode: None,
                drag_slots: Vec::new(),
                open_window: None,
                counted_as_chest_viewer: false,
                next_window_id: 0,
                ender_chest: vec![None; 27],
                item_use_start_tick: None,
                view_distance: view_dist,
                last_chunk: spawn_chunk,
                loaded_chunks: HashSet::new(),
                pending_chunks: VecDeque::new(),
                ping_ms: 0,
                last_keep_alive_id: 0,
                last_keep_alive_sent: Instant::now(),
                last_rx_tick: cur_tick,
                last_keep_alive_ack_tick: cur_tick,
                keep_alive_pending: false,
                chat_mode: 0,
                skin_parts: 0x7F,
                blocks_broken: 0,
                blocks_placed: 0,
                walk_cm: 0,
                ticks_played: 0,
                stats_mine_block: HashMap::new(),
                stats_use_item: HashMap::new(),
                stats_craft_item: HashMap::new(),
                stats_break_item: HashMap::new(),
                stats_kill_entity: HashMap::new(),
                stats_killed_by: HashMap::new(),
                stats_general: HashMap::new(),
                achievements: HashMap::new(),
            };

            // Restore persisted player state from `playerdata/<uuid>.dat` or `level.dat` (`Data.Player`),
            // plus `EnderItems` and `<save_dir>/stats/<uuid>.json`.
            let mut loaded_extra = PlayerExtraState::default();
            if let Some(ref dir) = world.save_dir {
                if let Ok(Some(saved)) = load_player_dat(dir, &player.uuid_str) {
                    apply_player_save_data_with_extra(&mut player, &saved, Some(&mut loaded_extra));
                } else if let Some(ref saved) = world.level_dat_player {
                    apply_player_save_data_with_extra(&mut player, saved, Some(&mut loaded_extra));
                }
                load_player_ender_items(dir, &player.uuid_str, &mut player.ender_chest);
                load_player_stats_json(dir, &mut player);
            }

            let join_dim = player.dimension;
            let join_chunk = player.last_chunk;

            // Vanilla 1.8.9 join sequence (`ServerConfigurationManager.initializeConnectionToPlayer`).
            let join_gamemode = player.gamemode | if world.hardcore { 0x08 } else { 0 };
            player.send(pkt_join_game(
                entity_id,
                join_gamemode,
                join_dim as i8,
                world.config.difficulty,
                max_p.min(255) as u8,
                world.level_type(),
                world.gamerules.reduced_debug_info,
            ));
            player.send(pkt_brand("vanilla"));
            player.send(pkt_server_difficulty(world.config.difficulty));
            player.send(pkt_spawn_position(spawn));
            player.send(pkt_player_abilities_full(
                player.gamemode,
                player.is_flying,
                player.fly_speed,
                player.walk_speed,
            ));
            player.send(pkt_held_item_change(player.held_slot as i8));
            // Exact vanilla `ServerConfigurationManager.initializeConnectionToPlayer`
            // (`ServerConfigurationManager.java:133-134` -> `StatisticsFile.sendAchievements`):
            // ALWAYS send initial `S37PacketStatistics` with unlocked achievements (even when empty!)
            // so `ClientStatStore` initializes and the first newly earned achievement shows its toast!
            {
                let mut unlocked_ach: Vec<(&str, i32)> = player
                    .achievements
                    .iter()
                    .filter(|&(_, &v)| v > 0)
                    .map(|(k, &v)| (k.as_str(), v))
                    .collect();
                unlocked_ach.sort_by(|a, b| a.0.cmp(b.0));
                player.send(pkt_statistics(&unlocked_ach));
            }
            player.send(pkt_time_update_with_cycle(
                world.world_age,
                world.time_of_day,
                world.gamerules.do_daylight_cycle,
            ));
            let max_hp = player_max_health(&player);
            if max_hp > 20.0 {
                player.send(pkt_entity_max_health(entity_id, f64::from(max_hp)));
            }
            player.send(pkt_player_movement_speed(&player));
            player.send(pkt_update_health(
                player.health,
                player.food,
                player.saturation,
            ));
            if loaded_extra.absorption_amount > 0.0 {
                player.send(pkt_entity_metadata_absorption(
                    entity_id,
                    loaded_extra.absorption_amount,
                ));
            }
            if !player.effects.is_empty() {
                let mut eff_ids: Vec<u8> = player.effects.keys().copied().collect();
                eff_ids.sort_unstable();
                for eff_id in eff_ids {
                    if let Some(eff) = player.effects.get(&eff_id)
                        && eff.duration > 0
                    {
                        player.send(pkt_entity_effect(
                            entity_id,
                            eff_id as i8,
                            eff.amplifier as i8,
                            eff.duration,
                            !eff.show_particles,
                        ));
                    }
                }
            }
            player.send(pkt_set_experience(
                player.xp_bar,
                player.xp_level,
                player.xp_total,
            ));
            player.send(pkt_window_items(0, &player.inventory));

            // Queue chunks around player position and immediately transmit the inner ring (up to 25 chunks)
            // in vanilla 10-column `0x26 MapChunkBulk` batches BEFORE TileEntity packets (`S33`/`S35`)
            // so client chunk storage exists when TE updates arrive!
            let _ = player.enqueue_chunks_around(join_chunk);
            send_pending_chunk_batch(&mut player, world, join_dim, 25, false, false);

            // Sync currently spawned server mobs in the player's dimension (including persisted baby/tame state).
            for mob in &mut world.mobs {
                if mob.owner_uuid.as_deref() == Some(player.uuid_str.as_str()) {
                    mob.owner_conn_id = Some(conn_id);
                }
            }
            let world_ref: &ServerWorld = world;
            // Spawn existing LeashKnots (`S0E type=77`) BEFORE mobs so `S1B(leash=true)` resolves the knot EID!
            for (&(kdim, kpos), &keid) in &world_ref.leash_knots {
                if i32::from(kdim) == join_dim {
                    player.send(pkt_spawn_object(
                        keid,
                        77,
                        f64::from(kpos.x) + 0.5,
                        f64::from(kpos.y) + 0.5,
                        f64::from(kpos.z) + 0.5,
                        0.0,
                        0.0,
                        0,
                        0.0,
                        0.0,
                        0.0,
                    ));
                }
            }
            for mob in &world_ref.mobs {
                if mob.dimension == join_dim {
                    send_mob_spawn_to_player(&player, mob, world_ref);
                }
            }
            for mob in &world_ref.mobs {
                if mob.dimension == join_dim
                    && let Some(mount_eid) = world_ref
                        .mob_extra
                        .get(&mob.entity_id)
                        .and_then(|e| e.riding_mob_id)
                {
                    player.send(pkt_entity_attach(mob.entity_id, mount_eid, false));
                }
            }
            // Sync Ender Crystals, dropped items, XP orbs, vehicles, armor stands, item frames & paintings
            sync_newly_imported_mca_entities(
                &player,
                world,
                join_dim,
                McaEntitySnapshot {
                    mobs: world.mobs.len(),
                    crystals: 0,
                    items: 0,
                    orbs: 0,
                    vehicles: 0,
                    stands: 0,
                    item_frames: 0,
                    paintings: 0,
                    primed_tnts: 0,
                    projectiles: 0,
                },
            );
            // Sync full S34 map packets for any map displayed in an ItemFrame in `join_dim`
            sync_framed_maps_to_player(&player, join_dim, world);
            // Sync TileEntities (`S33` Signs, `S35` CommandBlocks/Beacons/Spawners/Skulls/Pots/Banners)
            // STRICTLY for chunks already in `player.loaded_chunks` (preventing vanilla client
            // `"Unable to locate sign at X, Y, Z"` chat spam; remaining chunks sync as they stream in!).
            for &(lcx, lcz) in &player.loaded_chunks {
                send_chunk_tile_entities(&player, world, join_dim, lcx, lcz);
            }
            player.send(pkt_world_border_initialize_for_dim(&world.world_border, join_dim));
            for obj in world.objectives.values() {
                player.send(pkt_scoreboard_objective(
                    &obj.name,
                    0,
                    Some(&obj.display_name),
                    Some(objective_render_type(&obj.criteria)),
                ));
            }
            for ((entry, obj), &val) in &world.scores {
                player.send(pkt_update_score(entry, 0, obj, val));
            }
            for (slot, obj_opt) in world.display_slots.iter().enumerate() {
                if let Some(obj_name) = obj_opt {
                    player.send(pkt_display_scoreboard(slot as i8, obj_name));
                }
            }
            for (tname, team) in &world.teams {
                let friendly_flags = (if team.friendly_fire { 1 } else { 0 })
                    | (if team.see_friendly_invisibles { 2 } else { 0 });
                let members: Vec<String> = team.members.iter().cloned().collect();
                player.send(pkt_teams(
                    tname,
                    0,
                    Some((
                        &team.display_name,
                        &team.prefix,
                        &team.suffix,
                        friendly_flags,
                        &team.name_tag_visibility,
                        team.color,
                    )),
                    &members,
                ));
            }

            // Sync current weather if not clear (`ServerConfigurationManager.updateTimeAndWeatherForPlayer`).
            if player.dimension == 0 && world.weather != WeatherKind::Clear {
                send_weather_to_player(&player, world.weather);
            }

            // Send S08PlayerPosLook after spawn chunks & TileEntities.
            player.send(pkt_player_pos_look(
                player.x,
                player.y,
                player.z,
                player.yaw,
                player.pitch,
                0,
            ));

            // Initialize PlayerExtraState for fire/flags/air/equipment tracking, preserving loaded
            // `absorption_amount` and `motion` (`vx, vy, vz`).
            let initial_equip = current_player_equipment(&player);
            loaded_extra.synced_air = player.air_ticks;
            loaded_extra.last_sent_equipment = initial_equip.clone();
            world.player_extra.insert(conn_id, loaded_extra);

            // Notify existing players and send full player list to the joining player.
            let new_entry = pkt_player_list_add(&[(
                &player.uuid_bytes,
                &player.username,
                player.gamemode,
                player.ping_ms,
            )]);
            broadcast_all(players, &new_entry);

            let mut all_entries: Vec<(&[u8; 16], &str, u8, i32)> = players
                .values()
                .map(|p| (&p.uuid_bytes, p.username.as_str(), p.gamemode, p.ping_ms))
                .collect();
            all_entries.push((
                &player.uuid_bytes,
                player.username.as_str(),
                player.gamemode,
                player.ping_ms,
            ));
            player.send(pkt_player_list_add(&all_entries));

            // Broadcast S0C SpawnPlayer + S04 EntityEquipment between LAN players in the same dimension!
            let new_held = player.held_item().map(|s| s.item_id).unwrap_or(0);
            let spawn_new_pkt = pkt_spawn_player(
                player.entity_id,
                &player.uuid_bytes,
                player.x,
                player.y,
                player.z,
                player.yaw,
                player.pitch,
                new_held,
                player.health,
            );
            for other in players.values() {
                if other.dimension == join_dim {
                    other.send(spawn_new_pkt.clone());
                    for (slot_i, eq) in initial_equip.iter().enumerate() {
                        if eq.is_some() {
                            other.send(pkt_entity_equipment(
                                player.entity_id,
                                slot_i as i16,
                                eq.as_ref(),
                            ));
                        }
                    }
                    other.send(pkt_entity_metadata_byte(player.entity_id, 10, player.skin_parts));
                    let other_held = other.held_item().map(|s| s.item_id).unwrap_or(0);
                    player.send(pkt_spawn_player(
                        other.entity_id,
                        &other.uuid_bytes,
                        other.x,
                        other.y,
                        other.z,
                        other.yaw,
                        other.pitch,
                        other_held,
                        other.health,
                    ));
                    let other_equip = current_player_equipment(other);
                    for (slot_i, eq) in other_equip.iter().enumerate() {
                        if eq.is_some() {
                            player.send(pkt_entity_equipment(
                                other.entity_id,
                                slot_i as i16,
                                eq.as_ref(),
                            ));
                        }
                    }
                    if let Some(ex) = world.player_extra.get(&other.conn_id)
                        && ex.arrow_count > 0
                    {
                        player.send(pkt_entity_metadata_byte(other.entity_id, 9, ex.arrow_count));
                    }
                    // Sync existing player's `DW 10` (`skin_parts`) to newly joining player!
                    player.send(pkt_entity_metadata_byte(other.entity_id, 10, other.skin_parts));
                }
            }
            // Sync player-held leashes (`S1B leash=true`) after spawning online players in `join_dim`.
            for mob in &world.mobs {
                if mob.dimension == join_dim
                    && let Some(holder_cid) = mob.leashed_to_player
                    && let Some(holder) = players.get(&holder_cid)
                    && holder.dimension == join_dim
                {
                    player.send(pkt_entity_attach(mob.entity_id, holder.entity_id, true));
                }
            }

            players.insert(conn_id, player);
            sync_player_health_scoreboard(conn_id, world, players);
            sync_player_snapshot(players, shared);

            let join_msg = pkt_chat_text(
                &format!("{username} joined the game"),
                Some("yellow"),
                0,
            );
            broadcast_all(players, &join_msg);
        }
        ServerEvent::PlayerDisconnected { conn_id } => {
            disconnect_player_cleanup(conn_id, world, players, Some(shared));
        }
        ServerEvent::PacketReceived { conn_id, packet } => {
            handle_client_packet(conn_id, packet, world, players, next_entity_id, shared, lan_ctx);
        }
    }
    true
}

pub(crate) fn drain_pending_command_blocks(
    world: &mut ServerWorld,
    players: &mut HashMap<u64, ConnectedPlayer>,
    next_entity_id: &mut i32,
    shared: &SharedServerState,
    lan_ctx: &LanPublishCtx,
) {
    let mut executed = 0usize;
    while executed < 16 {
        let Some((dim, pos, cmd)) = world.pending_command_blocks.pop_front() else {
            break;
        };
        let trimmed = cmd.trim().trim_start_matches('/');
        if !trimmed.is_empty() {
            world.last_command_success_count = 0;
            execute_command_at(
                0,
                trimmed,
                Some((
                    f64::from(pos.x) + 0.5,
                    f64::from(pos.y) + 0.5,
                    f64::from(pos.z) + 0.5,
                )),
                i32::from(dim),
                true,
                0,
                world,
                players,
                next_entity_id,
                shared,
                lan_ctx,
            );
            let track_out = world
                .command_blocks
                .get(&(dim, pos))
                .map(|(_, t)| *t)
                .unwrap_or(true);
            let last_output = if track_out {
                format!(
                    r#"{{"text":"Executed /{} (success={})"}}"#,
                    escape_json_str(trimmed),
                    world.last_command_success_count
                )
            } else {
                String::new()
            };
            world
                .command_block_meta
                .insert((dim, pos), (world.last_command_success_count, last_output));
            apply_command_block_stats(i32::from(dim), pos, world, players);
            world.mark_chunk_dirty_at(dim, pos);
            update_comparators_around_in_dim(i32::from(dim), pos, world, players);
        } else {
            // Exact vanilla `CommandBlockLogic.trigger` (`CommandBlockLogic.java:91-92`):
            // triggering an empty command block resets `SuccessCount` to `0` & clears `LastOutput`.
            world
                .command_block_meta
                .insert((dim, pos), (0, String::new()));
            world.mark_chunk_dirty_at(dim, pos);
            update_comparators_around_in_dim(i32::from(dim), pos, world, players);
        }
        executed += 1;
    }
    // Drain queued `EntityMinecartCommandBlock.onActivatorRailPass` executions (`EntityMinecartCommandBlock.java:99-104`).
    let mut cart_executed = 0usize;
    while cart_executed < 16 {
        let Some((veid, dim, pos, cmd)) = world.pending_minecart_commands.pop_front() else {
            break;
        };
        let trimmed = cmd.trim().trim_start_matches('/');
        if !trimmed.is_empty() {
            world.last_command_success_count = 0;
            execute_command_at(
                0,
                trimmed,
                Some((
                    f64::from(pos.x) + 0.5,
                    f64::from(pos.y) + 0.5,
                    f64::from(pos.z) + 0.5,
                )),
                i32::from(dim),
                true,
                0,
                world,
                players,
                next_entity_id,
                shared,
                lan_ctx,
            );
            let success_count = world.last_command_success_count;
            let last_output = {
                let vex = world.vehicle_extra.entry(veid).or_default();
                vex.command_block_success_count = success_count;
                let out = if vex.command_block_track_output {
                    format!(
                        r#"{{"text":"Executed /{} (success={})"}}"#,
                        escape_json_str(trimmed),
                        success_count
                    )
                } else {
                    String::new()
                };
                vex.command_block_last_output = out.clone();
                out
            };
            broadcast_dim(
                players,
                i32::from(dim),
                &pkt_entity_metadata_string(veid, 24, &last_output),
            );
            update_comparators_around_in_dim(i32::from(dim), pos, world, players);
        } else {
            let vex = world.vehicle_extra.entry(veid).or_default();
            vex.command_block_success_count = 0;
            vex.command_block_last_output.clear();
            broadcast_dim(
                players,
                i32::from(dim),
                &pkt_entity_metadata_string(veid, 24, ""),
            );
            update_comparators_around_in_dim(i32::from(dim), pos, world, players);
        }
        cart_executed += 1;
    }
    // Drain queued `TileEntitySign.executeCommand` `run_command` clickEvents (`TileEntitySign.java:147-210`).
    let mut sign_executed = 0usize;
    while sign_executed < 16 {
        let Some((clicker_conn_id, dim, pos, cmd)) = world.pending_sign_commands.pop_front() else {
            break;
        };
        let trimmed = cmd.trim().trim_start_matches('/');
        if !trimmed.is_empty() {
            execute_command_at(
                clicker_conn_id,
                trimmed,
                Some((
                    f64::from(pos.x) + 0.5,
                    f64::from(pos.y) + 0.5,
                    f64::from(pos.z) + 0.5,
                )),
                i32::from(dim),
                true,
                0,
                world,
                players,
                next_entity_id,
                shared,
                lan_ctx,
            );
        }
        sign_executed += 1;
    }
}
