//! 1-to-1 Vanilla Minecraft 1.8.9 (Protocol 47) Integrated Singleplayer Server.
//!
//! Direct Rust port of vanilla 1.8.9:
//! - `net.minecraft.server.integrated.IntegratedServer`
//! - `net.minecraft.server.MinecraftServer`
//! - `net.minecraft.server.management.ServerConfigurationManager`
//! - `net.minecraft.network.NetHandlerPlayServer`
//! - `net.minecraft.network.play.server.S21PacketChunkData`
//!
//! Runs a dedicated 20 TPS (50ms) server loop on a background `"Integrated Server"` thread
//! bound to an in-process loopback TCP listener (`127.0.0.1:0` ephemeral port, plus optional
//! LAN publish via [`IntegratedServerHandle::share_to_lan`]). Speaks 100% real Protocol 47
//! wire packets (Handshake, Status Ping/Pong, Login, zlib compression threshold 256, and full
//! Play loop) so [`valkyria_protocol::ProtocolClient::connect_offline`] and [`valkyria_protocol::ping_server`] connect
//! directly with zero transport modifications.

use std::collections::VecDeque;
use std::io::{self, BufReader, BufWriter, Cursor, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU16, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use valkyria_auth::offline_uuid;
use valkyria_core::BlockPos;
use valkyria_world::worldgen::OverworldGenerator;

use valkyria_protocol::packets::chunk_data_byte_len;
use valkyria_protocol::{
    PROTOCOL_VERSION_189, ProtoError, read_packet, read_varint,
    write_packet_compressed, write_string, write_varint,
};

/// Vanilla 1.8.9 server tick duration (20 TPS = 50ms per tick).
pub const SERVER_TICK_DURATION: Duration = Duration::from_millis(50);

/// Default Protocol 47 zlib compression threshold sent in `S03PacketEnableCompression`.
pub const DEFAULT_COMPRESSION_THRESHOLD: i32 = 256;

/// Vanilla 1.8.9 integrated server maximum player count (`IntegratedPlayerList`).
pub const DEFAULT_MAX_PLAYERS: u8 = 8;

/// Maximum server chunk view distance radius allowed for client `ClientSettings` updates (`1..=16`).
pub const MAX_SERVER_VIEW_DISTANCE: i32 = 16;

/// Vanilla 1.8.9 player inventory container slot count (0=craft out, 1..5=craft, 5..9=armor, 9..36=main, 36..45=hotbar).
pub const PLAYER_INVENTORY_SLOTS: usize = 45;

/// Number of blocks in a 16×16×16 chunk section (`ExtendedBlockStorage`).
pub const CHUNK_SECTION_VOLUME: usize = 16 * 16 * 16;

/// Byte length of a 4-bit nibble lighting array (`NibbleArray`).
pub const CHUNK_NIBBLE_LEN: usize = CHUNK_SECTION_VOLUME / 2;

/// Number of 16-high sections in a 256-tall 1.8.9 chunk column.
pub const CHUNK_SECTIONS: usize = 16;

/// Vanilla 1.8.9 `S28PacketEffect` ID for block break particles & sound.
pub const EFFECT_BLOCK_BREAK: i32 = 2001;

/// Periodic world/player auto-save interval in unpaused server ticks (900 ticks = 45s at 20 TPS, `MinecraftServer.java:564`).
pub const AUTO_SAVE_INTERVAL_TICKS: u64 = 900;

/// Vanilla 1.8.9 block state constants (`(block_id << 4) | metadata`).
pub mod block_states {
    pub const AIR: u16 = 0;
    pub const STONE: u16 = 1 << 4;
    pub const GRASS: u16 = 2 << 4;
    pub const DIRT: u16 = 3 << 4;
    pub const COBBLESTONE: u16 = 4 << 4;
    pub const OAK_PLANKS: u16 = 5 << 4;
    pub const BEDROCK: u16 = 7 << 4;
    pub const WATER: u16 = 9 << 4;
    pub const SAND: u16 = 12 << 4;
    pub const IRON_ORE: u16 = 15 << 4;
    pub const COAL_ORE: u16 = 16 << 4;
    pub const OAK_LOG: u16 = 17 << 4;
    pub const OAK_LEAVES: u16 = 18 << 4;
    pub const GLASS: u16 = 20 << 4;
    pub const TALL_GRASS: u16 = (31 << 4) | 1;
    pub const DANDELION: u16 = 37 << 4;
    pub const POPPY: u16 = 38 << 4;
    pub const BRICK: u16 = 45 << 4;
    pub const TORCH: u16 = 50 << 4;
    pub const GLOWSTONE: u16 = 89 << 4;
}

/// Vanilla 1.8.9 slash commands supported by the integrated server.
pub(crate) const COMMAND_NAMES: &[&str] = &[
    "/achievement",
    "/blockdata",
    "/clear",
    "/clone",
    "/defaultgamemode",
    "/difficulty",
    "/effect",
    "/enchant",
    "/entitydata",
    "/execute",
    "/fill",
    "/gamemode",
    "/gamerule",
    "/give",
    "/help",
    "/kill",
    "/list",
    "/me",
    "/msg",
    "/particle",
    "/playsound",
    "/publish",
    "/replaceitem",
    "/say",
    "/scoreboard",
    "/seed",
    "/setblock",
    "/setworldspawn",
    "/spawnpoint",
    "/spreadplayers",
    "/stats",
    "/summon",
    "/tell",
    "/tellraw",
    "/testfor",
    "/testforblock",
    "/testforblocks",
    "/time",
    "/title",
    "/toggledownfall",
    "/tp",
    "/trigger",
    "/w",
    "/weather",
    "/worldborder",
    "/xp",
];

// ============================================================================
// Configuration
// ============================================================================

/// Configuration for starting a vanilla 1.8.9 [`IntegratedServer`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntegratedServerConfig {
    /// Display name of the singleplayer world (shown in MOTD / LAN broadcasts).
    pub world_name: String,
    /// Deterministic 64-bit world generation seed.
    pub seed: i64,
    /// Default player gamemode (`0`=Survival, `1`=Creative, `2`=Adventure, `3`=Spectator).
    pub gamemode: u8,
    /// World difficulty (`0`=Peaceful, `1`=Easy, `2`=Normal, `3`=Hard).
    pub difficulty: u8,
    /// Chunk view radius around the player (default `6`, clamped to `1..=16`).
    pub view_distance: i32,
    /// If `true`, generates a Classic Superflat world (`bedrock + 2*dirt + grass`, level type `"flat"`).
    pub superflat: bool,
    /// Whether slash commands such as `/gamemode`, `/time`, `/tp`, `/give`, `/weather` are permitted.
    pub allow_cheats: bool,
    /// Initial singleplayer pause state (matches vanilla Esc pause screen).
    pub paused: bool,
}

impl Default for IntegratedServerConfig {
    fn default() -> Self {
        Self {
            world_name: "New World".to_string(),
            seed: 0,
            gamemode: 0,
            difficulty: 2,
            view_distance: 6,
            superflat: false,
            allow_cheats: true,
            paused: false,
        }
    }
}

// ============================================================================
// Chunk Representation & Pluggable ChunkProvider
// ============================================================================

/// Single 16×16×16 chunk section matching 1.8.9 `ExtendedBlockStorage`.
#[derive(Debug, Clone)]
pub struct ChunkSectionData {
    /// Block states indexed as `(y << 8) | (z << 4) | x` with encoding `(block_id << 4) | meta`.
    pub states: Box<[u16; CHUNK_SECTION_VOLUME]>,
    /// 4-bit block light nibble array (`2048` bytes).
    pub block_light: Box<[u8; CHUNK_NIBBLE_LEN]>,
    /// 4-bit sky light nibble array (`2048` bytes).
    pub sky_light: Box<[u8; CHUNK_NIBBLE_LEN]>,
    /// Count of non-air block states (`state >> 4 != 0`).
    pub non_air_count: u16,
}

impl ChunkSectionData {
    /// Allocate an empty air section with zero block light and full sky light (`15`).
    pub fn new_empty() -> Self {
        Self {
            states: Box::new([block_states::AIR; CHUNK_SECTION_VOLUME]),
            block_light: Box::new([0u8; CHUNK_NIBBLE_LEN]),
            sky_light: Box::new([0xFFu8; CHUNK_NIBBLE_LEN]),
            non_air_count: 0,
        }
    }

