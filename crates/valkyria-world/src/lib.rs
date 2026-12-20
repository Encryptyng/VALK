//! Minecraft 1.8.9 chunk and section data model.
//!
//! Matches 1.8.9's exact block-state encoding: `u16 = (block_id << 4) | metadata`,
//! 4-bit nibble lighting (`NibbleArray.java`), and S21/S26 chunk wire format (`Chunk.java::fillChunk`).

pub mod block_registry;
pub mod block_shapes;
pub mod fluid_and_crops;
pub mod interactions;
pub mod lighting;
pub mod loot_tables;
pub mod mechanics;
pub mod mining;
pub mod physics_bridge;
pub mod redstone;
pub mod tile_entity_store;
pub mod world_events;
pub mod worldgen;

pub use worldgen::biomes;
pub use worldgen::biomes::layers as gen_layer;

/// Backwards-compatible alias re-exporting all simulation mechanics from [`mechanics`].
pub mod wave6_mechanics {
    pub use crate::mechanics::*;
}

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};
use valkyria_core::{BlockPos, ChunkPos};

/// Ultra-fast 64-bit FxHash-style integer hasher for trusted internal world/chunk coordinate maps
/// (`ChunkPos`, `BlockPos`), replacing cryptographic SipHash on hot `get_block` / `get_light` /
/// culling lookups for a 3-5× speedup with zero external crate dependencies.
#[derive(Default)]
pub struct FastHasher {
    hash: u64,
}

impl FastHasher {
    const K: u64 = 0x517c_c1b7_2722_0a95;

    #[inline]
    fn add_word(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(5) ^ word).wrapping_mul(Self::K);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn finish(&self) -> u64 {
        self.hash
    }

    #[inline]
    fn write(&mut self, mut bytes: &[u8]) {
        while bytes.len() >= 8 {
            let w = u64::from_ne_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ]);
            self.add_word(w);
            bytes = &bytes[8..];
        }
        if bytes.len() >= 4 {
            let w = u32::from_ne_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as u64;
            self.add_word(w);
            bytes = &bytes[4..];
        }
        if bytes.len() >= 2 {
            let w = u16::from_ne_bytes([bytes[0], bytes[1]]) as u64;
            self.add_word(w);
            bytes = &bytes[2..];
        }
        if let Some(&b) = bytes.first() {
            self.add_word(b as u64);
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) {
        self.add_word(i as u64);
    }

    #[inline]
    fn write_u16(&mut self, i: u16) {
        self.add_word(i as u64);
    }

    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.add_word(i as u64);
    }

    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.add_word(i);
    }

    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.add_word(i as u64);
    }

    #[inline]
    fn write_i32(&mut self, i: i32) {
        self.add_word(i as u32 as u64);
    }

    #[inline]
    fn write_i64(&mut self, i: i64) {
        self.add_word(i as u64);
    }
}

/// Zero-sized `BuildHasher` producing [`FastHasher`] instances.
#[derive(Clone, Copy, Default, Debug)]
pub struct FastBuildHasher;

impl BuildHasher for FastBuildHasher {
    type Hasher = FastHasher;

    #[inline]
    fn build_hasher(&self) -> Self::Hasher {
        FastHasher::default()
    }
}

pub type FastHashMap<K, V> = HashMap<K, V, FastBuildHasher>;
pub type FastHashSet<T> = HashSet<T, FastBuildHasher>;

pub use block_registry::{
    BLOCK_ID_COUNT, BlockProps, BlockShape, LILY_PAD_ITEM_COLOR_HEX, LILY_PAD_WORLD_COLOR_HEX,
    RenderLayer, TintKind, block_props, face_texture_and_tint, fixed_block_tint_rgb, is_door_id,
    is_fence_gate_id, is_fragile_boat_obstacle_id, is_rail_block_id, is_single_slab_id,
    is_stairs_id, is_wood_fence_id, is_wooden_door_id, lily_pad_color, stem_color, stem_color_hex,
};
pub use mining::{
    BLOCK_HIT_DELAY_TICKS, BlockBreakTracker, MiningEvent, MiningProps, ToolKind, mining_props,
    tool_speed_for_item,
};
pub use physics_bridge::{BlockHit, raycast_blocks};

pub const SECTION_SIZE: usize = 16;
pub const SECTION_VOLUME: usize = 16 * 16 * 16;
pub const NIBBLE_LEN: usize = SECTION_VOLUME / 2;
pub const SECTIONS_PER_CHUNK: usize = 16;

/// Classic 1.8.9 numeric block IDs (`(id << 4) | meta`).
pub mod blocks {
    pub const AIR: u16 = 0;
    pub const STONE: u16 = 1 << 4;
    pub const GRASS: u16 = 2 << 4;
    pub const DIRT: u16 = 3 << 4;
    pub const COBBLESTONE: u16 = 4 << 4;
    pub const OAK_PLANKS: u16 = 5 << 4;
    pub const BEDROCK: u16 = 7 << 4;
    pub const WATER: u16 = 9 << 4;
    pub const SAND: u16 = 12 << 4;
    pub const OAK_LOG: u16 = 17 << 4;
    pub const OAK_LEAVES: u16 = 18 << 4;
    pub const GLASS: u16 = 20 << 4;
    pub const BRICK: u16 = 45 << 4;
    pub const GLOWSTONE: u16 = 89 << 4;

    #[inline]
    pub const fn block_id(state: u16) -> u16 {
        state >> 4
    }

    #[inline]
    pub const fn meta(state: u16) -> u8 {
        (state & 0xF) as u8
    }

    #[inline]
    pub const fn is_opaque(state: u16) -> bool {
        crate::block_registry::block_props(state).opaque
    }
}

/// One 16x16x16 chunk section (`ExtendedBlockStorage` in 1.8.9).
pub struct ChunkSection {
    /// Indexed as `(y << 8) | (z << 4) | x`.
    pub states: Box<[u16; SECTION_VOLUME]>,
    /// 4-bit nibble array matching `net.minecraft.world.chunk.NibbleArray`.
    pub block_light: Box<[u8; NIBBLE_LEN]>,
    /// 4-bit nibble array matching `net.minecraft.world.chunk.NibbleArray`.
    /// Initialized to `0xFF` (sky light 15) for showcase/fallback or loaded from server.
    pub sky_light: Box<[u8; NIBBLE_LEN]>,
    pub non_air_count: u16,
    pub dirty: bool,
}

impl ChunkSection {
    pub fn new_empty() -> Self {
        Self {
            states: Box::new([blocks::AIR; SECTION_VOLUME]),
            block_light: Box::new([0u8; NIBBLE_LEN]),
            sky_light: Box::new([0xFFu8; NIBBLE_LEN]),
            non_air_count: 0,
            dirty: false,
        }
    }

    #[inline]
    pub const fn index(x: usize, y: usize, z: usize) -> usize {
        (y << 8) | (z << 4) | x
    }

    #[inline]
    fn get_nibble(data: &[u8; NIBBLE_LEN], idx: usize) -> u8 {
        let byte = data[idx >> 1];
        if (idx & 1) == 0 {
            byte & 0x0F
        } else {
            (byte >> 4) & 0x0F
        }
    }

    #[inline]
    fn set_nibble(data: &mut [u8; NIBBLE_LEN], idx: usize, val: u8) {
        let byte_idx = idx >> 1;
        let clamped = val & 0x0F;
        if (idx & 1) == 0 {
            data[byte_idx] = (data[byte_idx] & 0xF0) | clamped;
        } else {
            data[byte_idx] = (data[byte_idx] & 0x0F) | (clamped << 4);
        }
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
            let prev_air = blocks::block_id(prev) == 0;
            let next_air = blocks::block_id(state) == 0;
            if prev_air && !next_air {
                self.non_air_count += 1;
            } else if !prev_air && next_air {
                self.non_air_count = self.non_air_count.saturating_sub(1);
            }
            self.states[idx] = state;
            self.dirty = true;
        }
    }

    #[inline]
    pub fn get_block_light(&self, x: usize, y: usize, z: usize) -> u8 {
        Self::get_nibble(&self.block_light, Self::index(x, y, z))
    }

    #[inline]
    pub fn set_block_light(&mut self, x: usize, y: usize, z: usize, val: u8) {
        Self::set_nibble(&mut self.block_light, Self::index(x, y, z), val);
        self.dirty = true;
    }

    #[inline]
    pub fn get_sky_light(&self, x: usize, y: usize, z: usize) -> u8 {
        Self::get_nibble(&self.sky_light, Self::index(x, y, z))
    }

    #[inline]
    pub fn get_light(&self, x: usize, y: usize, z: usize) -> (u8, u8) {
        let idx = Self::index(x, y, z);
        let byte_idx = idx >> 1;
        let shift = (idx & 1) << 2;
        (
            (self.block_light[byte_idx] >> shift) & 0x0F,
            (self.sky_light[byte_idx] >> shift) & 0x0F,
        )
    }

    #[inline]
    pub fn set_sky_light(&mut self, x: usize, y: usize, z: usize, val: u8) {
        Self::set_nibble(&mut self.sky_light, Self::index(x, y, z), val);
        self.dirty = true;
    }

    /// Recomputes `non_air_count` across all 4096 entries (matches `ExtendedBlockStorage::removeInvalidBlocks`).
    pub fn recount_non_air(&mut self) {
        let mut count: u16 = 0;
        for &state in self.states.iter() {
            if blocks::block_id(state) != 0 {
                count += 1;
            }
        }
        self.non_air_count = count;
    }
}

/// Full 16x256x16 chunk column.
pub struct ChunkColumn {
    pub pos: ChunkPos,
    pub sections: [Option<ChunkSection>; SECTIONS_PER_CHUNK],
    pub biomes: [u8; 256],
    pub dirty: bool,
    pub has_sky: bool,
    /// Per-chunk Flower Pot (`140`) TileEntity contents `(item_id, meta)` keyed by `[lx, wy, lz]`.
    pub flower_pots: HashMap<[u8; 3], (u16, u8)>,
    /// Monotonic content revision bumped whenever blocks, lighting, biomes, or flower pots change.
    /// Used by the multi-threaded chunk mesher pool to share immutable `Arc` neighbor snapshots
    /// with O(1) ref-count clones instead of deep-copying 3x3 chunk neighborhoods on the main thread.
    pub version: u64,
    /// Lazy O(1) per-column precipitation height cache (`Chunk.precipitationHeightMap` in vanilla 1.8.9).
    /// `u16::MAX` = uncomputed; `0..=256` = highest `y + 1` of a movement-blocking or liquid (`8..=11`) block.
    /// Zero heap allocation or invalidation cost until rain/snow actually queries this column.
    pub precip_height_map: std::sync::OnceLock<Box<[std::sync::atomic::AtomicU16; 256]>>,
}

