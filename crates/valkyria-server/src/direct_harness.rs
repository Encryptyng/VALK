//! Synchronous, zero-TCP, zero-sleep deterministic server driver for fast unit tests
//! and Dual-Server Shadow Lockstep (`server.jar` vs `valkyria-server`).
//!
//! Shares 100% of the exact simulation logic in [`crate::player::step_world_tick`] and
//! [`crate::player::handle_server_event`] without binding sockets or waiting on 50ms wall clocks.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};

use valkyria_auth::offline_uuid;
use valkyria_core::BlockPos;
use valkyria_protocol::packets::{ClientPacket, ServerPacket};

use crate::{
    ChunkProvider, ConnectedPlayer, DEFAULT_COMPRESSION_THRESHOLD, DEFAULT_MAX_PLAYERS,
    DefaultOverworldChunkProvider, IntegratedServerConfig, LanPublishCtx, ServerEvent,
    ServerWorld, SharedServerState, SuperflatChunkProvider, WriterCmd, decode_client_packet,
    drain_pending_command_blocks, handle_server_event, parse_uuid_bytes, step_world_tick,
    stream_pending_chunks,
};

/// Raw outbound Protocol 47 Play packet captured from [`DirectServerHarness`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedS2C {
    pub id: i32,
    pub payload: Vec<u8>,
    pub disconnect: bool,
}

/// Synchronous in-memory driver over [`ServerWorld`] (zero TCP, zero threads, zero sleeps).
pub struct DirectServerHarness {
    world: ServerWorld,
    players: HashMap<u64, ConnectedPlayer>,
    outboxes: HashMap<u64, mpsc::Receiver<WriterCmd>>,
    next_conn_id: u64,
    next_entity_id: i32,
    shared: Arc<SharedServerState>,
    lan_ctx: LanPublishCtx,
    _event_rx: mpsc::Receiver<ServerEvent>,
}

impl DirectServerHarness {
    /// Create a fresh in-memory server with the built-in Superflat or Overworld chunk provider.
    pub fn new(config: IntegratedServerConfig) -> Self {
        let provider: Arc<dyn ChunkProvider> = if config.superflat {
            Arc::new(SuperflatChunkProvider)
        } else {
            Arc::new(DefaultOverworldChunkProvider::new(config.seed))
        };
        Self::with_provider(config, provider, None)
    }

    /// Create a fresh in-memory server with a custom [`ChunkProvider`] and optional save directory.
    pub fn with_provider(
        config: IntegratedServerConfig,
        chunk_provider: Arc<dyn ChunkProvider>,
        save_dir: Option<PathBuf>,
    ) -> Self {
        let world_name = config.world_name.clone();
        let paused = config.paused;
        let world = ServerWorld::new(config, chunk_provider, save_dir);
        let shared = Arc::new(SharedServerState {
            running: AtomicBool::new(true),
            paused: AtomicBool::new(paused),
            tick_count: AtomicU64::new(0),
            world_age: AtomicI64::new(world.world_age),
            world_time: AtomicI64::new(world.time_of_day),
            online_players: AtomicUsize::new(0),
            max_players: AtomicUsize::new(usize::from(DEFAULT_MAX_PLAYERS)),
            lan_port: AtomicU16::new(0),
            motd: Mutex::new(world_name),
            player_names_snapshot: Mutex::new(Vec::new()),
            compression_threshold: DEFAULT_COMPRESSION_THRESHOLD,
            access_control: Arc::clone(&world.access_control),
        });
        let (event_tx, event_rx) = mpsc::channel();
        let lan_ctx = LanPublishCtx {
            shared: Arc::clone(&shared),
            event_tx,
            accept_handles: Arc::new(Mutex::new(Vec::new())),
        };
        let next_entity_id = (world.max_loaded_entity_id() + 1).max(1);
        Self {
            world,
            players: HashMap::new(),
            outboxes: HashMap::new(),
            next_conn_id: 1,
            next_entity_id,
            shared,
            lan_ctx,
            _event_rx: event_rx,
        }
    }