    #[inline]
    pub const fn index(x: usize, y: usize, z: usize) -> usize {
        (y << 8) | (z << 4) | x
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> u16 {
        self.states[Self::index(x, y, z)]
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, state: u16) {
        let idx = Self::index(x, y, z);
        let prev = self.states[idx];
        if prev != state {
            let prev_air = (prev >> 4) == 0;
            let next_air = (state >> 4) == 0;
            if prev_air && !next_air {
                self.non_air_count += 1;
            } else if !prev_air && next_air {
                self.non_air_count = self.non_air_count.saturating_sub(1);
            }
            self.states[idx] = state;
        }
    }

    #[inline]
    pub fn get_sky_light(&self, x: usize, y: usize, z: usize) -> u8 {
        let idx = Self::index(x, y, z);
        let byte = self.sky_light[idx >> 1];
        if (idx & 1) == 0 {
            byte & 0x0F
        } else {
            (byte >> 4) & 0x0F
        }
    }

    #[inline]
    pub fn set_sky_light(&mut self, x: usize, y: usize, z: usize, val: u8) {
        let idx = Self::index(x, y, z);
        let byte_idx = idx >> 1;
        let clamped = val & 0x0F;
        if (idx & 1) == 0 {
            self.sky_light[byte_idx] = (self.sky_light[byte_idx] & 0xF0) | clamped;
        } else {
            self.sky_light[byte_idx] = (self.sky_light[byte_idx] & 0x0F) | (clamped << 4);
        }
    }

    #[inline]
    pub fn get_block_light(&self, x: usize, y: usize, z: usize) -> u8 {
        let idx = Self::index(x, y, z);
        let byte = self.block_light[idx >> 1];
        if (idx & 1) == 0 {
            byte & 0x0F
        } else {
            (byte >> 4) & 0x0F
        }
    }

    #[inline]
    pub fn set_block_light(&mut self, x: usize, y: usize, z: usize, val: u8) {
        let idx = Self::index(x, y, z);
        let byte_idx = idx >> 1;
        let clamped = val & 0x0F;
        if (idx & 1) == 0 {
            self.block_light[byte_idx] = (self.block_light[byte_idx] & 0xF0) | clamped;
        } else {
            self.block_light[byte_idx] = (self.block_light[byte_idx] & 0x0F) | (clamped << 4);
        }
    }

    /// Recompute `non_air_count` after bulk-filling `states`.
    pub fn recount_non_air(&mut self) {
        let mut count = 0u16;
        for &s in self.states.iter() {
            if (s >> 4) != 0 {
                count += 1;
            }
        }
        self.non_air_count = count;
    }
}

/// Complete 16×256×16 chunk column held by the integrated server and serialized to `S21PacketChunkData`.
#[derive(Debug, Clone)]
pub struct ChunkColumnData {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub sections: [Option<ChunkSectionData>; CHUNK_SECTIONS],
    /// Biome IDs indexed by `(z << 4) | x` (default `1` = Plains).
    pub biomes: [u8; 256],
}

impl ChunkColumnData {
    /// Create an empty chunk column at `(chunk_x, chunk_z)` with Plains biome (`1`).
    pub fn new(chunk_x: i32, chunk_z: i32) -> Self {
        Self {
            chunk_x,
            chunk_z,
            sections: std::array::from_fn(|_| None),
            biomes: [1u8; 256],
        }
    }

    /// Read block state at local `(x, y, z)` (`x, z in 0..16`, `y in 0..256`).
    #[inline]
    pub fn get_block(&self, x: usize, y: usize, z: usize) -> u16 {
        if x >= 16 || z >= 16 || y >= 256 {
            return block_states::AIR;
        }
        match &self.sections[y >> 4] {
            Some(sec) => sec.get(x, y & 15, z),
            None => block_states::AIR,
        }
    }

    /// Write block state at local `(x, y, z)` (`x, z in 0..16`, `y in 0..256`).
    #[inline]
    pub fn set_block(&mut self, x: usize, y: usize, z: usize, state: u16) {
        if x >= 16 || z >= 16 || y >= 256 {
            return;
        }
        let sec_idx = y >> 4;
        if self.sections[sec_idx].is_none() {
            if (state >> 4) == 0 {
                return;
            }
            self.sections[sec_idx] = Some(ChunkSectionData::new_empty());
        }
        if let Some(sec) = &mut self.sections[sec_idx] {
            sec.set(x, y & 15, z, state);
            if sec.non_air_count == 0 {
                self.sections[sec_idx] = None;
            }
        }
    }

    /// Return the highest `y` containing a non-air block at local `(x, z)`, or `0` if empty.
    pub fn highest_non_air_y(&self, x: usize, z: usize) -> i32 {
        for sec_idx in (0..CHUNK_SECTIONS).rev() {
            if let Some(sec) = &self.sections[sec_idx] {
                for ly in (0..16).rev() {
                    if (sec.get(x, ly, z) >> 4) != 0 {
                        return ((sec_idx << 4) | ly) as i32;
                    }
                }
            }
        }
        0
    }

    /// Read sky light level (`0..=15`) at local `(x, y, z)`.
    #[inline]
    pub fn get_sky_light(&self, x: usize, y: usize, z: usize) -> u8 {
        if x >= 16 || z >= 16 || y >= 256 {
            return 15;
        }
        match &self.sections[y >> 4] {
            Some(sec) => sec.get_sky_light(x, y & 15, z),
            None => {
                for sy in ((y >> 4) + 1)..CHUNK_SECTIONS {
                    if let Some(sec) = &self.sections[sy] {
                        for ly in 0..16 {
                            if block_light_opacity(sec.get(x, ly, z) >> 4) > 0 {
                                return 0;
                            }
                        }
                    }
                }
                15
            }
        }
    }

    /// Read block light level (`0..=15`) at local `(x, y, z)`.
    #[inline]
    pub fn get_block_light(&self, x: usize, y: usize, z: usize) -> u8 {
        if x >= 16 || z >= 16 || y >= 256 {
            return 0;
        }
        match &self.sections[y >> 4] {
            Some(sec) => sec.get_block_light(x, y & 15, z),
            None => 0,
        }
    }

    /// Full vanilla 1.8.9 3D BFS light propagation for both sky light and block light:
    /// - Sky light drops vertically from y=255 with zero attenuation in air, attenuates by block opacity,
    ///   then spreads across all 6 faces with `opacity.max(1)` attenuation per step.
    /// - Block light seeds every light-emitting block and spreads via 6-neighbor 3D BFS with `opacity.max(1)`.
    /// - Allocates/updates empty air sections whenever propagated light differs from open-sky defaults.
    pub fn recompute_lighting(&mut self) {
        self.recompute_lighting_with_sky(true);
    }