impl ChunkColumn {
    pub fn new(pos: ChunkPos) -> Self {
        Self {
            pos,
            sections: std::array::from_fn(|_| None),
            biomes: [1; 256], // Plains
            dirty: false,
            has_sky: true,
            flower_pots: HashMap::new(),
            version: 1,
            precip_height_map: std::sync::OnceLock::new(),
        }
    }

    /// Exact vanilla 1.8.9 `Chunk.getPrecipitationHeight` (`Chunk.java:1058-1089`, `World.java:2038-2060`):
    /// returns `top_y` (`0..=256`) where rain/snow lands at local `(x, z)` using an O(1) lazy cache.
    #[inline]
    pub fn get_precipitation_height(&self, x: usize, z: usize) -> i32 {
        use std::sync::atomic::{AtomicU16, Ordering};
        let col_idx = ((z & 15) << 4) | (x & 15);
        let table = self.precip_height_map.get_or_init(|| {
            Box::new(std::array::from_fn(|_| AtomicU16::new(u16::MAX)))
        });
        let cached = table[col_idx].load(Ordering::Relaxed);
        if cached != u16::MAX {
            return cached as i32;
        }
        let mut top_y: u16 = 0;
        'outer: for sec_idx in (0..SECTIONS_PER_CHUNK).rev() {
            let Some(sec) = &self.sections[sec_idx] else {
                continue;
            };
            if sec.non_air_count == 0 {
                continue;
            }
            let base_y = (sec_idx as u16) << 4;
            for ly in (0..16usize).rev() {
                let block_state = sec.get(x & 15, ly, z & 15);
                if block_state != blocks::AIR {
                    let props = block_props(block_state);
                    if props.solid_collision || matches!(props.id, 8..=11) {
                        top_y = base_y + (ly as u16) + 1;
                        break 'outer;
                    }
                }
            }
        }
        table[col_idx].store(top_y, Ordering::Relaxed);
        top_y as i32
    }

    /// Bumps the monotonic content revision so cached background mesher snapshots refresh this column.
    #[inline]
    pub fn bump_version(&mut self) {
        self.version = self.version.wrapping_add(1).max(1);
    }

    #[inline]
    pub fn get_block(&self, x: usize, y: usize, z: usize) -> u16 {
        if y >= 256 {
            return blocks::AIR;
        }
        match &self.sections[y >> 4] {
            Some(sec) => sec.get(x, y & 15, z),
            None => blocks::AIR,
        }
    }

    /// Computes the cumulative sky-light opacity (`0..=15`, saturated at `15`) of all blocks
    /// above section `sec_idx` in column `(x, z)`.
    ///
    /// Matches vanilla 1.8.9 (`World.java:1766-1771`): opaque light-emitting blocks
    /// (`opacity >= 15 && light_emission > 0`, e.g., glowstone, sea lantern, lit furnace)
    /// attenuate by `1` rather than blocking all sky light; a single leaf (`1`), cobweb (`1`),
    /// or 1-block water layer (`3`) only partially attenuates instead of blacking out sections below.
    #[inline]
    pub fn sky_opacity_above_section(&self, x: usize, sec_idx: usize, z: usize) -> u8 {
        let mut total: u8 = 0;
        for above_idx in ((sec_idx + 1)..SECTIONS_PER_CHUNK).rev() {
            let Some(sec) = &self.sections[above_idx] else {
                continue;
            };
            if sec.non_air_count == 0 {
                continue;
            }
            for ly in (0..16).rev() {
                let state = sec.get(x, ly, z);
                if state != blocks::AIR {
                    let props = block_props(state);
                    let raw_op = props.light_opacity.min(15);
                    let op = if raw_op >= 15 && props.light_emission > 0 {
                        1
                    } else {
                        raw_op
                    };
                    if op > 0 {
                        total = total.saturating_add(op).min(15);
                        if total >= 15 {
                            return 15;
                        }
                    }
                }
            }
        }
        total
    }

    /// Returns `true` if blocks above section `sec_idx` in column `(x, z)` completely block
    /// direct vertical sky light (cumulative opacity `>= 15`).
    #[inline]
    pub fn has_sky_occluder_above_section(&self, x: usize, sec_idx: usize, z: usize) -> bool {
        self.sky_opacity_above_section(x, sec_idx, z) >= 15
    }

    /// Allocates a new empty `ChunkSection` at `sec_idx` whose sky light is initialized from
    /// column visibility (`15 - sky_opacity_above_section`, or all `0` when `!has_sky`).
    pub fn new_section_with_sky_visibility(&self, sec_idx: usize) -> ChunkSection {
        let mut section = ChunkSection::new_empty();
        if !self.has_sky {
            section.sky_light.fill(0);
            return section;
        }
        let any_above = ((sec_idx + 1)..SECTIONS_PER_CHUNK)
            .any(|i| self.sections[i].as_ref().is_some_and(|s| s.non_air_count > 0));
        if !any_above {
            return section;
        }
        for lz in 0..16 {
            for lx in 0..16 {
                let sky = 15u8.saturating_sub(self.sky_opacity_above_section(lx, sec_idx, lz));
                if sky < 15 {
                    for ly in 0..16 {
                        section.set_sky_light(lx, ly, lz, sky);
                    }
                }
            }
        }
        section
    }

    #[inline]
    pub fn set_block(&mut self, x: usize, y: usize, z: usize, state: u16) {
        if y >= 256 {
            return;
        }
        let sec_idx = y >> 4;
        if self.sections[sec_idx].is_none() {
            if blocks::block_id(state) == 0 {
                return;
            }
            let sec = self.new_section_with_sky_visibility(sec_idx);
            self.sections[sec_idx] = Some(sec);
        }
        if let Some(sec) = &mut self.sections[sec_idx] {
            sec.set(x, y & 15, z, state);
            if let Some(map) = self.precip_height_map.get_mut() {
                *map[((z & 15) << 4) | (x & 15)].get_mut() = u16::MAX;
            }
            self.dirty = true;
            self.bump_version();
        }
    }

    #[inline]
    pub fn get_block_light(&self, x: usize, y: usize, z: usize) -> u8 {
        if y >= 256 {
            return 0;
        }
        match &self.sections[y >> 4] {
            Some(sec) => sec.get_block_light(x, y & 15, z),
            None => 0,
        }
    }

    #[inline]
    pub fn get_sky_light(&self, x: usize, y: usize, z: usize) -> u8 {
        if !self.has_sky {
            return 0;
        }
        if y >= 256 {
            return 15;
        }
        let sec_idx = y >> 4;
        match &self.sections[sec_idx] {
            Some(sec) => sec.get_sky_light(x, y & 15, z),
            None => 15u8.saturating_sub(self.sky_opacity_above_section(x, sec_idx, z)),
        }
    }

    /// Reads both `(block_light, sky_light)` in a single section lookup and nibble index calculation.
    #[inline]
    pub fn get_light(&self, x: usize, y: usize, z: usize) -> (u8, u8) {
        if y >= 256 {
            return (0, if self.has_sky { 15 } else { 0 });
        }
        let sec_idx = y >> 4;
        match &self.sections[sec_idx] {
            Some(sec) => {
                let (bl, sl) = sec.get_light(x, y & 15, z);
                (bl, if self.has_sky { sl } else { 0 })
            }
            None => (
                0,
                if self.has_sky {
                    15u8.saturating_sub(self.sky_opacity_above_section(x, sec_idx, z))
                } else {
                    0
                },
            ),
        }
    }

    /// Decode a Minecraft 1.8.9 chunk data payload byte-for-byte matching `Chunk.java::fillChunk`.
    ///
    /// Layout:
    /// 1. For each section `sec` in `0..16` with `(bitmask & (1 << sec)) != 0`:
    ///    4096 little-endian `u16` block states (`8192` bytes). If absent and `ground_up`, section is cleared.
    /// 2. For each present section: `2048` bytes of block light nibbles.
    /// 3. If `has_sky`: for each present section: `2048` bytes of sky light nibbles.
    ///    If `!has_sky`: `sky_light` is filled with `0`.
    /// 4. If `ground_up`: `256` bytes of biome IDs (`biomes[z << 4 | x]`).
    pub fn fill_from_189_bytes(
        &mut self,
        data: &[u8],
        bitmask: u16,
        ground_up: bool,
        has_sky: bool,
    ) -> Result<(), String> {
        let section_count = bitmask.count_ones() as usize;
        let bytes_per_section = (SECTION_VOLUME * 2) + NIBBLE_LEN + if has_sky { NIBBLE_LEN } else { 0 };
        let required = section_count * bytes_per_section + if ground_up { 256 } else { 0 };
        if data.len() < required {
            return Err(format!(
                "1.8.9 chunk data too short for {:?}: got {} bytes, need at least {} (sections={}, ground_up={}, has_sky={})",
                self.pos,
                data.len(),
                required,
                section_count,
                ground_up,
                has_sky
            ));
        }

        let mut cursor = 0usize;
        self.has_sky = has_sky;

        // Pass 1: block states (4096 little-endian u16 = 8192 bytes per present section)
        for sec_idx in 0..SECTIONS_PER_CHUNK {
            if (bitmask & (1u16 << sec_idx)) != 0 {
                let sec = self.sections[sec_idx].get_or_insert_with(ChunkSection::new_empty);
                for slot in sec.states.iter_mut() {
                    *slot = u16::from_le_bytes([data[cursor], data[cursor + 1]]);
                    cursor += 2;
                }
                sec.recount_non_air();
                sec.dirty = true;
            } else if ground_up {
                self.sections[sec_idx] = None;
            }
        }

        // Pass 2: block light (2048 bytes per present section)
        for sec_idx in 0..SECTIONS_PER_CHUNK {
            if (bitmask & (1u16 << sec_idx)) != 0 {
                if let Some(sec) = &mut self.sections[sec_idx] {
                    sec.block_light.copy_from_slice(&data[cursor..cursor + NIBBLE_LEN]);
                    cursor += NIBBLE_LEN;
                }
            }
        }

        // Pass 3: sky light (2048 bytes per present section if has_sky, else zeroed)
        if has_sky {
            for sec_idx in 0..SECTIONS_PER_CHUNK {
                if (bitmask & (1u16 << sec_idx)) != 0 {
                    if let Some(sec) = &mut self.sections[sec_idx] {
                        sec.sky_light.copy_from_slice(&data[cursor..cursor + NIBBLE_LEN]);
                        cursor += NIBBLE_LEN;
                    }
                }
            }
        } else {
            for sec_idx in 0..SECTIONS_PER_CHUNK {
                if (bitmask & (1u16 << sec_idx)) != 0 {
                    if let Some(sec) = &mut self.sections[sec_idx] {
                        sec.sky_light.fill(0);
                    }
                }
            }
        }

        // Pass 4: biomes (256 bytes if ground_up)
        if ground_up {
            self.biomes.copy_from_slice(&data[cursor..cursor + 256]);
        }

        if let Some(map) = self.precip_height_map.get_mut() {
            for slot in map.iter_mut() {
                *slot.get_mut() = u16::MAX;
            }
        }
        self.dirty = true;
        self.bump_version();
        Ok(())
    }
}