    /// Join a synthetic Play-state player with vanilla offline UUID v3 and return its `conn_id`.
    pub fn add_player(&mut self, username: &str) -> u64 {
        let conn_id = self.next_conn_id;
        self.next_conn_id += 1;
        let uuid_str = offline_uuid(username);
        let uuid_bytes = parse_uuid_bytes(&uuid_str);
        let (writer_tx, writer_rx) = mpsc::channel();
        self.outboxes.insert(conn_id, writer_rx);
        handle_server_event(
            ServerEvent::PlayerJoined {
                conn_id,
                username: username.to_string(),
                uuid_str,
                uuid_bytes,
                tx: writer_tx,
            },
            &mut self.world,
            &mut self.players,
            &mut self.next_entity_id,
            &self.shared,
            &self.lan_ctx,
        );
        drain_pending_command_blocks(
            &mut self.world,
            &mut self.players,
            &mut self.next_entity_id,
            &self.shared,
            &self.lan_ctx,
        );
        // Immediately stream initial chunk ring around spawn if desired by stepping chunk stream
        stream_pending_chunks(&mut self.world, &mut self.players, 64);
        conn_id
    }

    /// Disconnect a player cleanly.
    pub fn remove_player(&mut self, conn_id: u64) {
        handle_server_event(
            ServerEvent::PlayerDisconnected { conn_id },
            &mut self.world,
            &mut self.players,
            &mut self.next_entity_id,
            &self.shared,
            &self.lan_ctx,
        );
        self.outboxes.remove(&conn_id);
    }

    /// Inject a raw Protocol 47 Play C2S packet `(packet_id, uncompressed_payload)` synchronously.
    /// Returns `Ok(true)` once decoded and handled through the full Play server pipeline.
    pub fn inject_raw_c2s(
        &mut self,
        conn_id: u64,
        packet_id: i32,
        payload: &[u8],
    ) -> Result<bool, String> {
        let decoded = decode_client_packet(packet_id, payload)
            .map_err(|e| format!("decode C2S 0x{packet_id:02X}: {e}"))?;
        handle_server_event(
            ServerEvent::PacketReceived {
                conn_id,
                packet: decoded,
            },
            &mut self.world,
            &mut self.players,
            &mut self.next_entity_id,
            &self.shared,
            &self.lan_ctx,
        );
        drain_pending_command_blocks(
            &mut self.world,
            &mut self.players,
            &mut self.next_entity_id,
            &self.shared,
            &self.lan_ctx,
        );
        Ok(true)
    }

    /// Encode and inject a typed [`ClientPacket`] synchronously.
    pub fn inject_client_packet(
        &mut self,
        conn_id: u64,
        packet: &ClientPacket,
    ) -> Result<bool, String> {
        let (id, payload) = packet
            .encode()
            .map_err(|e| format!("encode ClientPacket: {e}"))?;
        self.inject_raw_c2s(conn_id, id, &payload)
    }

    /// Advance exactly one 20 TPS server simulation tick + chunk streaming (zero sleep!).
    pub fn step_tick(&mut self) {
        step_world_tick(
            &mut self.world,
            &mut self.players,
            &mut self.next_entity_id,
            &self.shared,
            &self.lan_ctx,
        );
        stream_pending_chunks(&mut self.world, &mut self.players, 16);
    }

    /// Advance `n` server ticks synchronously.
    pub fn step_ticks(&mut self, n: u64) {
        for _ in 0..n {
            self.step_tick();
        }
    }

    /// Drain all raw S2C packets emitted to `conn_id` since the previous drain.
    pub fn drain_s2c_raw(&mut self, conn_id: u64) -> Vec<CapturedS2C> {
        let mut out = Vec::new();
        if let Some(rx) = self.outboxes.get(&conn_id) {
            while let Ok(cmd) = rx.try_recv() {
                match cmd {
                    WriterCmd::Send(pkt) => out.push(CapturedS2C {
                        id: pkt.id,
                        payload: pkt.payload,
                        disconnect: false,
                    }),
                    WriterCmd::DisconnectAndClose(pkt) => out.push(CapturedS2C {
                        id: pkt.id,
                        payload: pkt.payload,
                        disconnect: true,
                    }),
                }
            }
        }
        out
    }