    pub fn recompute_lighting_with_sky(&mut self, has_sky: bool) {
        let Some(highest_sec) = (0..CHUNK_SECTIONS)
            .rev()
            .find(|&i| self.sections[i].as_ref().is_some_and(|s| s.non_air_count > 0))
        else {
            let sky_fill = if has_sky { 0xFF } else { 0x00 };
            for sec_opt in &mut self.sections {
                if let Some(sec) = sec_opt {
                    sec.sky_light.fill(sky_fill);
                    sec.block_light.fill(0x00);
                }
            }
            return;
        };

        let active_sections = (highest_sec + 2).min(CHUNK_SECTIONS);
        let max_y = active_sections * 16;
        let grid_len = max_y * 256;

        // Precompute flat per-voxel opacity (`0..=15`) and seed block emitters in ONE linear scan
        // so both sky & block BFS run purely on L1-resident flat `u8` arrays with packed `u16` nodes
        // (12× smaller queue than `VecDeque<(usize, usize, usize)>`, zero `self.get_block()` in BFS!).
        let mut opacity_grid = vec![0u8; grid_len];
        let mut sky_grid = vec![if has_sky { 15u8 } else { 0u8 }; grid_len];
        let mut block_grid = vec![0u8; grid_len];
        let mut sky_queue: Vec<u16> = Vec::with_capacity(2048);
        let mut block_queue: Vec<u16> = Vec::with_capacity(256);

        for sec_idx in 0..=highest_sec {
            let Some(sec) = &self.sections[sec_idx] else {
                continue;
            };
            if sec.non_air_count == 0 {
                continue;
            }
            let base = sec_idx << 12;
            for (local_i, &st) in sec.states.iter().enumerate() {
                if st != 0 {
                    let block_id = st >> 4;
                    let idx = base | local_i;
                    opacity_grid[idx] = block_light_opacity(block_id);
                    let emit = block_light_emission(block_id);
                    if emit > 0 && emit > block_grid[idx] {
                        block_grid[idx] = emit;
                        if emit > 1 {
                            block_queue.push(idx as u16);
                        }
                    }
                }
            }
        }

        // Pass 1: Direct top-down vertical sky light column attenuation (Overworld only; Nether/End have no sky!).
        if has_sky {
            for z in 0..16 {
                let z_off = z << 4;
                for x in 0..16 {
                    let xz = z_off | x;
                    let mut sky = 15u8;
                    for y in (0..max_y).rev() {
                        let idx = (y << 8) | xz;
                        let opacity = opacity_grid[idx];
                        if opacity >= 15 {
                            sky = 0;
                        } else if opacity > 0 {
                            sky = sky.saturating_sub(opacity);
                        } else if sky < 15 {
                            sky = sky.saturating_sub(1);
                        }
                        sky_grid[idx] = sky;
                    }
                }
            }

            // Seed 3D sky light BFS from any cell with sky > 1 adjacent to a darker cell.
            for y in 0..max_y {
                let y_base = y << 8;
                for z in 0..16 {
                    let yz_base = y_base | (z << 4);
                    for x in 0..16 {
                        let idx = yz_base | x;
                        let cur = sky_grid[idx];
                        if cur <= 1 {
                            continue;
                        }
                        let threshold = cur - 1;
                        let can_spread = (x > 0 && sky_grid[idx - 1] < threshold)
                            || (x < 15 && sky_grid[idx + 1] < threshold)
                            || (z > 0 && sky_grid[idx - 16] < threshold)
                            || (z < 15 && sky_grid[idx + 16] < threshold)
                            || (y > 0 && sky_grid[idx - 256] < threshold)
                            || (y + 1 < max_y && sky_grid[idx + 256] < threshold);
                        if can_spread {
                            sky_queue.push(idx as u16);
                        }
                    }
                }
            }

            // Pass 2: 6-neighbor 3D BFS for sky light (`opacity.max(1)` attenuation per step).
            let mut head = 0usize;
            while head < sky_queue.len() {
                let idx = sky_queue[head] as usize;
                head += 1;
                let cur = sky_grid[idx];
                if cur <= 1 {
                    continue;
                }
                let x = idx & 15;
                let z = (idx >> 4) & 15;
                let y = idx >> 8;
                let mut try_push = |nidx: usize| {
                    let atten = opacity_grid[nidx].max(1);
                    let cand = cur.saturating_sub(atten);
                    if cand > sky_grid[nidx] {
                        sky_grid[nidx] = cand;
                        if cand > 1 {
                            sky_queue.push(nidx as u16);
                        }
                    }
                };
                if x > 0 { try_push(idx - 1); }
                if x < 15 { try_push(idx + 1); }
                if z > 0 { try_push(idx - 16); }
                if z < 15 { try_push(idx + 16); }
                if y > 0 { try_push(idx - 256); }
                if y + 1 < max_y { try_push(idx + 256); }
            }
        }

        // Pass 4: 6-neighbor 3D BFS for block light (`opacity.max(1)` attenuation per step).
        {
            let mut head = 0usize;
            while head < block_queue.len() {
                let idx = block_queue[head] as usize;
                head += 1;
                let cur = block_grid[idx];
                if cur <= 1 {
                    continue;
                }
                let x = idx & 15;
                let z = (idx >> 4) & 15;
                let y = idx >> 8;
                let mut try_push = |nidx: usize| {
                    let atten = opacity_grid[nidx].max(1);
                    let cand = cur.saturating_sub(atten);
                    if cand > block_grid[nidx] {
                        block_grid[nidx] = cand;
                        if cand > 1 {
                            block_queue.push(nidx as u16);
                        }
                    }
                };
                if x > 0 { try_push(idx - 1); }
                if x < 15 { try_push(idx + 1); }
                if z > 0 { try_push(idx - 16); }
                if z < 15 { try_push(idx + 16); }
                if y > 0 { try_push(idx - 256); }
                if y + 1 < max_y { try_push(idx + 256); }
            }
        }

        // Pass 5: Write back 4-bit nibble arrays, allocating empty air sections when light differs from defaults.
        let default_sky = if has_sky { 15u8 } else { 0u8 };
        let default_sky_byte = if has_sky { 0xFFu8 } else { 0x00u8 };
        for sec_idx in 0..active_sections {
            let base = sec_idx << 12;
            let has_non_default_light = (0..CHUNK_SECTION_VOLUME)
                .any(|off| block_grid[base + off] != 0 || sky_grid[base + off] != default_sky);
            if self.sections[sec_idx].is_none() && !has_non_default_light {
                continue;
            }
            let sec = self.sections[sec_idx].get_or_insert_with(ChunkSectionData::new_empty);
            for byte_idx in 0..CHUNK_NIBBLE_LEN {
                let i0 = base + (byte_idx << 1);
                let i1 = i0 + 1;
                sec.sky_light[byte_idx] = (sky_grid[i0] & 0x0F) | ((sky_grid[i1] & 0x0F) << 4);
                sec.block_light[byte_idx] =
                    (block_grid[i0] & 0x0F) | ((block_grid[i1] & 0x0F) << 4);
            }
        }
        // Reset any allocated sections above `active_sections` to dimension sky defaults.
        for sec_idx in active_sections..CHUNK_SECTIONS {
            if let Some(sec) = &mut self.sections[sec_idx] {
                sec.sky_light.fill(default_sky_byte);
                sec.block_light.fill(0x00);
            }
        }
    }

    /// Ensure section `sec_idx` is allocated for lighting writes, initializing empty air columns
    /// with `sky = 0` when `!has_sky` (Nether/End) or accurate overhead sky light when `has_sky`
    /// (so dark air sections under roofs never jump to 15).
    fn ensure_section_for_lighting(&mut self, sec_idx: usize, has_sky: bool) -> &mut ChunkSectionData {
        if self.sections[sec_idx].is_none() {
            let mut section = ChunkSectionData::new_empty();
            if !has_sky {
                section.sky_light.fill(0x00);
            } else {
                for z in 0..16 {
                    for x in 0..16 {
                        let mut sky = 15u8;
                        for sy in ((sec_idx + 1)..CHUNK_SECTIONS).rev() {
                            if let Some(above) = &self.sections[sy] {
                                for ly in (0..16).rev() {
                                    let block_id = above.get(x, ly, z) >> 4;
                                    if block_id != 0 {
                                        let op = block_light_opacity(block_id);
                                        if op >= 15 {
                                            sky = 0;
                                        } else {
                                            sky = sky.saturating_sub(op);
                                        }
                                    }
                                }
                            }
                        }
                        if sky != 15 {
                            for ly in 0..16 {
                                section.set_sky_light(x, ly, z, sky);
                            }
                        }
                    }
                }
            }
            self.sections[sec_idx] = Some(section);
        }
        self.sections[sec_idx].as_mut().unwrap()
    }

    /// Propagate incoming sky/block light seeds from adjacent chunk borders into this chunk via 3D BFS.
    pub(crate) fn propagate_border_light(
        &mut self,
        sky_seeds: &[(usize, usize, usize, u8)],
        block_seeds: &[(usize, usize, usize, u8)],
        has_sky: bool,
    ) {
        if has_sky && !sky_seeds.is_empty() {
            let mut q: VecDeque<(usize, usize, usize, u8)> = VecDeque::new();
            for &(x, y, z, incoming) in sky_seeds {
                if x >= 16 || z >= 16 || y >= 256 || incoming <= 1 {
                    continue;
                }
                let block_id = self.get_block(x, y, z) >> 4;
                let cand = incoming.saturating_sub(block_light_opacity(block_id).max(1));
                if cand > self.get_sky_light(x, y, z) {
                    let sec = self.ensure_section_for_lighting(y >> 4, has_sky);
                    sec.set_sky_light(x, y & 15, z, cand);
                    if cand > 1 {
                        q.push_back((x, y, z, cand));
                    }
                }
            }
            while let Some((x, y, z, cur)) = q.pop_front() {
                if cur <= 1 {
                    continue;
                }
                let neighbors = [
                    (x.wrapping_sub(1), y, z),
                    (x + 1, y, z),
                    (x, y.wrapping_sub(1), z),
                    (x, y + 1, z),
                    (x, y, z.wrapping_sub(1)),
                    (x, y, z + 1),
                ];
                for (nx, ny, nz) in neighbors {
                    if nx >= 16 || nz >= 16 || ny >= 256 {
                        continue;
                    }
                    let nid = self.get_block(nx, ny, nz) >> 4;
                    let cand = cur.saturating_sub(block_light_opacity(nid).max(1));
                    if cand > self.get_sky_light(nx, ny, nz) {
                        let sec = self.ensure_section_for_lighting(ny >> 4, has_sky);
                        sec.set_sky_light(nx, ny & 15, nz, cand);
                        if cand > 1 {
                            q.push_back((nx, ny, nz, cand));
                        }
                    }
                }
            }
        }

        if !block_seeds.is_empty() {
            let mut q: VecDeque<(usize, usize, usize, u8)> = VecDeque::new();
            for &(x, y, z, incoming) in block_seeds {
                if x >= 16 || z >= 16 || y >= 256 || incoming <= 1 {
                    continue;
                }
                let block_id = self.get_block(x, y, z) >> 4;
                let cand = incoming.saturating_sub(block_light_opacity(block_id).max(1));
                if cand > self.get_block_light(x, y, z) {
                    let sec = self.ensure_section_for_lighting(y >> 4, has_sky);
                    sec.set_block_light(x, y & 15, z, cand);
                    if cand > 1 {
                        q.push_back((x, y, z, cand));
                    }
                }
            }
            while let Some((x, y, z, cur)) = q.pop_front() {
                if cur <= 1 {
                    continue;
                }
                let neighbors = [
                    (x.wrapping_sub(1), y, z),
                    (x + 1, y, z),
                    (x, y.wrapping_sub(1), z),
                    (x, y + 1, z),
                    (x, y, z.wrapping_sub(1)),
                    (x, y, z + 1),
                ];
                for (nx, ny, nz) in neighbors {
                    if nx >= 16 || nz >= 16 || ny >= 256 {
                        continue;
                    }
                    let nid = self.get_block(nx, ny, nz) >> 4;
                    let cand = cur.saturating_sub(block_light_opacity(nid).max(1));
                    if cand > self.get_block_light(nx, ny, nz) {
                        let sec = self.ensure_section_for_lighting(ny >> 4, has_sky);
                        sec.set_block_light(nx, ny & 15, nz, cand);
                        if cand > 1 {
                            q.push_back((nx, ny, nz, cand));
                        }
                    }
                }
            }
        }
    }