/// Returns `true` if `block_id` uses neighbor brightness in vanilla 1.8.9
/// (`Block.java:1451-1467`: `BlockStairs`, `BlockSlab`, `Blocks.farmland`, `block.translucent`,
/// or `block.lightOpacity == 0`, excluding `Material.air`).
#[inline]
const fn block_uses_neighbor_brightness(block_id: u16) -> bool {
    if block_id == 0 {
        return false;
    }
    matches!(
        block_id,
        // Slabs (single & double)
        43 | 44 | 125 | 126 | 181 | 182
            // All 13 stairs
            | 53 | 67 | 108 | 109 | 114 | 128 | 134..=136 | 156 | 163 | 164 | 180
            // Farmland
            | 60
            // Translucent / lightOpacity == 0 non-air blocks (`Block.java:1451-1467`):
            | 6 | 10 | 11 | 20 | 26..=29 | 31..=34 | 36..=40 | 50..=52 | 54 | 55 | 59
            | 63..=66 | 68..=72 | 75..=78 | 81 | 83 | 85 | 90 | 92..=96
            | 101 | 102 | 104..=107 | 111 | 113 | 115..=120 | 122 | 127
            | 130..=132 | 138..=146 | 147..=151 | 154 | 157 | 160 | 165 | 166
            | 167 | 171 | 175..=178 | 183..=197
    )
}

/// Unit block-offset vector `[dx, dy, dz]` for vanilla 1.8.9 `EnumFacing` index
/// (`0=Down, 1=Up, 2=North, 3=South, 4=West, 5=East`).
#[inline]
const fn piston_facing_delta(facing: u8) -> [i32; 3] {
    match facing & 7 {
        0 => [0, -1, 0],
        1 => [0, 1, 0],
        2 => [0, 0, -1],
        3 => [0, 0, 1],
        4 => [-1, 0, 0],
        5 => [1, 0, 0],
        _ => [0, 0, 0],
    }
}

/// Client-side state for an animated moving piston piece (`net.minecraft.tileentity.TileEntityPiston`).
#[derive(Debug, Clone, PartialEq)]
pub struct MovingPistonClient {
    /// Destination block coordinate that `stored_state` is sliding into.
    pub pos: BlockPos,
    /// 1.8.9 block state `(block_id << 4) | meta` sliding into `pos` (e.g., `piston_head` `34` or pushed block).
    pub stored_state: u16,
    /// Piston facing index (`0=Down, 1=Up, 2=North, 3=South, 4=West, 5=East`).
    pub facing: u8,
    /// `true` while extending, `false` while retracting.
    pub extending: bool,
    /// `true` if this moving piece is the piston head itself.
    pub is_head: bool,
    /// Current tick progress (`0.0 -> 0.5 -> 1.0` over 2 ticks).
    pub progress: f32,
    /// Previous tick progress for render interpolation.
    pub prev_progress: f32,
}

impl MovingPistonClient {
    /// Exact vanilla 1.8.9 `TileEntityPiston.getOffset{X,Y,Z}(partialTicks)` (`TileEntityPiston.java:54-78`).
    #[inline]
    pub fn interpolated_offset(&self, partial_ticks: f32) -> [f32; 3] {
        let pt = partial_ticks.min(1.0);
        let f = (self.prev_progress + (self.progress - self.prev_progress) * pt).min(1.0);
        let step = if self.extending { f - 1.0 } else { 1.0 - f };
        let [dx, dy, dz] = piston_facing_delta(self.facing);
        [dx as f32 * step, dy as f32 * step, dz as f32 * step]
    }
}

/// Loaded client world holding chunk columns by `ChunkPos`.
pub struct ClientWorld {
    pub chunks: FastHashMap<ChunkPos, ChunkColumn>,
    pub dirty_chunks: FastHashSet<ChunkPos>,
    pub unloaded_chunks: Vec<ChunkPos>,
    pub moving_pistons: FastHashMap<BlockPos, MovingPistonClient>,
    /// Whether the active dimension has skylight (`true` for Overworld, `false` for Nether/End).
    pub has_sky: bool,
    /// Monotonic world-wide revision bumped whenever any chunk, block, or light nibble changes
    /// (enables O(1) cross-frame persistence of client entity-light, shadow, and particle L1 caches).
    pub content_version: u64,
}

impl Default for ClientWorld {
    fn default() -> Self {
        Self {
            chunks: FastHashMap::default(),
            dirty_chunks: FastHashSet::default(),
            unloaded_chunks: Vec::new(),
            moving_pistons: FastHashMap::default(),
            has_sky: true,
            content_version: 1,
        }
    }
}

impl ClientWorld {
    pub fn new() -> Self {
        Self::default()
    }

    /// Bumps the monotonic world-wide content revision so cross-frame block/light caches invalidate.
    #[inline]
    pub fn bump_content_version(&mut self) {
        self.content_version = self.content_version.wrapping_add(1).max(1);
    }

    /// Sets whether this client world's active dimension has skylight (`true` for Overworld,
    /// `false` for Nether/End).
    #[inline]
    pub fn set_has_sky(&mut self, has_sky: bool) {
        if self.has_sky != has_sky {
            self.has_sky = has_sky;
            self.bump_content_version();
        }
    }

    #[inline]
    fn mark_chunk_dirty_if_loaded(&mut self, chunk_pos: ChunkPos) {
        if let Some(chunk) = self.chunks.get_mut(&chunk_pos) {
            chunk.dirty = true;
            self.dirty_chunks.insert(chunk_pos);
            self.bump_content_version();
        }
    }

    /// Record or update a Flower Pot (`140`) TileEntity's potted `(item_id, meta)` for chunk meshing
    /// and mark the owning chunk dirty.
    pub fn set_flower_pot(&mut self, wx: i32, wy: i32, wz: i32, item_id: u16, meta: u8) {
        if !(0..256).contains(&wy) {
            return;
        }
        let chunk_pos = ChunkPos::new(wx >> 4, wz >> 4);
        if let Some(chunk) = self.chunks.get_mut(&chunk_pos) {
            let key = [(wx & 15) as u8, wy as u8, (wz & 15) as u8];
            let changed = chunk.flower_pots.insert(key, (item_id, meta)) != Some((item_id, meta));
            if changed {
                chunk.dirty = true;
                chunk.bump_version();
                self.dirty_chunks.insert(chunk_pos);
            }
        }
    }

    /// Clear any cached Flower Pot TE entry at `(wx, wy, wz)`.
    pub fn clear_flower_pot(&mut self, wx: i32, wy: i32, wz: i32) {
        if !(0..256).contains(&wy) {
            return;
        }
        let chunk_pos = ChunkPos::new(wx >> 4, wz >> 4);
        if let Some(chunk) = self.chunks.get_mut(&chunk_pos) {
            let key = [(wx & 15) as u8, wy as u8, (wz & 15) as u8];
            if chunk.flower_pots.remove(&key).is_some() {
                chunk.dirty = true;
                chunk.bump_version();
                self.dirty_chunks.insert(chunk_pos);
            }
        }
    }

    pub fn get_block(&self, wx: i32, wy: i32, wz: i32) -> u16 {
        if !(0..256).contains(&wy) {
            return blocks::AIR;
        }
        let chunk_pos = ChunkPos::new(wx >> 4, wz >> 4);
        match self.chunks.get(&chunk_pos) {
            Some(chunk) => chunk.get_block((wx & 15) as usize, wy as usize, (wz & 15) as usize),
            None => blocks::AIR,
        }
    }

    pub fn set_block(&mut self, wx: i32, wy: i32, wz: i32, state: u16) {
        if !(0..256).contains(&wy) {
            return;
        }
        let chunk_pos = ChunkPos::new(wx >> 4, wz >> 4);
        let default_has_sky = self.has_sky;
        let chunk = self.chunks.entry(chunk_pos).or_insert_with(|| {
            let mut c = ChunkColumn::new(chunk_pos);
            c.has_sky = default_has_sky;
            c
        });
        chunk.set_block((wx & 15) as usize, wy as usize, (wz & 15) as usize, state);
        self.bump_content_version();
    }

