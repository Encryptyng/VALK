//! Shared test imports and fixtures. Each submodule covers one subsystem.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Cursor;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use valkyria_core::ChunkPos;
use valkyria_nbt::combat_and_enchants::{DamageSourceKind, extract_enchantments};
use valkyria_nbt::{ItemStack, NbtCompound, NbtTag, read_gzip_nbt};
use valkyria_world::wave6_mechanics::mob_category;
use valkyria_world::worldgen::OverworldGenerator;
use super::*;


use valkyria_protocol::{ClientPacket, ProtocolClient, ServerPacket, ping_server};

fn recv_matching<F>(
    client: &ProtocolClient,
    timeout: Duration,
    mut predicate: F,
) -> Option<ServerPacket>
where
    F: FnMut(&ServerPacket) -> bool,
{
    let start = Instant::now();
    while start.elapsed() < timeout {
        if let Some(pkt) = client.try_recv() {
            if predicate(&pkt) {
                return Some(pkt);
            }
        } else {
            thread::sleep(Duration::from_millis(2));
        }
    }
    None
}

fn drain_until<F>(
    client: &ProtocolClient,
    timeout: Duration,
    mut stop: F,
) -> Vec<ServerPacket>
where
    F: FnMut(&[ServerPacket]) -> bool,
{
    let mut out = Vec::new();
    let start = Instant::now();
    while start.elapsed() < timeout {
        while let Some(pkt) = client.try_recv() {
            out.push(pkt);
            if stop(&out) {
                return out;
            }
        }
        thread::sleep(Duration::from_millis(2));
    }
    out
}

fn make_wave8_player(
    conn_id: u64,
    entity_id: i32,
    username: &str,
    dim: i32,
    x: f64,
    y: f64,
    z: f64,
) -> (ConnectedPlayer, mpsc::Receiver<WriterCmd>) {
    let (tx, rx) = mpsc::channel::<WriterCmd>();
    let p = ConnectedPlayer {
        conn_id,
        entity_id,
        username: username.to_string(),
        uuid_bytes: [conn_id as u8; 16],
        uuid_str: format!("00000000-0000-0000-0000-{conn_id:012x}"),
        tx,
        gamemode: 0,
        dimension: dim,
        portal_cooldown: 0,
        riding_entity_id: None,
        x,
        y,
        z,
        yaw: 0.0,
        pitch: 0.0,
        on_ground: true,
        is_flying: false,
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
        fire_ticks: 0,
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
        enchant_xp_seed: 12345,
        effects: HashMap::new(),
        is_dead: false,
        held_slot: 0,
        inventory: vec![None; PLAYER_INVENTORY_SLOTS],
        cursor: None,
        drag_mode: None,
        drag_slots: Vec::new(),
        open_window: None,
        counted_as_chest_viewer: false,
        next_window_id: 1,
        ender_chest: vec![None; 27],
        item_use_start_tick: None,
        view_distance: 4,
        last_chunk: ChunkPos::new((x.floor() as i32) >> 4, (z.floor() as i32) >> 4),
        loaded_chunks: HashSet::new(),
        pending_chunks: VecDeque::new(),
        ping_ms: 0,
        last_keep_alive_id: 0,
        last_keep_alive_sent: Instant::now(),
        last_rx_tick: 0,
        last_keep_alive_ack_tick: 0,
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
    (p, rx)
}

mod automation;
mod blocks;
mod bosses;
mod combat;
mod commands;
mod connections;
mod creatures;
mod dimensions;
mod dragon;
mod effects;
mod entity_storage;
mod hostile_mobs;
mod inventory;
mod items;
mod maps_and_paintings;
mod mob_drops;
mod pathfinding;
mod placement;
mod player_state;
mod projectiles;
mod protocol;
mod redstone;
mod simulation;
mod survival;
mod transport;
mod villagers;
mod weather;
mod window_clicks;
mod workstations;
mod world_generation;
mod world_storage;