    /// Computes the Protocol 47 `S21` section bitmask and exact encoded byte length
    /// (`ground_up = true`) without allocating.
    #[inline]
    pub fn s21_bitmask_and_len(&self, has_sky: bool) -> (u16, usize) {
        let mut bitmask = 0u16;
        let mut present_count = 0usize;
        for (idx, sec_opt) in self.sections.iter().enumerate() {
            if let Some(sec) = sec_opt
                && sec.non_air_count > 0
            {
                bitmask |= 1u16 << idx;
                present_count += 1;
            }
        }
        if present_count == 0 {
            return (0x0001u16, chunk_data_byte_len(1, has_sky, true));
        }
        (bitmask, chunk_data_byte_len(present_count, has_sky, true))
    }

    /// Streams exact vanilla 1.8.9 `S21PacketChunkData` bytes (`ground_up = true`) directly into
    /// `out`, returning the section bitmask. Zero intermediate allocation or extra memcpy.
    pub fn encode_s21_into(&self, has_sky: bool, out: &mut Vec<u8>) -> u16 {
        let mut bitmask = 0u16;
        let mut present_indices = [0usize; CHUNK_SECTIONS];
        let mut present_count = 0usize;

        for (idx, sec_opt) in self.sections.iter().enumerate() {
            if let Some(sec) = sec_opt
                && sec.non_air_count > 0
            {
                bitmask |= 1u16 << idx;
                present_indices[present_count] = idx;
                present_count += 1;
            }
        }

        // Exact Protocol 47 `S21`: `ground_up = true` with `bitmask == 0` is interpreted by vanilla clients
        // as a CHUNK UNLOAD! For completely empty void chunks (e.g. outer End), emit 1 empty air section (bit 0).
        if present_count == 0 {
            let start = out.len();
            let total_len = chunk_data_byte_len(1, has_sky, true);
            out.reserve(total_len);
            out.resize(start + 4096 * 2, 0u8); // 4096 air u16 states
            out.resize(out.len() + 2048, 0u8); // 2048 zero block light nibbles
            if has_sky {
                out.resize(out.len() + 2048, 0xFFu8); // 2048 open-sky light nibbles
            }
            out.extend_from_slice(&self.biomes);
            debug_assert_eq!(out.len() - start, total_len);
            return 0x0001u16;
        }

        let start = out.len();
        let total_len = chunk_data_byte_len(present_count, has_sky, true);
        out.reserve(total_len);

        // Pass 1: 4096 little-endian u16 block states per present section.
        for &idx in &present_indices[..present_count] {
            if let Some(sec) = &self.sections[idx] {
                #[cfg(target_endian = "little")]
                {
                    // SAFETY: `[u16; CHUNK_SECTION_VOLUME]` has no padding bytes and matches
                    // Protocol 47's little-endian wire layout directly on little-endian CPUs.
                    let bytes = unsafe {
                        std::slice::from_raw_parts(
                            sec.states.as_ptr().cast::<u8>(),
                            CHUNK_SECTION_VOLUME * 2,
                        )
                    };
                    out.extend_from_slice(bytes);
                }
                #[cfg(not(target_endian = "little"))]
                {
                    for &state in sec.states.iter() {
                        out.extend_from_slice(&state.to_le_bytes());
                    }
                }
            }
        }

        // Pass 2: 2048 bytes of block light nibbles per present section.
        for &idx in &present_indices[..present_count] {
            if let Some(sec) = &self.sections[idx] {
                out.extend_from_slice(&sec.block_light[..]);
            }
        }

        // Pass 3: 2048 bytes of sky light nibbles per present section (Overworld has_sky = true).
        if has_sky {
            for &idx in &present_indices[..present_count] {
                if let Some(sec) = &self.sections[idx] {
                    out.extend_from_slice(&sec.sky_light[..]);
                }
            }
        }

        // Pass 4: 256 biome IDs (`ground_up = true`).
        out.extend_from_slice(&self.biomes);
        debug_assert_eq!(out.len() - start, total_len);
        bitmask
    }

    /// Encode this chunk column into exact vanilla 1.8.9 `S21PacketChunkData` `(bitmask, data)`
    /// (`S21PacketChunkData.getExtractedData`, `ground_up = true`).
    pub fn encode_s21(&self, has_sky: bool) -> (u16, Vec<u8>) {
        let (_, total_len) = self.s21_bitmask_and_len(has_sky);
        let mut data = Vec::with_capacity(total_len);
        let bitmask = self.encode_s21_into(has_sky, &mut data);
        (bitmask, data)
    }
}

/// Pluggable chunk generator trait for [`IntegratedServer`].
///
/// Allows `valkyria-muninn` to inject `valkyria-world::worldgen::OverworldGenerator`
/// directly while keeping `IntegratedServer` configurable.
pub trait ChunkProvider: Send + Sync {
    /// Deterministically generate the 16×256×16 chunk column at `(chunk_x, chunk_z)`.
    fn generate_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumnData;

    /// Generate the chunk column along with any generated Flower Pot contents
    /// (`[local_x, y, local_z] -> (item_id, meta)`, e.g. Witch Hut Red Mushroom).
    fn generate_chunk_with_flower_pots(
        &self,
        chunk_x: i32,
        chunk_z: i32,
    ) -> (ChunkColumnData, Vec<([u8; 3], (u16, u8))>) {
        (self.generate_chunk(chunk_x, chunk_z), Vec::new())
    }

    /// Share the generator that produced terrain with structure and loot
    /// lookups. Custom providers without an overworld can leave this unset.
    fn overworld_generator(&self) -> Option<&OverworldGenerator> {
        None
    }

    /// Optional world save directory for automatic Anvil `.mca`, `level.dat`,
    /// and `playerdata/<uuid>.dat` loading and persistence.
    fn save_dir(&self) -> Option<&Path> {
        None
    }

    /// Optional initial dry surface spawn position for newly-generated non-superflat worlds.
    fn initial_spawn_point(&self) -> Option<BlockPos> {
        None
    }
}

/// Adapter turning any `Fn(i32, i32) -> ChunkColumnData + Send + Sync` closure into a [`ChunkProvider`].
pub struct FnChunkProvider<F>(pub F);

impl<F> ChunkProvider for FnChunkProvider<F>
where
    F: Fn(i32, i32) -> ChunkColumnData + Send + Sync,
{
    fn generate_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumnData {
        (self.0)(chunk_x, chunk_z)
    }
}

/// Classic vanilla 1.8.9 Superflat chunk provider (`1*bedrock, 2*dirt, 1*grass`, Plains biome).
#[derive(Debug, Clone, Copy, Default)]
pub struct SuperflatChunkProvider;

impl ChunkProvider for SuperflatChunkProvider {
    fn generate_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumnData {
        let mut chunk = ChunkColumnData::new(chunk_x, chunk_z);
        for z in 0..16 {
            for x in 0..16 {
                chunk.set_block(x, 0, z, block_states::BEDROCK);
                chunk.set_block(x, 1, z, block_states::DIRT);
                chunk.set_block(x, 2, z, block_states::DIRT);
                chunk.set_block(x, 3, z, block_states::GRASS);
            }
        }
        chunk.recompute_lighting();
        chunk
    }
}

/// Deterministic vanilla 1.8.9 Overworld chunk provider backed by
/// [`valkyria_world::worldgen::OverworldGenerator`] (full 1.8.9 `GenLayer` biomes, 3D density
/// noise, caves, ravines, ores, trees, structures, and column lighting).
#[derive(Debug, Clone)]
pub struct DefaultOverworldChunkProvider {
    pub seed: i64,
    generator: OverworldGenerator,
}

impl DefaultOverworldChunkProvider {
    pub const SEA_LEVEL: i32 = 62;

    pub fn new(seed: i64) -> Self {
        Self {
            seed,
            generator: OverworldGenerator::new(seed),
        }
    }

    /// Returns a deterministic safe dry surface spawn position from
    /// [`OverworldGenerator::find_spawn_point`].
    pub fn spawn_position(&self) -> BlockPos {
        let [x, y, z] = self.generator.find_spawn_point();
        BlockPos::new(x, y, z)
    }
}

impl ChunkProvider for DefaultOverworldChunkProvider {
    fn overworld_generator(&self) -> Option<&OverworldGenerator> {
        Some(&self.generator)
    }

    fn generate_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumnData {
        self.generate_chunk_with_flower_pots(chunk_x, chunk_z).0
    }

    fn generate_chunk_with_flower_pots(
        &self,
        chunk_x: i32,
        chunk_z: i32,
    ) -> (ChunkColumnData, Vec<([u8; 3], (u16, u8))>) {
        let mut chunk = self.generator.generate_chunk(chunk_x, chunk_z);
        let pots: Vec<([u8; 3], (u16, u8))> = chunk.flower_pots.drain().collect();
        let sections = std::array::from_fn(|y| {
            chunk.sections[y].take().map(|sec| ChunkSectionData {
                states: sec.states,
                block_light: sec.block_light,
                sky_light: sec.sky_light,
                non_air_count: sec.non_air_count,
            })
        });
        (
            ChunkColumnData {
                chunk_x,
                chunk_z,
                sections,
                biomes: chunk.biomes,
            },
            pots,
        )
    }