    /// Apply a 1.8.9 `S21PacketChunkData` or bulk-chunk column slice.
    ///
    /// - If `ground_up && bitmask == 0`, unloads `(cx, cz)` and records it in `unloaded_chunks`.
    /// - Otherwise decodes via `ChunkColumn::fill_from_189_bytes` and marks `(cx, cz)` plus any
    ///   loaded cardinal neighbors `(cx±1, cz), (cx, cz±1)` dirty so border faces re-cull properly.
    pub fn apply_chunk_data(
        &mut self,
        cx: i32,
        cz: i32,
        ground_up: bool,
        bitmask: u16,
        has_sky: bool,
        data: &[u8],
    ) -> Result<(), String> {
        let chunk_pos = ChunkPos::new(cx, cz);

        if ground_up && bitmask == 0 {
            self.chunks.remove(&chunk_pos);
            self.dirty_chunks.remove(&chunk_pos);
            self.moving_pistons.retain(|pos, _| pos.chunk_pos() != chunk_pos);
            if !self.unloaded_chunks.contains(&chunk_pos) {
                self.unloaded_chunks.push(chunk_pos);
            }
            self.bump_content_version();
            return Ok(());
        }

        self.has_sky = has_sky;
        if let Some(chunk) = self.chunks.get_mut(&chunk_pos) {
            chunk.fill_from_189_bytes(data, bitmask, ground_up, has_sky)?;
        } else {
            let mut chunk = ChunkColumn::new(chunk_pos);
            chunk.fill_from_189_bytes(data, bitmask, ground_up, has_sky)?;
            self.chunks.insert(chunk_pos, chunk);
        }
        self.bump_content_version();

        self.unloaded_chunks.retain(|&u| u != chunk_pos);
        self.dirty_chunks.insert(chunk_pos);

        // Mark loaded cardinal AND diagonal corner neighbors dirty so border culling & AO update.
        for neighbor in [
            ChunkPos::new(cx - 1, cz),
            ChunkPos::new(cx + 1, cz),
            ChunkPos::new(cx, cz - 1),
            ChunkPos::new(cx, cz + 1),
            ChunkPos::new(cx - 1, cz - 1),
            ChunkPos::new(cx + 1, cz - 1),
            ChunkPos::new(cx - 1, cz + 1),
            ChunkPos::new(cx + 1, cz + 1),
        ] {
            self.mark_chunk_dirty_if_loaded(neighbor);
        }

        Ok(())
    }

    /// Apply one chunk column from a 1.8.9 `S26PacketMapChunkBulk` packet (`NetHandlerPlayClient.handleMapChunkBulk`).
    ///
    /// Always passes `ground_up = true` and NEVER unloads when `bitmask == 0`, so void/empty
    /// bulk columns clear all stale sections AND copy all 256 biome bytes.
    pub fn apply_chunk_bulk_column(
        &mut self,
        cx: i32,
        cz: i32,
        bitmask: u16,
        has_sky: bool,
        data: &[u8],
    ) -> Result<(), String> {
        let chunk_pos = ChunkPos::new(cx, cz);

        if let Some(chunk) = self.chunks.get_mut(&chunk_pos) {
            chunk.fill_from_189_bytes(data, bitmask, true, has_sky)?;
        } else {
            let mut chunk = ChunkColumn::new(chunk_pos);
            chunk.fill_from_189_bytes(data, bitmask, true, has_sky)?;
            self.chunks.insert(chunk_pos, chunk);
        }
        self.bump_content_version();

        self.unloaded_chunks.retain(|&u| u != chunk_pos);
        self.dirty_chunks.insert(chunk_pos);

        for neighbor in [
            ChunkPos::new(cx - 1, cz),
            ChunkPos::new(cx + 1, cz),
            ChunkPos::new(cx, cz - 1),
            ChunkPos::new(cx, cz + 1),
            ChunkPos::new(cx - 1, cz - 1),
            ChunkPos::new(cx + 1, cz - 1),
            ChunkPos::new(cx - 1, cz + 1),
            ChunkPos::new(cx + 1, cz + 1),
        ] {
            self.mark_chunk_dirty_if_loaded(neighbor);
        }

        Ok(())
    }

    /// Apply a single block update (`S23PacketBlockChange` / `S22PacketMultiBlockChange`),
    /// marking the owning chunk and any adjacent cardinal or diagonal corner chunk on the `0`/`15` border dirty.
    pub fn apply_block_change(&mut self, wx: i32, wy: i32, wz: i32, state: u16) {
        if !(0..256).contains(&wy) {
            return;
        }
        let cx = wx >> 4;
        let cz = wz >> 4;
        let lx = (wx & 15) as usize;
        let lz = (wz & 15) as usize;
        let chunk_pos = ChunkPos::new(cx, cz);

        let default_has_sky = self.has_sky;
        let chunk = self.chunks.entry(chunk_pos).or_insert_with(|| {
            let mut c = ChunkColumn::new(chunk_pos);
            c.has_sky = default_has_sky;
            c
        });
        chunk.set_block(lx, wy as usize, lz, state);
        chunk.dirty = true;
        self.dirty_chunks.insert(chunk_pos);
        self.bump_content_version();

        let dx = if lx == 0 {
            -1
        } else if lx == 15 {
            1
        } else {
            0
        };
        let dz = if lz == 0 {
            -1
        } else if lz == 15 {
            1
        } else {
            0
        };
        if dx != 0 {
            self.mark_chunk_dirty_if_loaded(ChunkPos::new(cx + dx, cz));
        }
        if dz != 0 {
            self.mark_chunk_dirty_if_loaded(ChunkPos::new(cx, cz + dz));
        }
        if dx != 0 && dz != 0 {
            self.mark_chunk_dirty_if_loaded(ChunkPos::new(cx + dx, cz + dz));
        }
    }

    /// Query cached O(1) vanilla 1.8.9 precipitation height (`World.getPrecipitationHeight`)
    /// at world `(wx, wz)`, returning `0` for unloaded chunks.
    #[inline]
    pub fn get_precipitation_height(&self, wx: i32, wz: i32) -> i32 {
        let chunk_pos = ChunkPos::new(wx >> 4, wz >> 4);
        match self.chunks.get(&chunk_pos) {
            Some(chunk) => chunk.get_precipitation_height((wx & 15) as usize, (wz & 15) as usize),
            None => 0,
        }
    }

    /// Query `(block_light, sky_light)` at world block coordinates.
    ///
    /// Respects dimension `has_sky`: returns `(0, 0)` below `y = 0`, and returns `0` sky light
    /// above `y = 255` and in unloaded chunks when `!has_sky` (Nether / End).
    pub fn get_light(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        if wy < 0 {
            return (0, 0);
        }
        let chunk_pos = ChunkPos::new(wx >> 4, wz >> 4);
        if wy > 255 {
            if !self.has_sky {
                return (0, 0);
            }
            let chunk_has_sky = self.chunks.get(&chunk_pos).map_or(true, |chunk| chunk.has_sky);
            return (0, if chunk_has_sky { 15 } else { 0 });
        }
        match self.chunks.get(&chunk_pos) {
            Some(chunk) => {
                let lx = (wx & 15) as usize;
                let ly = wy as usize;
                let lz = (wz & 15) as usize;
                let sky = if self.has_sky {
                    chunk.get_sky_light(lx, ly, lz)
                } else {
                    0
                };
                (chunk.get_block_light(lx, ly, lz), sky)
            }
            None => (0, if self.has_sky { 15 } else { 0 }),
        }
    }

    /// Vanilla 1.8.9 `World.getLightFromNeighborsFor` (`World.java:656-683`) for both
    /// block light and sky light.
    ///
    /// In Minecraft 1.8.9, half-slabs, stairs, farmland, and other `useNeighborBrightness`
    /// blocks store `(0, 0)` light inside their own chunk voxel (due to `lightOpacity = 255`
    /// on the server). Entities (e.g. dropped items sitting on a lower stone slab), tile
    /// entities, particles, and first-person lighting must sample neighbor brightness instead
    /// of rendering pitch black.
    pub fn get_light_from_neighbors(&self, wx: i32, wy: i32, wz: i32) -> (u8, u8) {
        let wy = wy.max(0);
        let (mut bl, mut sl) = self.get_light(wx, wy, wz);
        let bid = blocks::block_id(self.get_block(wx, wy, wz));
        if block_uses_neighbor_brightness(bid) {
            for (ox, oy, oz) in [
                (0, 1, 0),
                (0, -1, 0),
                (1, 0, 0),
                (-1, 0, 0),
                (0, 0, 1),
                (0, 0, -1),
            ] {
                let (nbl, nsl) = self.get_light(wx + ox, wy + oy, wz + oz);
                bl = bl.max(nbl);
                sl = sl.max(nsl);
            }
        }
        (bl, sl)
    }

    /// Drain all chunks marked dirty for remeshing and clear their `dirty` flag.
    pub fn take_dirty_chunks(&mut self) -> Vec<ChunkPos> {
        let dirty: Vec<ChunkPos> = self.dirty_chunks.drain().collect();
        for &chunk_pos in &dirty {
            if let Some(chunk) = self.chunks.get_mut(&chunk_pos) {
                chunk.dirty = false;
                for sec in chunk.sections.iter_mut().flatten() {
                    sec.dirty = false;
                }
            }
        }
        dirty
    }

    /// Queue the old terrain for removal on the next renderer update.
    /// Keep pending unloads and invalidate cached queries even when the map is empty.
    pub fn unload_all_chunks(&mut self) {
        self.unloaded_chunks.extend(self.chunks.keys().copied());
        self.chunks.clear();
        self.dirty_chunks.clear();
        self.bump_content_version();
    }

    /// Drain all chunk positions unloaded since the previous call.
    pub fn take_unloaded_chunks(&mut self) -> Vec<ChunkPos> {
        std::mem::take(&mut self.unloaded_chunks)
    }

    /// Tracks client-side moving piston pieces from `S24PacketBlockAction`
    /// (`BlockPistonBase.onBlockEventReceived`, `BlockPistonBase.java:106-171`).
    ///
    /// - `action_type == 0` (extend): records moving `piston_head` (`34 << 4 | facing | sticky_bit`)
    ///   at `pos + dir(facing)` with `extending = true, is_head = true`, plus any pushable chain of
    ///   up to 12 blocks (including slime-block attachments) moving from `p` to `p + dir(facing)`.
    /// - `action_type == 1` (retract): records retracting `piston_head` at `pos` with
    ///   `extending = false, is_head = true`, plus for sticky pistons (`block_id == 29`) any pullable
    ///   block structure at `pos + 2*dir(facing)` sliding into `pos + dir(facing)` with
    ///   `extending = false`.
    pub fn handle_piston_block_action(
        &mut self,
        pos: BlockPos,
        action_type: u8,
        facing: u8,
        block_id: u16,
    ) {
        let facing_idx = facing & 7;
        let Some(face) = crate::redstone::piston_facing(facing_idx) else {
            return;
        };
        let [dx, dy, dz] = piston_facing_delta(facing_idx);
        let is_sticky = block_id == crate::redstone::redstone_blocks::STICKY_PISTON;
        let sticky_bit: u16 = if is_sticky { 8 } else { 0 };
        let head_state: u16 =
            (crate::redstone::redstone_blocks::PISTON_HEAD << 4) | (facing_idx as u16) | sticky_bit;
        let base_retracted_state: u16 = (block_id << 4) | (facing_idx as u16);
        let base_extended_state: u16 = base_retracted_state | 8;
        let moving_block_state: u16 =
            (crate::redstone::redstone_blocks::PISTON_EXTENSION << 4) | (facing_idx as u16);
        let moving_head_state: u16 = moving_block_state | sticky_bit;
        let front = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);