    /// Drain and decode all S2C packets emitted to `conn_id` via [`ServerPacket::decode`].
    pub fn drain_s2c_decoded(&mut self, conn_id: u64) -> Vec<ServerPacket> {
        self.drain_s2c_raw(conn_id)
            .into_iter()
            .filter_map(|raw| ServerPacket::decode(raw.id, &raw.payload).ok())
            .collect()
    }

    /// Read block state `(id << 4) | meta` in Overworld (`dim = 0`).
    pub fn block_at(&mut self, pos: BlockPos) -> u16 {
        self.world.get_block_in_dim(0, pos)
    }

    /// Set block state `(id << 4) | meta` in Overworld (`dim = 0`) and notify nearby players.
    pub fn set_block(&mut self, pos: BlockPos, state: u16) {
        self.world.set_block_in_dim(0, pos, state);
    }

    /// Return current player `(x, y, z)` coordinates if connected.
    pub fn player_pos(&self, conn_id: u64) -> Option<[f64; 3]> {
        self.players.get(&conn_id).map(|p| [p.x, p.y, p.z])
    }

    /// Return current player health (`0.0..=max_health`) and food level (`0..=20`).
    pub fn player_vitals(&self, conn_id: u64) -> Option<(f32, i32)> {
        self.players.get(&conn_id).map(|p| (p.health, p.food))
    }

    /// Return total simulation ticks stepped so far.
    pub fn tick_count(&self) -> u64 {
        self.shared.tick_count.load(Ordering::Acquire)
    }

    /// Return current world age in ticks.
    pub fn world_age(&self) -> i64 {
        self.world.world_age
    }

    /// Return current world time of day in ticks.
    pub fn time_of_day(&self) -> i64 {
        self.world.time_of_day
    }

    /// Return number of loaded Overworld chunks.
    pub fn loaded_overworld_chunks(&self) -> usize {
        self.world.chunks.len()
    }

    /// Run a slash command directly as player `conn_id` via `C01PacketChatMessage`.
    pub fn send_chat(&mut self, conn_id: u64, msg: &str) -> Result<(), String> {
        self.inject_client_packet(conn_id, &ClientPacket::ChatMessage(msg.to_string()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn direct_harness_steps_200_ticks_and_tnt_explosion_in_milliseconds() {
        let t0 = Instant::now();
        let cfg = IntegratedServerConfig {
            world_name: "DirectFastTest".to_string(),
            seed: 189,
            gamemode: 1,
            difficulty: 0,
            view_distance: 2,
            superflat: true,
            allow_cheats: true,
            paused: false,
        };
        let mut srv = DirectServerHarness::new(cfg);
        let cid = srv.add_player("DirectTester");
        let join_pkts = srv.drain_s2c_decoded(cid);
        assert!(
            join_pkts
                .iter()
                .any(|p| matches!(p, ServerPacket::JoinGame { .. })),
            "must emit S01 JoinGame on add_player"
        );

        // Place TNT and summon a primed TNT right above it, then step 100 ticks synchronously!
        let pos = BlockPos::new(0, 4, 0);
        srv.set_block(pos, 46 << 4); // TNT
        assert_eq!(srv.block_at(pos), 46 << 4);
        srv.send_chat(cid, "/summon PrimedTnt 0 5 0").unwrap();
        srv.step_ticks(100);
        let after_pkts = srv.drain_s2c_decoded(cid);
        assert_eq!(srv.tick_count(), 100);
        assert!(
            after_pkts
                .iter()
                .any(|p| matches!(p, ServerPacket::Explosion { .. })),
            "primed TNT must detonate within 100 synchronous ticks"
        );
        // Must complete orders of magnitude faster than real-time 5,000ms (100 * 50ms)!
        assert!(
            t0.elapsed().as_millis() < 2_000,
            "100 synchronous ticks took unexpectedly long: {:?}",
            t0.elapsed()
        );
    }
}