    fn initial_spawn_point(&self) -> Option<BlockPos> {
        Some(self.spawn_position())
    }
}

#[inline]
pub(crate) fn block_light_opacity(block_id: u16) -> u8 {
    valkyria_world::block_registry::block_props(block_id << 4).light_opacity
}

#[inline]
pub(crate) fn block_light_emission(block_id: u16) -> u8 {
    valkyria_world::block_registry::block_props(block_id << 4).light_emission
}

impl ServerWorld {
    /// Pull sky light (Overworld) and block light across the 4 horizontal borders of `(cx, cz)`
    /// from already-loaded adjacent chunks (and push updated border light back into those neighbors),
    /// eliminating vertical shadow seams at chunk boundaries.
    pub(crate) fn relight_chunk_borders(&mut self, dimension: i32, cx: i32, cz: i32) {
        let has_sky = dimension == 0;
        let cmap = dim_chunks_mut(self, dimension);
        if !cmap.contains_key(&(cx, cz)) {
            return;
        }

        let highest_active_y = |col: &ChunkColumnData| -> usize {
            let top_sec = (0..CHUNK_SECTIONS)
                .rev()
                .find(|&i| col.sections[i].is_some())
                .map(|i| (i + 2).min(CHUNK_SECTIONS))
                .unwrap_or(0);
            top_sec * 16
        };

        let center_max_y = cmap.get(&(cx, cz)).map(highest_active_y).unwrap_or(0);

        // Pass 1: Collect border light from loaded neighbors and propagate into `(cx, cz)`.
        let mut sky_in: Vec<(usize, usize, usize, u8)> = Vec::new();
        let mut block_in: Vec<(usize, usize, usize, u8)> = Vec::new();

        // (neighbor_dx, neighbor_dz, along_z, neighbor_fixed_coord, center_fixed_coord)
        let borders: [(i32, i32, bool, usize, usize); 4] = [
            (-1, 0, true, 15, 0),  // West neighbor x=15 -> center x=0
            (1, 0, true, 0, 15),   // East neighbor x=0 -> center x=15
            (0, -1, false, 15, 0), // North neighbor z=15 -> center z=0
            (0, 1, false, 0, 15),  // South neighbor z=0 -> center z=15
        ];

        for &(ndx, ndz, along_z, n_fixed, c_fixed) in &borders {
            let Some(neighbor) = cmap.get(&(cx + ndx, cz + ndz)) else {
                continue;
            };
            let scan_y = center_max_y.max(highest_active_y(neighbor));
            for y in 0..scan_y {
                for a in 0..16 {
                    let (nx, nz, tx, tz) = if along_z {
                        (n_fixed, a, c_fixed, a)
                    } else {
                        (a, n_fixed, a, c_fixed)
                    };
                    if has_sky {
                        let sl = neighbor.get_sky_light(nx, y, nz);
                        if sl > 1 {
                            sky_in.push((tx, y, tz, sl));
                        }
                    }
                    let bl = neighbor.get_block_light(nx, y, nz);
                    if bl > 1 {
                        block_in.push((tx, y, tz, bl));
                    }
                }
            }
        }

        if let Some(center) = cmap.get_mut(&(cx, cz)) {
            center.propagate_border_light(&sky_in, &block_in, has_sky);
        }

        // Pass 2: Push `(cx, cz)`'s updated border light outward into each loaded neighbor chunk.
        for &(ndx, ndz, along_z, n_fixed, c_fixed) in &borders {
            let nkey = (cx + ndx, cz + ndz);
            let Some(neighbor_max_y) = cmap.get(&nkey).map(highest_active_y) else {
                continue;
            };
            let Some(center) = cmap.get(&(cx, cz)) else {
                continue;
            };
            let scan_y = highest_active_y(center).max(neighbor_max_y);
            let mut sky_out: Vec<(usize, usize, usize, u8)> = Vec::new();
            let mut block_out: Vec<(usize, usize, usize, u8)> = Vec::new();
            for y in 0..scan_y {
                for a in 0..16 {
                    let (src_x, src_z, dst_x, dst_z) = if along_z {
                        (c_fixed, a, n_fixed, a)
                    } else {
                        (a, c_fixed, a, n_fixed)
                    };
                    if has_sky {
                        let sl = center.get_sky_light(src_x, y, src_z);
                        if sl > 1 {
                            sky_out.push((dst_x, y, dst_z, sl));
                        }
                    }
                    let bl = center.get_block_light(src_x, y, src_z);
                    if bl > 1 {
                        block_out.push((dst_x, y, dst_z, bl));
                    }
                }
            }
            if let Some(neighbor) = cmap.get_mut(&nkey) {
                neighbor.propagate_border_light(&sky_out, &block_out, has_sky);
            }
        }
    }

    /// Flush all chunks marked dirty by block mutations during the current tick,
    /// deduplicating bursts (e.g. explosions, `/fill`, fluids) so each affected chunk
    /// recomputes 3D BFS lighting & border propagation at most once per tick.
    pub(crate) fn flush_dirty_light_chunks(&mut self) {
        if self.dirty_light_chunks.is_empty() {
            return;
        }
        let dirty: Vec<(i32, i32, i32)> = self.dirty_light_chunks.drain().collect();
        // Also relight immediate horizontal neighbors so removed torches/blocks clear stale border light!
        let mut to_recompute: std::collections::HashSet<(i32, i32, i32)> =
            std::collections::HashSet::new();
        for &(dim, cx, cz) in &dirty {
            to_recompute.insert((dim, cx, cz));
            to_recompute.insert((dim, cx - 1, cz));
            to_recompute.insert((dim, cx + 1, cz));
            to_recompute.insert((dim, cx, cz - 1));
            to_recompute.insert((dim, cx, cz + 1));
        }
        for &(dim, cx, cz) in &to_recompute {
            let cmap = dim_chunks_mut(self, dim);
            if let Some(chunk) = cmap.get_mut(&(cx, cz)) {
                chunk.recompute_lighting_with_sky(dim == 0);
            }
        }
        for &(dim, cx, cz) in &to_recompute {
            self.relight_chunk_borders(dim, cx, cz);
        }
    }
}

// ============================================================================
// Public Server Entrypoint & Handle
// ============================================================================

/// Entrypoint for spawning an in-process vanilla 1.8.9 integrated server.
pub struct IntegratedServer;

impl IntegratedServer {
    /// Start an integrated singleplayer server bound to `127.0.0.1:0` (ephemeral OS port)
    /// using the built-in superflat or overworld chunk generator.
    pub fn start(config: IntegratedServerConfig) -> io::Result<IntegratedServerHandle> {
        let provider: Arc<dyn ChunkProvider> = if config.superflat {
            Arc::new(SuperflatChunkProvider)
        } else {
            Arc::new(DefaultOverworldChunkProvider::new(config.seed))
        };
        Self::start_with_provider(config, provider)
    }

    /// Start an integrated singleplayer server bound to `127.0.0.1:0` with a custom
    /// [`ChunkProvider`] (for injecting `valkyria-world::worldgen::OverworldGenerator`).
    pub fn start_with_provider(
        config: IntegratedServerConfig,
        chunk_provider: Arc<dyn ChunkProvider>,
    ) -> io::Result<IntegratedServerHandle> {
        Self::start_on_addr(config, "127.0.0.1:0", chunk_provider)
    }

    /// Start an integrated singleplayer server bound to `127.0.0.1:0` with a custom
    /// [`ChunkProvider`] and explicit Anvil save directory for world/player persistence.
    pub fn start_with_save_dir(
        config: IntegratedServerConfig,
        chunk_provider: Arc<dyn ChunkProvider>,
        save_dir: PathBuf,
    ) -> io::Result<IntegratedServerHandle> {
        Self::start_on_addr_with_save_dir(config, "127.0.0.1:0", chunk_provider, Some(save_dir))
    }

    /// Start an integrated server bound to an explicit socket address (e.g. `"127.0.0.1:0"`
    /// or `"0.0.0.0:25565"` for direct LAN publishing) with a custom [`ChunkProvider`].
    pub fn start_on_addr<A: std::net::ToSocketAddrs>(
        config: IntegratedServerConfig,
        addr: A,
        chunk_provider: Arc<dyn ChunkProvider>,
    ) -> io::Result<IntegratedServerHandle> {
        let save_dir = chunk_provider.save_dir().map(Path::to_path_buf);
        Self::start_on_addr_with_save_dir(config, addr, chunk_provider, save_dir)
    }