        if action_type == 0 {
            let mut solver = crate::redstone::PistonStructureSolver::new(pos, face, true);
            if solver.solve(self) {
                let to_destroy: Vec<BlockPos> = solver.blocks_to_destroy().to_vec();
                let to_move: Vec<(BlockPos, u16)> = solver
                    .blocks_to_move()
                    .iter()
                    .map(|&src| (src, self.get_block(src.x, src.y, src.z)))
                    .collect();
                // Exact vanilla `BlockPistonBase.doMove` (`BlockPistonBase.java:240-310`):
                // clear destroyed/source blocks and replace moved destinations & head with Block 36
                // so static chunk meshes hide them immediately during the 2-tick smooth slide!
                for dpos in to_destroy {
                    self.set_block(dpos.x, dpos.y, dpos.z, blocks::AIR);
                    self.mark_chunk_dirty_if_loaded(dpos.chunk_pos());
                }
                for &(src, _) in &to_move {
                    self.set_block(src.x, src.y, src.z, blocks::AIR);
                    self.mark_chunk_dirty_if_loaded(src.chunk_pos());
                }
                for (src, moved_state) in to_move {
                    let dest = BlockPos::new(src.x + dx, src.y + dy, src.z + dz);
                    self.set_block(dest.x, dest.y, dest.z, moving_block_state);
                    self.moving_pistons.insert(
                        dest,
                        MovingPistonClient {
                            pos: dest,
                            stored_state: moved_state,
                            facing: facing_idx,
                            extending: true,
                            is_head: false,
                            progress: 0.0,
                            prev_progress: 0.0,
                        },
                    );
                    self.mark_chunk_dirty_if_loaded(dest.chunk_pos());
                }
                self.set_block(front.x, front.y, front.z, moving_head_state);
                self.moving_pistons.insert(
                    front,
                    MovingPistonClient {
                        pos: front,
                        stored_state: head_state,
                        facing: facing_idx,
                        extending: true,
                        is_head: true,
                        progress: 0.0,
                        prev_progress: 0.0,
                    },
                );
                self.mark_chunk_dirty_if_loaded(front.chunk_pos());
                self.set_block(pos.x, pos.y, pos.z, base_extended_state);
                self.mark_chunk_dirty_if_loaded(pos.chunk_pos());
            } else if blocks::block_id(self.get_block(front.x, front.y, front.z))
                == crate::redstone::redstone_blocks::PISTON_EXTENSION
            {
                self.moving_pistons.insert(
                    front,
                    MovingPistonClient {
                        pos: front,
                        stored_state: head_state,
                        facing: facing_idx,
                        extending: true,
                        is_head: true,
                        progress: 0.0,
                        prev_progress: 0.0,
                    },
                );
                self.mark_chunk_dirty_if_loaded(front.chunk_pos());
            }
        } else if action_type == 1 {
            // Exact vanilla `BlockPistonBase.onBlockEventReceived` (`BlockPistonBase.java:127-166`):
            // finalize any in-flight extending head at `front`, replace base `pos` with Block 36
            // storing the RETRACTED base state (`29`/`33`), and clear/slide `front` + pulled blocks!
            if let Some(prev_front) = self.moving_pistons.remove(&front)
                && blocks::block_id(self.get_block(front.x, front.y, front.z))
                    == crate::redstone::redstone_blocks::PISTON_EXTENSION
            {
                self.set_block(front.x, front.y, front.z, prev_front.stored_state);
            }

            self.set_block(pos.x, pos.y, pos.z, moving_head_state);
            self.moving_pistons.insert(
                pos,
                MovingPistonClient {
                    pos,
                    stored_state: base_retracted_state,
                    facing: facing_idx,
                    extending: false,
                    is_head: true,
                    progress: 0.0,
                    prev_progress: 0.0,
                },
            );
            self.mark_chunk_dirty_if_loaded(pos.chunk_pos());

            let mut pulled_any = false;
            if is_sticky {
                let pull_pos = BlockPos::new(pos.x + dx * 2, pos.y + dy * 2, pos.z + dz * 2);
                let mut skip_pull = false;
                if let Some(existing) = self.moving_pistons.get(&pull_pos) {
                    if existing.facing == facing_idx && existing.extending {
                        skip_pull = true;
                    }
                }
                if skip_pull {
                    if let Some(prev) = self.moving_pistons.remove(&pull_pos)
                        && blocks::block_id(self.get_block(pull_pos.x, pull_pos.y, pull_pos.z))
                            == crate::redstone::redstone_blocks::PISTON_EXTENSION
                    {
                        self.set_block(pull_pos.x, pull_pos.y, pull_pos.z, prev.stored_state);
                        self.mark_chunk_dirty_if_loaded(pull_pos.chunk_pos());
                    }
                } else {
                    let pull_state = self.get_block(pull_pos.x, pull_pos.y, pull_pos.z);
                    let pull_id = blocks::block_id(pull_state);
                    let pull_dir = crate::redstone::opposite_face(face);
                    let can_start_pull = pull_id != crate::redstone::redstone_blocks::AIR
                        && crate::redstone::can_push_block(self, pull_pos, pull_dir, false)
                        && (crate::redstone::piston_mobility(pull_state)
                            == crate::redstone::PistonMobility::Normal
                            || pull_id == crate::redstone::redstone_blocks::PISTON
                            || pull_id == crate::redstone::redstone_blocks::STICKY_PISTON);
                    if can_start_pull {
                        let mut solver =
                            crate::redstone::PistonStructureSolver::new(pos, face, false);
                        if solver.solve(self) {
                            let to_destroy: Vec<BlockPos> = solver.blocks_to_destroy().to_vec();
                            let to_pull: Vec<(BlockPos, u16)> = solver
                                .blocks_to_move()
                                .iter()
                                .map(|&src| (src, self.get_block(src.x, src.y, src.z)))
                                .collect();
                            self.set_block(front.x, front.y, front.z, blocks::AIR);
                            self.mark_chunk_dirty_if_loaded(front.chunk_pos());
                            for dpos in to_destroy {
                                self.set_block(dpos.x, dpos.y, dpos.z, blocks::AIR);
                                self.mark_chunk_dirty_if_loaded(dpos.chunk_pos());
                            }
                            for &(src, _) in &to_pull {
                                self.set_block(src.x, src.y, src.z, blocks::AIR);
                                self.mark_chunk_dirty_if_loaded(src.chunk_pos());
                            }
                            for (src, moved_state) in to_pull {
                                let dest = BlockPos::new(src.x - dx, src.y - dy, src.z - dz);
                                self.set_block(dest.x, dest.y, dest.z, moving_block_state);
                                self.moving_pistons.insert(
                                    dest,
                                    MovingPistonClient {
                                        pos: dest,
                                        stored_state: moved_state,
                                        facing: facing_idx,
                                        extending: false,
                                        is_head: false,
                                        progress: 0.0,
                                        prev_progress: 0.0,
                                    },
                                );
                                self.mark_chunk_dirty_if_loaded(dest.chunk_pos());
                            }
                            pulled_any = true;
                        }
                    }
                }
            }
            if !pulled_any {
                self.set_block(front.x, front.y, front.z, blocks::AIR);
                self.mark_chunk_dirty_if_loaded(front.chunk_pos());
            }
        }
    }

    /// Advances every tracked [`MovingPistonClient`] by one game tick (`TileEntityPiston.update`,
    /// `TileEntityPiston.java:130-150`).
    ///
    /// Sets `prev_progress = progress`, removes entries whose `prev_progress >= 1.0`, otherwise
    /// advances `progress = (progress + 0.5).min(1.0)`, marks finalized chunks dirty, and returns
    /// all finalized positions.
    pub fn tick_moving_pistons(&mut self) -> Vec<BlockPos> {
        let mut finalized = Vec::new();
        self.moving_pistons.retain(|&pos, piston| {
            piston.prev_progress = piston.progress;
            if piston.prev_progress >= 1.0 {
                finalized.push(pos);
                false
            } else {
                piston.progress = (piston.progress + 0.5).min(1.0);
                true
            }
        });
        for &pos in &finalized {
            self.mark_chunk_dirty_if_loaded(pos.chunk_pos());
        }
        finalized
    }

    /// Removes a tracked [`MovingPistonClient`] at `pos` when the server sends a final
    /// `BlockChange` replacing `Blocks.piston_extension` (`36`).
    pub fn clear_moving_piston(&mut self, pos: BlockPos) {
        if self.moving_pistons.remove(&pos).is_some() {
            self.mark_chunk_dirty_if_loaded(pos.chunk_pos());
        }
    }

    /// Generate a deterministic 1.8.9-style showcase island (terrain + trees + PvP arena platform)
    /// so the `wgpu` renderer can be tested and benchmarked offline immediately.
    pub fn generate_showcase(radius_chunks: i32) -> Self {
        let mut world = Self::new();
        let sea_level = 62;

        for cz in -radius_chunks..=radius_chunks {
            for cx in -radius_chunks..=radius_chunks {
                let chunk_pos = ChunkPos::new(cx, cz);
                let mut chunk = ChunkColumn::new(chunk_pos);
                for lz in 0..16 {
                    for lx in 0..16 {
                        let wx = cx * 16 + lx as i32;
                        let wz = cz * 16 + lz as i32;
                        let h_f = 64.0
                            + ((wx as f32 * 0.05).sin() * (wz as f32 * 0.05).cos()) * 8.0
                            + ((wx as f32 * 0.13 + wz as f32 * 0.09).sin()) * 3.0;
                        let height = (h_f as i32).clamp(48, 86);

                        chunk.set_block(lx, 0, lz, blocks::BEDROCK);
                        for y in 1..height.saturating_sub(3) {
                            chunk.set_block(lx, y as usize, lz, blocks::STONE);
                        }
                        for y in height.saturating_sub(3)..height {
                            chunk.set_block(lx, y as usize, lz, blocks::DIRT);
                        }
                        if height <= sea_level + 1 {
                            chunk.set_block(lx, height as usize, lz, blocks::SAND);
                            for y in (height + 1)..=sea_level {
                                chunk.set_block(lx, y as usize, lz, blocks::WATER);
                            }
                        } else {
                            chunk.set_block(lx, height as usize, lz, blocks::GRASS);
                        }
                    }
                }
                chunk.dirty = true;
                world.chunks.insert(chunk_pos, chunk);
                world.dirty_chunks.insert(chunk_pos);
            }
        }

        // Build a small oak-and-stone PvP platform near spawn (0, 74, 0) + glowstone corners
        for z in -6i32..=6 {
            for x in -6i32..=6 {
                let block = if x.abs() == 6 || z.abs() == 6 {
                    blocks::COBBLESTONE
                } else {
                    blocks::OAK_PLANKS
                };
                world.apply_block_change(x, 73, z, block);
            }
        }
        for &(x, z) in &[(-6, -6), (6, -6), (-6, 6), (6, 6)] {
            world.apply_block_change(x, 74, z, blocks::OAK_LOG);
            world.apply_block_change(x, 75, z, blocks::GLOWSTONE);
        }

        // Plant a few classic oak trees on land
        for &(tx, tz) in &[(14, 10), (-16, 12), (18, -14), (-12, -18), (26, 22)] {
            let mut ground = 0;
            for y in (63..90).rev() {
                if world.get_block(tx, y, tz) == blocks::GRASS {
                    ground = y;
                    break;
                }
            }
            if ground > 0 {
                for dy in 1..=5 {
                    world.apply_block_change(tx, ground + dy, tz, blocks::OAK_LOG);
                }
                for dy in 3..=6 {
                    let r = if dy >= 5 { 1 } else { 2 };
                    for dz in -r..=r {
                        for dx in -r..=r {
                            if dx == 0 && dz == 0 && dy <= 5 {
                                continue;
                            }
                            if world.get_block(tx + dx, ground + dy, tz + dz) == blocks::AIR {
                                world.apply_block_change(
                                    tx + dx,
                                    ground + dy,
                                    tz + dz,
                                    blocks::OAK_LEAVES,
                                );
                            }
                        }
                    }
                }
            }
        }

        world
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use valkyria_core::Face;
    use std::path::Path;

    /// Helper to encode a synthetic 1.8.9 chunk byte payload matching `Chunk.java::fillChunk`.
    fn build_189_chunk_bytes(
        bitmask: u16,
        ground_up: bool,
        has_sky: bool,
        section_states: &HashMap<usize, Vec<u16>>,
        section_block_light: &HashMap<usize, [u8; NIBBLE_LEN]>,
        section_sky_light: &HashMap<usize, [u8; NIBBLE_LEN]>,
        biomes: [u8; 256],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        // Pass 1: states
        for sec in 0..16 {
            if (bitmask & (1 << sec)) != 0 {
                let states = section_states.get(&sec).expect("missing states");
                assert_eq!(states.len(), SECTION_VOLUME);
                for &s in states {
                    out.extend_from_slice(&s.to_le_bytes());
                }
            }
        }
        // Pass 2: block light
        for sec in 0..16 {
            if (bitmask & (1 << sec)) != 0 {
                let bl = section_block_light.get(&sec).copied().unwrap_or([0u8; NIBBLE_LEN]);
                out.extend_from_slice(&bl);
            }
        }
        // Pass 3: sky light
        if has_sky {
            for sec in 0..16 {
                if (bitmask & (1 << sec)) != 0 {
                    let sl = section_sky_light.get(&sec).copied().unwrap_or([0xFFu8; NIBBLE_LEN]);
                    out.extend_from_slice(&sl);
                }
            }
        }
        // Pass 4: biomes
        if ground_up {
            out.extend_from_slice(&biomes);
        }
        out
    }

    #[test]
    fn nibble_light_indexing_matches_189_nibble_array() {
        let mut sec = ChunkSection::new_empty();
        // Default sky light is 15, block light is 0.
        assert_eq!(sec.get_block_light(0, 0, 0), 0);
        assert_eq!(sec.get_sky_light(15, 15, 15), 15);

        // Even x -> lower nibble, odd x -> upper nibble in the same byte!
        sec.set_block_light(2, 3, 4, 0x0A);
        sec.set_block_light(3, 3, 4, 0x05);
        assert_eq!(sec.get_block_light(2, 3, 4), 0x0A);
        assert_eq!(sec.get_block_light(3, 3, 4), 0x05);

        let even_idx = (3usize << 8) | (4usize << 4) | 2usize;
        assert_eq!(sec.block_light[even_idx >> 1], 0x5A);

        // Overwriting upper nibble must preserve lower nibble, and vice versa.
        sec.set_block_light(3, 3, 4, 0x0F);
        assert_eq!(sec.get_block_light(2, 3, 4), 0x0A);
        assert_eq!(sec.get_block_light(3, 3, 4), 0x0F);
        assert_eq!(sec.block_light[even_idx >> 1], 0xFA);

        // Sky light nibble test across every coordinate.
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let v = ((x * 3 + y * 5 + z * 7) & 0xF) as u8;
                    sec.set_sky_light(x, y, z, v);
                }
            }
        }
        for y in 0..16 {
            for z in 0..16 {
                for x in 0..16 {
                    let expected = ((x * 3 + y * 5 + z * 7) & 0xF) as u8;
                    assert_eq!(sec.get_sky_light(x, y, z), expected);
                }
            }
        }
    }

    #[test]
    fn fill_from_189_bytes_overworld_and_partial_update() {
        let mut col = ChunkColumn::new(ChunkPos::new(3, -2));

        // Load sections 0 and 4 with ground_up=true, has_sky=true
        let mut sec0 = vec![blocks::AIR; SECTION_VOLUME];
        sec0[ChunkSection::index(1, 2, 3)] = blocks::STONE;
        sec0[ChunkSection::index(4, 5, 6)] = (35 << 4) | 14; // red wool

        let mut sec4 = vec![blocks::AIR; SECTION_VOLUME];
        sec4[ChunkSection::index(7, 0, 8)] = blocks::GRASS;

        let mut states = HashMap::new();
        states.insert(0, sec0);
        states.insert(4, sec4);

        let mut bl0 = [0u8; NIBBLE_LEN];
        let idx_bl = ChunkSection::index(1, 2, 3); // x=1 (odd -> upper nibble)
        bl0[idx_bl >> 1] = 0xC0; // block_light = 12 at (1,2,3), 0 at (0,2,3)
        let mut block_lights = HashMap::new();
        block_lights.insert(0, bl0);

        let mut sl4 = [0u8; NIBBLE_LEN];
        let idx_sl = ChunkSection::index(7, 0, 8); // x=7 (odd -> upper), x=6 (even -> lower)
        sl4[idx_sl >> 1] = 0xDE; // sky=13 at (7,0,8), sky=14 at (6,0,8)
        let mut sky_lights = HashMap::new();
        sky_lights.insert(4, sl4);

        let mut biomes = [4u8; 256]; // Forest
        biomes[(9 << 4) | 11] = 2; // Desert

        let bitmask = (1u16 << 0) | (1u16 << 4);
        let payload =
            build_189_chunk_bytes(bitmask, true, true, &states, &block_lights, &sky_lights, biomes);
        assert_eq!(payload.len(), 2 * (8192 + 2048 + 2048) + 256);

        col.fill_from_189_bytes(&payload, bitmask, true, true).unwrap();
        assert!(col.dirty);
        assert_eq!(col.get_block(1, 2, 3), blocks::STONE);
        assert_eq!(col.get_block(4, 5, 6), (35 << 4) | 14);
        assert_eq!(col.get_block(7, 64, 8), blocks::GRASS);
        assert_eq!(col.sections[0].as_ref().unwrap().non_air_count, 2);
        assert_eq!(col.sections[4].as_ref().unwrap().non_air_count, 1);
        assert!(col.sections[1].is_none());
        assert_eq!(col.get_block_light(1, 2, 3), 12);
        assert_eq!(col.get_block_light(0, 2, 3), 0);
        assert_eq!(col.get_sky_light(7, 64, 8), 13);
        assert_eq!(col.get_sky_light(6, 64, 8), 14);
        assert_eq!(col.biomes[(9 << 4) | 11], 2);

        // Partial update (ground_up=false) updating only section 4 must preserve section 0 and biomes!
        let mut sec4_new = vec![blocks::AIR; SECTION_VOLUME];
        sec4_new[ChunkSection::index(0, 1, 0)] = blocks::GLOWSTONE;
        let mut states2 = HashMap::new();
        states2.insert(4, sec4_new);
        let partial = build_189_chunk_bytes(
            1 << 4,
            false,
            true,
            &states2,
            &HashMap::new(),
            &HashMap::new(),
            [99u8; 256],
        );
        col.fill_from_189_bytes(&partial, 1 << 4, false, true).unwrap();
        assert_eq!(col.get_block(1, 2, 3), blocks::STONE); // preserved
        assert_eq!(col.get_block(0, 65, 0), blocks::GLOWSTONE); // updated
        assert_eq!(col.get_block(7, 64, 8), blocks::AIR); // replaced in section 4
        assert_eq!(col.biomes[(9 << 4) | 11], 2); // preserved

        // Ground-up update omitting section 0 clears section 0.
        let gu_payload = build_189_chunk_bytes(
            1 << 4,
            true,
            true,
            &states2,
            &HashMap::new(),
            &HashMap::new(),
            [7u8; 256],
        );
        col.fill_from_189_bytes(&gu_payload, 1 << 4, true, true).unwrap();
        assert!(col.sections[0].is_none());
        assert_eq!(col.biomes[0], 7);

        // Truncated payload returns Err without panicking.
        assert!(col.fill_from_189_bytes(&gu_payload[..100], 1 << 4, true, true).is_err());
    }

    #[test]
    fn fill_from_189_bytes_nether_no_sky() {
        let mut col = ChunkColumn::new(ChunkPos::new(0, 0));
        let mut sec2 = vec![blocks::AIR; SECTION_VOLUME];
        sec2[ChunkSection::index(5, 6, 7)] = 87 << 4; // netherrack
        let mut states = HashMap::new();
        states.insert(2, sec2);

        let mut bl2 = [0u8; NIBBLE_LEN];
        let idx = ChunkSection::index(5, 6, 7);
        bl2[idx >> 1] = 0xE0; // block_light = 14 at x=5 (odd)
        let mut block_lights = HashMap::new();
        block_lights.insert(2, bl2);

        let biomes = [8u8; 256]; // Hell (Nether)
        let payload = build_189_chunk_bytes(
            1 << 2,
            true,
            false,
            &states,
            &block_lights,
            &HashMap::new(),
            biomes,
        );
        // Nether payload omits sky_light: 8192 + 2048 + 256
        assert_eq!(payload.len(), 8192 + 2048 + 256);

        col.fill_from_189_bytes(&payload, 1 << 2, true, false).unwrap();
        assert_eq!(col.get_block(5, 38, 7), 87 << 4);
        assert_eq!(col.get_block_light(5, 38, 7), 14);
        // No sky in Nether -> sky_light must be 0 everywhere!
        assert_eq!(col.get_sky_light(5, 38, 7), 0);
        assert_eq!(col.get_sky_light(0, 0, 0), 0); // empty section in Nether
        assert_eq!(col.biomes[0], 8);
    }

    #[test]
    fn switching_worlds_keeps_pending_unloads_and_invalidates_empty_worlds() {
        let mut world = ClientWorld::new();
        let pending = ChunkPos::new(-1, 0);
        world.unloaded_chunks.push(pending);
        world.set_block(1, 64, 1, 16);
        let version = world.content_version;
        world.unload_all_chunks();
        assert_eq!(world.take_unloaded_chunks(), vec![pending, ChunkPos::new(0, 0)]);
        assert!(world.chunks.is_empty() && world.dirty_chunks.is_empty());
        assert_ne!(world.content_version, version);

        let version = world.content_version;
        world.unload_all_chunks();
        assert!(world.take_unloaded_chunks().is_empty());
        assert_ne!(world.content_version, version);
    }

    #[test]
    fn world_apply_chunk_data_unload_neighbors_and_light() {
        let mut world = ClientWorld::new();
        let mut states = HashMap::new();
        states.insert(0, vec![blocks::STONE; SECTION_VOLUME]);
        let payload = build_189_chunk_bytes(
            1,
            true,
            true,
            &states,
            &HashMap::new(),
            &HashMap::new(),
            [1u8; 256],
        );

        // Load neighbor chunks around (0, 0)
        for &(cx, cz) in &[(-1, 0), (1, 0), (0, -1), (0, 1)] {
            world.apply_chunk_data(cx, cz, true, 1, true, &payload).unwrap();
        }
        let _ = world.take_dirty_chunks();

        // Now load (0, 0): should mark (0, 0) AND all 4 loaded cardinal neighbors dirty!
        world.apply_chunk_data(0, 0, true, 1, true, &payload).unwrap();
        let dirty: HashSet<ChunkPos> = world.take_dirty_chunks().into_iter().collect();
        for &(cx, cz) in &[(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
            assert!(dirty.contains(&ChunkPos::new(cx, cz)), "expected ({cx},{cz}) dirty");
        }
        assert!(world.take_dirty_chunks().is_empty());

        // Block change in interior only dirties (0, 0)
        world.apply_block_change(5, 10, 5, blocks::GLOWSTONE);
        let dirty_interior: HashSet<ChunkPos> = world.take_dirty_chunks().into_iter().collect();
        assert_eq!(dirty_interior.len(), 1);
        assert!(dirty_interior.contains(&ChunkPos::new(0, 0)));

        // Block change on x=0, z=15 corner dirties (0,0), (-1,0), and (0,1)
        world.apply_block_change(0, 10, 15, blocks::COBBLESTONE);
        let dirty_corner: HashSet<ChunkPos> = world.take_dirty_chunks().into_iter().collect();
        assert_eq!(dirty_corner.len(), 3);
        assert!(dirty_corner.contains(&ChunkPos::new(0, 0)));
        assert!(dirty_corner.contains(&ChunkPos::new(-1, 0)));
        assert!(dirty_corner.contains(&ChunkPos::new(0, 1)));

        // Light bounds
        assert_eq!(world.get_light(0, 256, 0), (0, 15));
        assert_eq!(world.get_light(0, -1, 0), (0, 0));
        assert_eq!(world.get_light(5, 10, 5), (0, 15));

        // Unload (0, 0): ground_up=true, bitmask=0
        world.apply_chunk_data(0, 0, true, 0, true, &[]).unwrap();
        assert!(!world.chunks.contains_key(&ChunkPos::new(0, 0)));
        let unloaded = world.take_unloaded_chunks();
        assert_eq!(unloaded, vec![ChunkPos::new(0, 0)]);
        assert!(world.take_unloaded_chunks().is_empty());
    }

    #[test]
    fn showcase_marks_chunks_dirty_with_skylight() {
        let mut world = ClientWorld::generate_showcase(1);
        assert_eq!(world.chunks.len(), 9);
        assert_eq!(world.get_light(0, 80, 0), (0, 15));
        let dirty = world.take_dirty_chunks();
        assert_eq!(dirty.len(), 9);
    }

    #[test]
    fn block_registry_covers_all_189_ids_and_valid_properties() {
        for id in 0u16..(BLOCK_ID_COUNT as u16) {
            let props = block_props(id << 4);
            assert_eq!(props.id, id, "mismatched table index for id {id}");
            assert!(!props.name.is_empty());
            assert_eq!(blocks::is_opaque(id << 4), props.opaque);
        }

        // Key vanilla 1.8.9 properties
        assert_eq!(block_props(0).shape, BlockShape::Empty);
        assert!(!block_props(0).opaque);
        assert!(!block_props(0).solid_collision);

        assert_eq!(block_props(79 << 4).slipperiness, 0.98); // ice
        assert_eq!(block_props(174 << 4).slipperiness, 0.98); // packed_ice
        assert_eq!(block_props(165 << 4).slipperiness, 0.8); // slime
        assert_eq!(block_props(1 << 4).slipperiness, 0.6); // stone

        assert_eq!(block_props(89 << 4).light_emission, 15); // glowstone
        assert_eq!(block_props(11 << 4).light_emission, 15); // lava
        assert_eq!(block_props(50 << 4).light_emission, 14); // torch
        assert_eq!(block_props(62 << 4).light_emission, 13); // lit_furnace
        assert_eq!(block_props(169 << 4).light_emission, 15); // sea_lantern

        assert_eq!(block_props(9 << 4).layer, RenderLayer::Translucent); // water
        assert_eq!(block_props(79 << 4).layer, RenderLayer::Translucent); // ice
        assert_eq!(block_props(95 << 4).layer, RenderLayer::Translucent); // stained_glass
        assert_eq!(block_props(18 << 4).layer, RenderLayer::Cutout); // leaves
        assert_eq!(block_props(20 << 4).layer, RenderLayer::Cutout); // glass

        // Metadata-dependent properties
        assert!(!block_props((78 << 4) | 0).solid_collision);
        assert!(block_props((78 << 4) | 1).solid_collision);
        assert!(!block_props((78 << 4) | 7).opaque);
        assert_eq!(block_props((78 << 4) | 7).light_opacity, 0);
        assert!(block_props((78 << 4) | 7).solid_collision);
        assert!(block_props((107 << 4) | 0).solid_collision); // closed fence gate
        assert!(!block_props((107 << 4) | 4).solid_collision); // open fence gate

        // Out-of-range block ID falls back cleanly to air
        assert_eq!(block_props(250 << 4).id, 0);

        // Spot check texture + tint mappings
        assert_eq!(face_texture_and_tint((1 << 4) | 1, Face::North), ("stone_granite", TintKind::None));
        assert_eq!(face_texture_and_tint((2 << 4) | 0, Face::Up), ("grass_top", TintKind::Grass));
        assert_eq!(face_texture_and_tint((2 << 4) | 0, Face::Down), ("dirt", TintKind::None));
        assert_eq!(face_texture_and_tint((3 << 4) | 2, Face::Up), ("dirt_podzol_top", TintKind::None));
        assert_eq!(face_texture_and_tint((5 << 4) | 5, Face::East), ("planks_big_oak", TintKind::None));
        assert_eq!(face_texture_and_tint((18 << 4) | 0, Face::Up), ("leaves_oak", TintKind::Foliage));
        assert_eq!(face_texture_and_tint((9 << 4) | 0, Face::Up), ("water_still", TintKind::Water));
        assert_eq!(face_texture_and_tint((35 << 4) | 14, Face::North), ("wool_colored_red", TintKind::None));
        assert_eq!(face_texture_and_tint((159 << 4) | 11, Face::North), ("hardened_clay_stained_blue", TintKind::None));
        assert_eq!(face_texture_and_tint((95 << 4) | 5, Face::North), ("glass_lime", TintKind::None));
    }

    #[test]
    fn all_registry_textures_exist_in_189_assets() {
        let tex_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../Client/assets/minecraft/textures/blocks");
        if !tex_dir.is_dir() {
            // Skip gracefully if extracted 1.8.9 assets aren't present on this machine.
            return;
        }
        let mut checked = HashSet::new();
        for id in 0u16..(BLOCK_ID_COUNT as u16) {
            for meta in 0u16..16 {
                let state = (id << 4) | meta;
                for face in Face::ALL {
                    let (name, _tint) = face_texture_and_tint(state, face);
                    if checked.insert(name) {
                        let png = tex_dir.join(format!("{name}.png"));
                        assert!(
                            png.is_file(),
                            "Missing 1.8.9 texture `{name}.png` for block id={id} meta={meta} face={face:?}"
                        );
                    }
                }
            }
        }
        assert!(checked.len() > 200, "expected >200 distinct block textures, got {}", checked.len());
    }

    #[test]
    fn none_section_sky_light_lazy_section_init_diagonal_dirty_and_bulk_void_chunk() {
        let mut world = ClientWorld::new();
        // Place stone roof at y=70 (section 4) at (3, 70, 3). Section 3 (y=48..63) is None!
        world.set_block(3, 70, 3, blocks::STONE);
        assert!(world.chunks.get(&ChunkPos::new(0, 0)).unwrap().sections[3].is_none());
        // Column (3, 3) is occluded -> 0; open column (4, 3) -> 15.
        assert_eq!(world.get_light(3, 50, 3).1, 0);
        assert_eq!(world.get_light(4, 50, 3).1, 15);

        // Lazily allocate section 3 via set_block at (10, 50, 10):
        // column (3, 3) under the roof MUST be initialized to sky_light 0, while open (4, 3) is 15!
        world.set_block(10, 50, 10, blocks::DIRT);
        assert!(world.chunks.get(&ChunkPos::new(0, 0)).unwrap().sections[3].is_some());
        assert_eq!(world.get_light(3, 50, 3).1, 0);
        assert_eq!(world.get_light(4, 50, 3).1, 15);

        // Diagonal chunk dirty on corner block change AND on chunk load:
        let mut states = HashMap::new();
        states.insert(0, vec![blocks::STONE; SECTION_VOLUME]);
        let payload = build_189_chunk_bytes(
            1,
            true,
            true,
            &states,
            &HashMap::new(),
            &HashMap::new(),
            [1u8; 256],
        );
        for &(cx, cz) in &[(-1, 0), (0, 1), (-1, 1), (1, 1)] {
            world.apply_chunk_data(cx, cz, true, 1, true, &payload).unwrap();
        }
        let _ = world.take_dirty_chunks();

        // Reload (0, 0) -> diagonal (-1, 1) and (1, 1) must be marked dirty too!
        world.apply_chunk_data(0, 0, true, 1, true, &payload).unwrap();
        let dirty_load: HashSet<ChunkPos> = world.take_dirty_chunks().into_iter().collect();
        assert!(dirty_load.contains(&ChunkPos::new(-1, 1)));
        assert!(dirty_load.contains(&ChunkPos::new(1, 1)));

        // Block change at corner (0, 5, 15) must mark (-1, 1) dirty!
        world.apply_block_change(0, 5, 15, blocks::COBBLESTONE);
        let dirty_corner: HashSet<ChunkPos> = world.take_dirty_chunks().into_iter().collect();
        assert!(dirty_corner.contains(&ChunkPos::new(0, 0)));
        assert!(dirty_corner.contains(&ChunkPos::new(-1, 0)));
        assert!(dirty_corner.contains(&ChunkPos::new(0, 1)));
        assert!(dirty_corner.contains(&ChunkPos::new(-1, 1)));

        // S26 bulk void chunk (`bitmask == 0`): must NOT unload (0, 0), must clear stale sections,
        // and must copy all 256 biome bytes!
        let mut void_biomes = [2u8; 256]; // Desert
        void_biomes[42] = 21; // Jungle
        world.apply_chunk_bulk_column(0, 0, 0, true, &void_biomes).unwrap();
        let col = world
            .chunks
            .get(&ChunkPos::new(0, 0))
            .expect("S26 bitmask==0 must NOT unload chunk");
        assert!(col.sections.iter().all(|s| s.is_none()), "stale sections must be cleared");
        assert_eq!(col.biomes[0], 2);
        assert_eq!(col.biomes[42], 21);
        assert!(world.take_unloaded_chunks().is_empty());
    }

    #[test]
    fn moving_piston_client_extend_retract_tick_and_offsets() {
        let mut world = ClientWorld::new();
        let base = BlockPos::new(4, 64, 4);
        let front = BlockPos::new(5, 64, 4);
        let pushed_dest = BlockPos::new(6, 64, 4);
        let pushed_dest2 = BlockPos::new(7, 64, 4);

        // Place a sticky piston facing East (5) pushing 2 stone/dirt blocks
        world.set_block(base.x, base.y, base.z, (29 << 4) | 5);
        world.set_block(front.x, front.y, front.z, blocks::STONE);
        world.set_block(pushed_dest.x, pushed_dest.y, pushed_dest.z, blocks::DIRT);

        world.handle_piston_block_action(base, 0, 5, 29);
        assert_eq!(world.moving_pistons.len(), 3);

        let head = world.moving_pistons.get(&front).expect("moving head at front");
        assert_eq!(head.stored_state, (34 << 4) | 5 | 8);
        assert!(head.extending);
        assert!(head.is_head);
        assert_eq!(head.interpolated_offset(0.0), [-1.0, 0.0, 0.0]);

        let pushed1 = world.moving_pistons.get(&pushed_dest).expect("pushed stone");
        assert_eq!(pushed1.stored_state, blocks::STONE);
        assert!(!pushed1.is_head);
        let pushed2 = world.moving_pistons.get(&pushed_dest2).expect("pushed dirt");
        assert_eq!(pushed2.stored_state, blocks::DIRT);

        // Tick 1: 0.0 -> 0.5
        assert!(world.tick_moving_pistons().is_empty());
        let head_t1 = world.moving_pistons.get(&front).unwrap();
        assert_eq!(head_t1.prev_progress, 0.0);
        assert_eq!(head_t1.progress, 0.5);
        assert_eq!(head_t1.interpolated_offset(0.5), [-0.75, 0.0, 0.0]);

        // Tick 2: 0.5 -> 1.0
        assert!(world.tick_moving_pistons().is_empty());
        let head_t2 = world.moving_pistons.get(&front).unwrap();
        assert_eq!(head_t2.prev_progress, 0.5);
        assert_eq!(head_t2.progress, 1.0);
        assert_eq!(head_t2.interpolated_offset(1.0), [0.0, 0.0, 0.0]);

        // Tick 3: finalized and removed
        let finalized: HashSet<BlockPos> = world.tick_moving_pistons().into_iter().collect();
        assert_eq!(finalized.len(), 3);
        assert!(finalized.contains(&front));
        assert!(finalized.contains(&pushed_dest));
        assert!(finalized.contains(&pushed_dest2));
        assert!(world.moving_pistons.is_empty());

        // Sticky retract: head at front, stone at base + 2*East (= pushed_dest)
        world.set_block(front.x, front.y, front.z, (34 << 4) | 5 | 8);
        world.set_block(pushed_dest.x, pushed_dest.y, pushed_dest.z, blocks::STONE);
        world.set_block(pushed_dest2.x, pushed_dest2.y, pushed_dest2.z, blocks::AIR);

        world.handle_piston_block_action(base, 1, 5, 29);
        assert_eq!(world.get_block(base.x, base.y, base.z), (36 << 4) | 5 | 8);
        assert_eq!(world.get_block(front.x, front.y, front.z), (36 << 4) | 5);
        assert_eq!(world.get_block(pushed_dest.x, pushed_dest.y, pushed_dest.z), blocks::AIR);
        let retract_head = world.moving_pistons.get(&base).expect("retracting head at base");
        assert_eq!(retract_head.stored_state, (29 << 4) | 5);
        assert!(!retract_head.extending);
        assert!(retract_head.is_head);
        assert_eq!(retract_head.interpolated_offset(0.0), [1.0, 0.0, 0.0]);

        let pulled = world.moving_pistons.get(&front).expect("pulled stone at front");
        assert_eq!(pulled.stored_state, blocks::STONE);
        assert!(!pulled.extending);
        assert!(!pulled.is_head);

        // Explicit clear_moving_piston removes entry
        world.clear_moving_piston(front);
        assert!(!world.moving_pistons.contains_key(&front));
    }

    #[test]
    fn get_light_from_neighbors_handles_slab_stair_farmland_dark_voxel() {
        // Exact Hypixel Bedwars generator geometry: lower stone slab (44:0) with server-sent
        // `(block=0, sky=0)` inside the slab voxel and `(block=0, sky=15)` in the air above.
        let set_col_light = |col: &mut ChunkColumn, x: usize, y: usize, z: usize, bl: u8, sl: u8| {
            let sec = col.sections[y >> 4].get_or_insert_with(ChunkSection::new_empty);
            sec.set_block_light(x, y & 15, z, bl);
            sec.set_sky_light(x, y & 15, z, sl);
        };
        let mut world = ClientWorld::new();
        let mut col = ChunkColumn::new(ChunkPos::new(0, 0));
        col.set_block(4, 63, 4, blocks::STONE);
        col.set_block(4, 64, 4, 44 << 4); // stone half-slab
        col.set_block(5, 64, 4, 67 << 4); // cobblestone stairs
        col.set_block(6, 64, 4, 60 << 4); // farmland
        col.set_block(7, 64, 4, blocks::STONE); // full opaque cube (must NOT leak neighbor light)
        set_col_light(&mut col, 4, 64, 4, 0, 0);
        set_col_light(&mut col, 5, 64, 4, 0, 0);
        set_col_light(&mut col, 6, 64, 4, 0, 0);
        set_col_light(&mut col, 7, 64, 4, 0, 0);
        for x in 4..=7 {
            set_col_light(&mut col, x, 65, 4, 0, 15);
        }
        world.chunks.insert(ChunkPos::new(0, 0), col);

        // Raw voxel light inside slab/stair/farmland is (0, 0)
        assert_eq!(world.get_light(4, 64, 4), (0, 0));
        assert_eq!(world.get_light(5, 64, 4), (0, 0));
        assert_eq!(world.get_light(6, 64, 4), (0, 0));

        // Neighbor-brightness sampling lifts entities (e.g. dropped iron ingots on slabs) to sky=15!
        assert_eq!(world.get_light_from_neighbors(4, 64, 4), (0, 15));
        assert_eq!(world.get_light_from_neighbors(5, 64, 4), (0, 15));
        assert_eq!(world.get_light_from_neighbors(6, 64, 4), (0, 15));

        // Solid opaque full cube must NEVER borrow neighbor brightness.
        assert_eq!(world.get_light_from_neighbors(7, 64, 4), (0, 0));

        // Nether (`has_sky = false`): slab borrows block light (14) from adjacent air, sky stays 0.
        let mut nether = ClientWorld::new();
        nether.has_sky = false;
        let mut ncol = ChunkColumn::new(ChunkPos::new(0, 0));
        ncol.has_sky = false;
        ncol.set_block(4, 64, 4, 44 << 4);
        set_col_light(&mut ncol, 4, 64, 4, 0, 0);
        set_col_light(&mut ncol, 4, 65, 4, 14, 15);
        nether.chunks.insert(ChunkPos::new(0, 0), ncol);
        assert_eq!(nether.get_light_from_neighbors(4, 64, 4), (14, 0));
    }
}