    /// Start an integrated server bound to an explicit socket address with a custom
    /// [`ChunkProvider`] and optional Anvil save directory (`level.dat`, `region/*.mca`, `playerdata/*.dat`).
    pub fn start_on_addr_with_save_dir<A: std::net::ToSocketAddrs>(
        config: IntegratedServerConfig,
        addr: A,
        chunk_provider: Arc<dyn ChunkProvider>,
        save_dir: Option<PathBuf>,
    ) -> io::Result<IntegratedServerHandle> {
        let listener = TcpListener::bind(addr)?;
        let local_addr = listener.local_addr()?;
        let port = local_addr.port();

        let shared = Arc::new(SharedServerState {
            running: AtomicBool::new(true),
            paused: AtomicBool::new(config.paused),
            tick_count: AtomicU64::new(0),
            world_age: AtomicI64::new(0),
            world_time: AtomicI64::new(0),
            online_players: AtomicUsize::new(0),
            max_players: AtomicUsize::new(usize::from(DEFAULT_MAX_PLAYERS)),
            lan_port: AtomicU16::new(0),
            motd: Mutex::new(config.world_name.clone()),
            player_names_snapshot: Mutex::new(Vec::new()),
            compression_threshold: DEFAULT_COMPRESSION_THRESHOLD,
            access_control: Arc::new(Mutex::new(ServerAccessControl::default())),
        });

        let (event_tx, event_rx) = mpsc::channel::<ServerEvent>();

        // Spawn primary loopback accept loop thread.
        let accept_handle = spawn_accept_thread(
            "Integrated Server Accept".to_string(),
            listener,
            Arc::clone(&shared),
            event_tx.clone(),
        )?;

        let lan_accept_handles = Arc::new(Mutex::new(vec![accept_handle]));

        // Spawn the 20 TPS "Integrated Server" tick loop thread.
        let tick_shared = Arc::clone(&shared);
        let lan_ctx = LanPublishCtx {
            shared: Arc::clone(&shared),
            event_tx: event_tx.clone(),
            accept_handles: Arc::clone(&lan_accept_handles),
        };
        let tick_handle = thread::Builder::new()
            .name("Integrated Server".to_string())
            .spawn(move || {
                run_server_loop(config, chunk_provider, save_dir, tick_shared, event_rx, lan_ctx);
            })?;

        Ok(IntegratedServerHandle {
            port,
            shared,
            event_tx,
            tick_handle: Mutex::new(Some(tick_handle)),
            accept_handles: lan_accept_handles,
        })
    }
}

/// Thread-safe handle to a running in-process [`IntegratedServer`].
pub struct IntegratedServerHandle {
    pub(crate) port: u16,
    pub(crate) shared: Arc<SharedServerState>,
    pub(crate) event_tx: mpsc::Sender<ServerEvent>,
    pub(crate) tick_handle: Mutex<Option<JoinHandle<()>>>,
    pub(crate) accept_handles: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

impl IntegratedServerHandle {
    /// Returns the local TCP port the integrated server is listening on (`127.0.0.1:<port>`).
    #[inline]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Returns the published LAN TCP port if [`Self::share_to_lan`] has been called.
    #[inline]
    pub fn lan_port(&self) -> Option<u16> {
        let p = self.shared.lan_port.load(Ordering::Acquire);
        (p != 0).then_some(p)
    }

    /// Returns `true` while the `"Integrated Server"` background loop is active.
    #[inline]
    pub fn is_running(&self) -> bool {
        self.shared.running.load(Ordering::Acquire)
    }

    /// Pause or resume the integrated server (exact vanilla 1.8.9 Esc singleplayer pause).
    ///
    /// While paused, world ticks, `world_age`, and `time_of_day` stop advancing, while
    /// network keep-alives and control events continue to be serviced.
    #[inline]
    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Release);
    }

    /// Returns `true` when the integrated server is paused.
    #[inline]
    pub fn is_paused(&self) -> bool {
        self.shared.paused.load(Ordering::Acquire)
    }

    /// Returns the number of unpaused 50ms simulation ticks executed so far.
    #[inline]
    pub fn tick_count(&self) -> u64 {
        self.shared.tick_count.load(Ordering::Acquire)
    }

    /// Returns the current world time of day (`time_of_day` sent in `S03PacketTimeUpdate`).
    #[inline]
    pub fn world_time(&self) -> i64 {
        self.shared.world_time.load(Ordering::Acquire)
    }

    /// Returns the total elapsed world age in ticks (`world_age` sent in `S03PacketTimeUpdate`).
    #[inline]
    pub fn world_age(&self) -> i64 {
        self.shared.world_age.load(Ordering::Acquire)
    }

    /// Returns the number of currently connected Play-state players.
    #[inline]
    pub fn online_player_count(&self) -> usize {
        self.shared.online_players.load(Ordering::Acquire)
    }

    /// Publish this integrated server to LAN (`IntegratedServer.java::shareToLAN`),
    /// binding an additional listener on `0.0.0.0:<port>` (or an ephemeral port when `None`)
    /// and spawning the vanilla UDP multicast announcer (`224.0.2.60:4445` every 1.5s).
    pub fn share_to_lan(
        &self,
        port: Option<u16>,
        gamemode: u8,
        allow_cheats: bool,
    ) -> io::Result<u16> {
        start_lan_publish(
            port,
            gamemode,
            allow_cheats,
            &self.shared,
            &self.event_tx,
            &self.accept_handles,
        )
    }

    /// Open this integrated server to LAN (`IntegratedServer.java::shareToLAN`),
    /// binding a `0.0.0.0:0` TCP listener forwarding into the server loop AND spawning
    /// a background UDP multicast announcer sending `[MOTD]<world>[/MOTD][AD]<port>[/AD]`
    /// to `224.0.2.60:4445` every 1.5s until shutdown.
    pub fn open_to_lan(&self, gamemode: u8, allow_cheats: bool) -> Result<u16, String> {
        self.share_to_lan(None, gamemode, allow_cheats)
            .map_err(|e| e.to_string())
    }

    /// Trigger an immediate world & player save when a `save_dir` is configured.
    pub fn save_world_now(&self) {
        let _ = self.event_tx.send(ServerEvent::SaveWorld);
    }

    /// Update world difficulty directly on the integrated server (`IntegratedServer.setDifficultyForAllWorlds`,
    /// `GuiOptions.java:162-167`), broadcasting `S41PacketServerDifficulty` regardless of `allow_cheats`.
    pub fn set_difficulty(&self, difficulty: u8) {
        let _ = self.event_tx.send(ServerEvent::SetDifficulty(difficulty.min(3)));
    }

    /// Override the maximum concurrent player limit (used in integration tests).
    #[cfg(test)]
    pub(crate) fn set_max_players(&self, max: usize) {
        self.shared.max_players.store(max, Ordering::Release);
    }

    /// Gracefully shut down the integrated server: sends `S40PacketDisconnect` to all players,
    /// stops all acceptors, and joins the `"Integrated Server"` background thread.
    pub fn shutdown(&self) {
        let was_running = self.shared.running.swap(false, Ordering::AcqRel);
        let _ = self.event_tx.send(ServerEvent::Shutdown);

        if was_running {
            // Wake blocking accept() calls on loopback & optional LAN listeners.
            let _ = TcpStream::connect_timeout(
                &SocketAddr::from(([127, 0, 0, 1], self.port)),
                Duration::from_millis(100),
            );
            let lan = self.shared.lan_port.load(Ordering::Acquire);
            if lan != 0 {
                let _ = TcpStream::connect_timeout(
                    &SocketAddr::from(([127, 0, 0, 1], lan)),
                    Duration::from_millis(100),
                );
            }
        }

        if let Ok(mut guard) = self.tick_handle.lock()
            && let Some(h) = guard.take()
        {
            let _ = h.join();
        }
        if let Ok(mut guard) = self.accept_handles.lock() {
            for h in guard.drain(..) {
                let _ = h.join();
            }
        }
    }
}

impl Drop for IntegratedServerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

// ============================================================================
// Internal Shared State & IPC Events
// ============================================================================

/// Exact vanilla 1.8.9 `DedicatedPlayerList` / `ServerConfigurationManager` access control
/// (`DedicatedPlayerList.java:134-146`, `ServerConfigurationManager.java:291-320`):
/// ban list, whitelist (bypassed by ops), and player-limit bypass for ops.
#[derive(Debug, Default)]
pub(crate) struct ServerAccessControl {
    pub(crate) whitelist_enabled: bool,
    pub(crate) whitelist: std::collections::HashSet<String>,
    pub(crate) ops: std::collections::HashSet<String>,
    pub(crate) banned_players: std::collections::HashMap<String, String>,
}

impl ServerAccessControl {
    pub(crate) fn check_login_allowed(
        &self,
        username: &str,
        is_duplicate: bool,
        online_now: usize,
        max_players: usize,
    ) -> Result<(), String> {
        let lower = username.to_ascii_lowercase();
        if let Some(reason) = self.banned_players.get(&lower) {
            return Err(format!("You are banned from this server!\nReason: {reason}"));
        }
        let is_op = self.ops.contains(&lower);
        if self.whitelist_enabled && !is_op && !self.whitelist.contains(&lower) {
            return Err("You are not white-listed on this server!".to_string());
        }
        if !is_duplicate && online_now >= max_players && !is_op {
            return Err("The server is full!".to_string());
        }
        Ok(())
    }
}

pub(crate) struct SharedServerState {
    pub(crate) running: AtomicBool,
    pub(crate) paused: AtomicBool,
    pub(crate) tick_count: AtomicU64,
    pub(crate) world_age: AtomicI64,
    pub(crate) world_time: AtomicI64,
    pub(crate) online_players: AtomicUsize,
    pub(crate) max_players: AtomicUsize,
    pub(crate) lan_port: AtomicU16,
    pub(crate) motd: Mutex<String>,
    pub(crate) player_names_snapshot: Mutex<Vec<(String, String)>>, // (username, uuid_str)
    pub(crate) compression_threshold: i32,
    pub(crate) access_control: Arc<Mutex<ServerAccessControl>>,
}

#[derive(Clone)]
pub(crate) struct LanPublishCtx {
    pub(crate) shared: Arc<SharedServerState>,
    pub(crate) event_tx: mpsc::Sender<ServerEvent>,
    pub(crate) accept_handles: Arc<Mutex<Vec<JoinHandle<()>>>>,
}

pub(crate) fn start_lan_publish(
    port: Option<u16>,
    gamemode: u8,
    allow_cheats: bool,
    shared: &Arc<SharedServerState>,
    event_tx: &mpsc::Sender<ServerEvent>,
    accept_handles: &Arc<Mutex<Vec<JoinHandle<()>>>>,
) -> io::Result<u16> {
    let existing = shared.lan_port.load(Ordering::Acquire);
    if existing != 0 {
        return Ok(existing);
    }
    let bind_port = port.unwrap_or(0);
    let listener = TcpListener::bind(("0.0.0.0", bind_port))?;
    let actual_port = listener.local_addr()?.port();

    let accept_handle = spawn_accept_thread(
        format!("Integrated Server LAN :{actual_port}"),
        listener,
        Arc::clone(shared),
        event_tx.clone(),
    )?;

    // Spawn vanilla 1.8.9 ThreadLanServerPing UDP multicast announcer (`224.0.2.60:4445` every 1.5s).
    let announce_shared = Arc::clone(shared);
    let announce_handle = thread::Builder::new()
        .name(format!("Integrated Server LAN Ping :{actual_port}"))
        .spawn(move || {
            let Ok(sock) = UdpSocket::bind("0.0.0.0:0") else {
                return;
            };
            let _ = sock.set_multicast_ttl_v4(4);
            let target = "224.0.2.60:4445";
            while announce_shared.running.load(Ordering::Acquire) {
                let motd = announce_shared
                    .motd
                    .lock()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| "Singleplayer".to_string());
                let msg = format!("[MOTD]{motd}[/MOTD][AD]{actual_port}[/AD]");
                let _ = sock.send_to(msg.as_bytes(), target);
                // Sleep 1.5s in 100ms slices so shutdown() joins promptly.
                for _ in 0..15 {
                    if !announce_shared.running.load(Ordering::Acquire) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
        })?;

    if let Ok(mut list) = accept_handles.lock() {
        list.push(accept_handle);
        list.push(announce_handle);
    }
    shared.lan_port.store(actual_port, Ordering::Release);
    let _ = event_tx.send(ServerEvent::UpdateLanSettings {
        gamemode: gamemode & 0x03,
        allow_cheats,
    });
    Ok(actual_port)
}


pub(crate) fn spawn_accept_thread(
    name: String,
    listener: TcpListener,
    shared: Arc<SharedServerState>,
    event_tx: mpsc::Sender<ServerEvent>,
) -> io::Result<JoinHandle<()>> {
    thread::Builder::new().name(name).spawn(move || {
        while shared.running.load(Ordering::Acquire) {
            match listener.accept() {
                Ok((stream, _peer)) => {
                    if !shared.running.load(Ordering::Acquire) {
                        let _ = stream.shutdown(Shutdown::Both);
                        break;
                    }
                    let shared_clone = Arc::clone(&shared);
                    let tx_clone = event_tx.clone();
                    let _ = thread::Builder::new()
                        .name("Integrated Server Handshake".to_string())
                        .spawn(move || {
                            handle_incoming_connection(stream, shared_clone, tx_clone);
                        });
                }
                Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    })
}

pub(crate) fn handle_incoming_connection(
    mut stream: TcpStream,
    shared: Arc<SharedServerState>,
    event_tx: mpsc::Sender<ServerEvent>,
) {
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    // 0. Exact vanilla `PingResponseHandler` (`PingResponseHandler.java:22-117`, `NetworkSystem.java:90`):
    //    peek the first byte before VarInt framing; `0xFE` is a legacy pre-1.7 Server List Ping!
    let mut first = [0u8; 1];
    if stream.peek(&mut first).ok() == Some(1) && first[0] == 0xFE {
        handle_legacy_ping_connection(&mut stream, &shared);
        return;
    }

    // 1. Read C00Handshake (uncompressed).
    let (hs_id, hs_payload) = match read_packet(&mut stream, None) {
        Ok(pkt) => pkt,
        Err(_) => return,
    };
    if hs_id != 0x00 {
        return;
    }

    let mut cur = Cursor::new(hs_payload.as_slice());
    let Ok(protocol_version) = read_varint(&mut cur) else {
        return;
    };
    let Ok(_server_addr) = read_string_max(&mut cur, 255) else {
        return;
    };
    let mut port_bytes = [0u8; 2];
    if cur.read_exact(&mut port_bytes).is_err() {
        return;
    }
    let Ok(next_state) = read_varint(&mut cur) else {
        return;
    };

    match next_state {
        1 => handle_status_connection(&mut stream, &shared),
        2 => {
            // Vanilla `NetHandlerHandshakeTCP.processHandshake`: reject mismatched protocol IMMEDIATELY
            // upon receiving `C00Handshake(next_state=2)` before reading `C00LoginStart`!
            if protocol_version != PROTOCOL_VERSION_189 {
                let msg = if protocol_version < PROTOCOL_VERSION_189 {
                    r#"{"text":"Outdated client! Please use 1.8.9"}"#
                } else {
                    r#"{"text":"Outdated server! I'm still on 1.8.9"}"#
                };
                let mut disc = Vec::new();
                if write_string(&mut disc, msg).is_ok() {
                    let _ = write_packet_compressed(&mut stream, 0x00, &disc, None);
                    let _ = stream.flush();
                }
                return;
            }
            handle_login_connection(stream, shared, event_tx);
        }
        _ => {}
    }
}

/// Encodes a vanilla 1.8.9 `PingResponseHandler` UTF-16BE legacy kick packet (`0xFF` + u16 char len + UTF-16BE)
/// for `<1.3.x` (`[0xFE]`), `1.4-1.5.x` (`[0xFE, 0x01]`), and `1.6` (`[0xFE, 0x01, 0xFA, "MC|PingHost", ...]`)
/// legacy Server List Pings (`PingResponseHandler.java:29-117`).
pub fn encode_legacy_ping_response(
    packet: &[u8],
    motd: &str,
    online: usize,
    max_players: usize,
) -> Option<Vec<u8>> {
    if packet.first() != Some(&0xFE) {
        return None;
    }
    let rest = &packet[1..];
    let text = match rest.len() {
        0 => format!("{motd}\u{00A7}{online}\u{00A7}{max_players}"),
        1 => {
            if rest[0] != 0x01 {
                return None;
            }
            format!("\u{00A7}1\0127\01.8.9\0{motd}\0{online}\0{max_players}")
        }
        _ => {
            // Exact `PingResponseHandler.java:59-69` 1.6 legacy ping validation:
            // [0x01, 0xFA, u16_be("MC|PingHost".len), UTF-16BE("MC|PingHost"), u16_be(payload_len),
            //  u8(proto >= 73), u16_be(host_chars), UTF-16BE(host), i32_be(port <= 65535)]
            if rest.len() < 4 || rest[0] != 0x01 || rest[1] != 0xFA {
                return None;
            }
            let chan_chars = u16::from_be_bytes([rest[2], rest[3]]) as usize;
            let chan_bytes = chan_chars.checked_mul(2)?;
            let mut pos = 4usize;
            if rest.len() < pos + chan_bytes + 2 {
                return None;
            }
            let chan_u16: Vec<u16> = rest[pos..pos + chan_bytes]
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            if String::from_utf16(&chan_u16).ok().as_deref() != Some("MC|PingHost") {
                return None;
            }
            pos += chan_bytes;
            let payload_len = u16::from_be_bytes([rest[pos], rest[pos + 1]]) as usize;
            pos += 2;
            if rest.len() < pos + 3 {
                return None;
            }
            let proto = rest[pos];
            pos += 1;
            if proto < 73 {
                return None;
            }
            let host_chars = u16::from_be_bytes([rest[pos], rest[pos + 1]]) as usize;
            let host_bytes = host_chars.checked_mul(2)?;
            pos += 2;
            if 3 + host_bytes + 4 != payload_len || rest.len() != pos + host_bytes + 4 {
                return None;
            }
            pos += host_bytes;
            let port = i32::from_be_bytes([rest[pos], rest[pos + 1], rest[pos + 2], rest[pos + 3]]);
            if port > 65535 {
                return None;
            }
            format!("\u{00A7}1\0127\01.8.9\0{motd}\0{online}\0{max_players}")
        }
    };
    let utf16: Vec<u16> = text.encode_utf16().collect();
    let char_len = u16::try_from(utf16.len()).ok()?;
    let mut out = Vec::with_capacity(3 + utf16.len() * 2);
    out.push(0xFF);
    out.extend_from_slice(&char_len.to_be_bytes());
    for unit in utf16 {
        out.extend_from_slice(&unit.to_be_bytes());
    }
    Some(out)
}

pub(crate) fn handle_legacy_ping_connection(stream: &mut TcpStream, shared: &SharedServerState) {
    let mut buf = [0u8; 256];
    let Ok(n) = stream.read(&mut buf) else {
        return;
    };
    if n == 0 {
        return;
    }
    let online = shared.online_players.load(Ordering::Acquire);
    let max_p = shared.max_players.load(Ordering::Acquire);
    let motd = shared
        .motd
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| "Integrated Server".to_string());
    if let Some(resp) = encode_legacy_ping_response(&buf[..n], &motd, online, max_p) {
        let _ = stream.write_all(&resp);
        let _ = stream.flush();
    }
}

pub(crate) fn handle_status_connection(stream: &mut TcpStream, shared: &SharedServerState) {
    // Expect C00 Status Request (id = 0x00).
    let Ok((req_id, _)) = read_packet(stream, None) else {
        return;
    };
    if req_id != 0x00 {
        return;
    }

    let online = shared.online_players.load(Ordering::Acquire);
    let motd = shared
        .motd
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| "Integrated Server".to_string());
    let sample_entries: Vec<String> = shared
        .player_names_snapshot
        .lock()
        .map(|g| {
            // Exact vanilla `MinecraftServer.tick` (`MinecraftServer.java:488`):
            // cap status ping `players.sample` at `Math.min(playerCount, 12)`.
            g.iter()
                .take(12)
                .map(|(name, uuid)| {
                    format!(
                        r#"{{"name":"{}","id":"{}"}}"#,
                        escape_json_str(name),
                        escape_json_str(uuid)
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    let max_p = shared.max_players.load(Ordering::Acquire);
    let status_json = format!(
        r#"{{"version":{{"name":"1.8.9","protocol":{}}},"players":{{"max":{},"online":{},"sample":[{}]}},"description":{{"text":"{}"}}}}"#,
        PROTOCOL_VERSION_189,
        max_p,
        online,
        sample_entries.join(","),
        escape_json_str(&motd)
    );

    let mut resp = Vec::new();
    if write_string(&mut resp, &status_json).is_err() {
        return;
    }
    if write_packet_compressed(stream, 0x00, &resp, None).is_err() || stream.flush().is_err() {
        return;
    }

    // Optional C01 Ping -> S01 Pong (exact 8-byte token echo).
    if let Ok((0x01, ping_payload)) = read_packet(stream, None)
        && ping_payload.len() == 8
    {
        let _ = write_packet_compressed(stream, 0x01, &ping_payload, None);
        let _ = stream.flush();
    }
}

pub(crate) fn handle_login_connection(
    mut stream: TcpStream,
    shared: Arc<SharedServerState>,
    event_tx: mpsc::Sender<ServerEvent>,
) {
    // Expect C00 Login Start (username, max 16 chars per vanilla C00PacketLoginStart).
    let Ok((login_id, login_payload)) = read_packet(&mut stream, None) else {
        return;
    };
    if login_id != 0x00 {
        return;
    }
    let Ok(username) = read_string_max(&mut Cursor::new(login_payload.as_slice()), 16) else {
        let mut disc = Vec::new();
        if write_string(&mut disc, r#"{"text":"Invalid username"}"#).is_ok() {
            let _ = write_packet_compressed(&mut stream, 0x00, &disc, None);
            let _ = stream.flush();
        }
        return;
    };
    if username.is_empty() {
        let mut disc = Vec::new();
        if write_string(&mut disc, r#"{"text":"Invalid username"}"#).is_ok() {
            let _ = write_packet_compressed(&mut stream, 0x00, &disc, None);
            let _ = stream.flush();
        }
        return;
    }

    // Compute exact vanilla 1.8.9 offline UUID v3 ("OfflinePlayer:<name>").
    let uuid_str = offline_uuid(&username);
    let uuid_bytes = parse_uuid_bytes(&uuid_str);

    // Enforce ban list, whitelist, and `max_players` (`DedicatedPlayerList.java:134-146`,
    // `ServerConfigurationManager.allowUserToConnect`): ops bypass whitelist & player cap,
    // and duplicate username/UUID proceeds so `PlayerJoined` evicts the prior session cleanly!
    let is_duplicate = shared
        .player_names_snapshot
        .lock()
        .map(|g| g.iter().any(|(n, u)| n.eq_ignore_ascii_case(&username) || u == &uuid_str))
        .unwrap_or(false);
    let max_p = shared.max_players.load(Ordering::Acquire);
    let online_now = shared.online_players.load(Ordering::Acquire);
    let login_check = shared
        .access_control
        .lock()
        .map(|ac| ac.check_login_allowed(&username, is_duplicate, online_now, max_p))
        .unwrap_or(Ok(()));
    if let Err(reason) = login_check {
        let mut disc = Vec::new();
        let json = format!(r#"{{"text":"{}"}}"#, escape_json_str(&reason));
        if write_string(&mut disc, &json).is_ok() {
            let _ = write_packet_compressed(&mut stream, 0x00, &disc, None);
            let _ = stream.flush();
        }
        return;
    }

    // Send S03PacketEnableCompression only when `compression_threshold >= 0` (`NetHandlerLoginServer.java:105`).
    let threshold = shared.compression_threshold;
    let compression = if threshold >= 0 {
        let mut comp = Vec::new();
        if write_varint(&mut comp, threshold).is_err()
            || write_packet_compressed(&mut stream, 0x03, &comp, None).is_err()
        {
            return;
        }
        Some(threshold)
    } else {
        None
    };

    // Send S02PacketLoginSuccess(uuid, username) with compression active (if enabled).
    let mut succ = Vec::new();
    if write_string(&mut succ, &uuid_str).is_err()
        || write_string(&mut succ, &username).is_err()
        || write_packet_compressed(&mut stream, 0x02, &succ, compression).is_err()
        || stream.flush().is_err()
    {
        return;
    }

    // Transition to Play-state RX & TX worker threads with a 30s vanilla read timeout (`ReadTimeoutHandler(30)`).
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let Ok(read_stream) = stream.try_clone() else {
        return;
    };
    let write_stream = stream;

    let conn_id = NEXT_CONN_ID.fetch_add(1, Ordering::Relaxed);
    let (writer_tx, writer_rx) = mpsc::channel::<WriterCmd>();

    // Spawn per-client writer thread.
    let _ = thread::Builder::new()
        .name(format!("Integrated Server TX #{conn_id}"))
        .spawn(move || {
            let mut writer = BufWriter::with_capacity(32 * 1024, write_stream);
            while let Ok(cmd) = writer_rx.recv() {
                match cmd {
                    WriterCmd::Send(pkt) => {
                        if write_packet_compressed(&mut writer, pkt.id, &pkt.payload, compression)
                            .is_err()
                            || writer.flush().is_err()
                        {
                            break;
                        }
                    }
                    WriterCmd::DisconnectAndClose(pkt) => {
                        let _ =
                            write_packet_compressed(&mut writer, pkt.id, &pkt.payload, compression);
                        let _ = writer.flush();
                        break;
                    }
                }
            }
            match writer.into_inner() {
                Ok(sock) => {
                    let _ = sock.shutdown(Shutdown::Both);
                }
                Err(err) => {
                    let _ = err.into_inner().get_ref().shutdown(Shutdown::Both);
                }
            }
        });

    // Register player with main 20 TPS loop BEFORE starting Play packet reader.
    if event_tx
        .send(ServerEvent::PlayerJoined {
            conn_id,
            username,
            uuid_str,
            uuid_bytes,
            tx: writer_tx,
        })
        .is_err()
    {
        return;
    }

    // Spawn per-client reader thread (30s read timeout, tolerant of singleplayer pause).
    let rx_shared = Arc::clone(&shared);
    let _ = thread::Builder::new()
        .name(format!("Integrated Server RX #{conn_id}"))
        .spawn(move || {
            let mut reader = BufReader::with_capacity(16 * 1024, read_stream);
            while rx_shared.running.load(Ordering::Acquire) {
                let (id, payload) = match read_packet(&mut reader, compression) {
                    Ok(pkt) => pkt,
                    Err(ProtoError::Io(ref e))
                        if matches!(
                            e.kind(),
                            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                        ) =>
                    {
                        if rx_shared.paused.load(Ordering::Acquire) {
                            continue;
                        }
                        break;
                    }
                    Err(_) => break,
                };
                if let Ok(decoded) = decode_client_packet(id, &payload)
                    && event_tx
                        .send(ServerEvent::PacketReceived {
                            conn_id,
                            packet: decoded,
                        })
                        .is_err()
                {
                    break;
                }
            }
            let _ = event_tx.send(ServerEvent::PlayerDisconnected { conn_id });
        });
}



pub mod direct_harness;
pub use direct_harness::{CapturedS2C, DirectServerHarness};

mod ai_exec;
mod ai_tasks;
mod blocks;
mod commands;
mod entities;
mod inventory;
mod mobs;
mod packets;
mod player;
mod redstone;
mod util;
mod world_state;

#[cfg(test)]
mod tests;

pub(crate) use ai_exec::*;
pub(crate) use ai_tasks::*;
pub(crate) use blocks::*;
pub(crate) use commands::*;
pub(crate) use entities::*;
pub(crate) use inventory::*;
pub(crate) use mobs::*;
pub(crate) use packets::*;
pub(crate) use player::*;
pub(crate) use redstone::*;
pub(crate) use util::*;
pub(crate) use world_state::*;
