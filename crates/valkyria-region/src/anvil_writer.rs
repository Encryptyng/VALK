//! Vanilla Minecraft 1.8.9 Anvil chunk NBT serializer, `.mca` region writer,
//! atomic `level.dat` writer, and `playerdata/<uuid>.dat` reader/writer.
//!
//! Matches official 1.8.9 `AnvilChunkLoader.java`, `RegionFile.java`,
//! `SaveHandler.java`, `WorldInfo.java`, `Entity.java`, `EntityLivingBase.java`,
//! `EntityPlayer.java`, `FoodStats.java`, `InventoryPlayer.java`, and `ItemStack.java`
//! so offline Singleplayer worlds can be modified and saved back in 100% vanilla-compatible format.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::Compression;
use flate2::write::ZlibEncoder;
use valkyria_core::{ChunkPos, storage::atomic_write as atomic_write_bytes};
use crate::level_file::LevelDocument;
use valkyria_nbt::{
    ItemStack, NbtCompound, NbtTag, item_name, read_gzip_nbt, write_gzip_nbt, write_root_nbt,
};
use valkyria_world::{ChunkColumn, NIBBLE_LEN, SECTION_VOLUME, block_props};

use crate::RegionError;
use crate::anvil::LevelDat;
use crate::region::{
    COMPRESSION_ZLIB, HEADER_BYTES, REGION_CHUNK_COUNT, REGION_CHUNKS_SIDE, RegionFile,
    SECTOR_BYTES, local_chunk_coords, region_coords, region_filename,
};

/// Vanilla Anvil `level.dat` storage version (`WorldInfo.java`: `19133` = Anvil).
pub const ANVIL_LEVEL_VERSION: i32 = 19133;

/// Vanilla Anvil chunk NBT format version (`AnvilChunkLoader.java`: `V = 1`).
pub const ANVIL_CHUNK_VERSION: i8 = 1;

/// Maximum number of 4096-byte sectors a single chunk can occupy in `.mca` (1-byte count: `1..=255`).
pub const MAX_CHUNK_SECTORS: usize = 255;

const BIOMES_LEN: usize = 256;
const HEIGHTMAP_LEN: usize = 256;
const MAX_SECTOR_OFFSET: usize = 0x00FF_FFFF;

// ============================================================================
// 1. Anvil Chunk NBT Serializer (`AnvilChunkLoader.java`)
// ============================================================================

/// Optional metadata written alongside block/light/biome data into `Level`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChunkSaveOptions {
    /// Total world time tick when the chunk was last saved (`Level.LastUpdate`).
    pub last_update: i64,
    /// Cumulative ticks players have spent in this chunk (`Level.InhabitedTime`).
    pub inhabited_time: i64,
    /// Whether worldgen decoration/population has run (`Level.TerrainPopulated`).
    pub terrain_populated: bool,
    /// Whether initial sky/block lighting has run (`Level.LightPopulated`).
    pub light_populated: bool,
    /// Entity NBT compounds (`Level.Entities`).
    pub entities: Vec<NbtCompound>,
    /// TileEntity NBT compounds (`Level.TileEntities`).
    pub tile_entities: Vec<NbtCompound>,
    /// Optional pending scheduled block ticks (`Level.TileTicks`).
    pub tile_ticks: Option<Vec<NbtCompound>>,
}

impl Default for ChunkSaveOptions {
    fn default() -> Self {
        Self {
            last_update: 0,
            inhabited_time: 0,
            terrain_populated: true,
            light_populated: true,
            entities: Vec::new(),
            tile_entities: Vec::new(),
            tile_ticks: None,
        }
    }
}

/// Compute the 256-entry vanilla 1.8.9 `HeightMap` (`[i32; 256]`) for a [`ChunkColumn`].
///
/// Mirrors `Chunk.java::generateSkylightMap`:
/// indexed by `(z << 4) | x`, storing the Y coordinate immediately above the highest block
/// with `Block.lightOpacity != 0` (or `0` if the entire column has zero light opacity).
pub fn compute_height_map(col: &ChunkColumn) -> Vec<i32> {
    let mut height_map = vec![0i32; HEIGHTMAP_LEN];

    let Some(top_sec) = col.sections.iter().rposition(|sec| sec.is_some()) else {
        return height_map;
    };
    let max_y = (top_sec + 1) * 16;

    for z in 0..16 {
        for x in 0..16 {
            for y in (1..=max_y).rev() {
                let state = col.get_block(x, y - 1, z);
                if block_props(state).light_opacity != 0 {
                    height_map[(z << 4) | x] = y as i32;
                    break;
                }
            }
        }
    }

    height_map
}

/// Serialize a [`ChunkColumn`] into a vanilla Minecraft 1.8.9 Anvil root `NbtCompound`.
///
/// Matches `AnvilChunkLoader.saveChunk` + `AnvilChunkLoader.writeChunkToNBT`:
/// returns the root compound containing `"Level"` with exact 1.8.9 tags:
/// `V = 1`, `xPos`, `zPos`, `LastUpdate`, `LightPopulated`, `TerrainPopulated`,
/// `InhabitedTime`, `Biomes` (`[i8; 256]`), `HeightMap` (`[i32; 256]`), `Sections`
/// (`Y`, `Blocks` `[i8; 4096]`, optional `Add` `[i8; 2048]` when any block ID > 255,
/// `Data` `[i8; 2048]`, `BlockLight` `[i8; 2048]`, `SkyLight` `[i8; 2048]`),
/// `Entities`, and `TileEntities`.
pub fn write_chunk_to_anvil_nbt(chunk_pos: ChunkPos, col: &ChunkColumn) -> NbtCompound {
    write_chunk_to_anvil_nbt_with_options(chunk_pos, col, &ChunkSaveOptions::default())
}

/// Serialize a [`ChunkColumn`] into a vanilla 1.8.9 Anvil root `NbtCompound` with custom metadata.
pub fn write_chunk_to_anvil_nbt_with_options(
    chunk_pos: ChunkPos,
    col: &ChunkColumn,
    opts: &ChunkSaveOptions,
) -> NbtCompound {
    let mut level = NbtCompound::new();
    level.set_byte("V", ANVIL_CHUNK_VERSION);
    level.set_int("xPos", chunk_pos.x);
    level.set_int("zPos", chunk_pos.z);
    level.set_long("LastUpdate", opts.last_update);
    level.set_int_array("HeightMap", compute_height_map(col));
    level.set_bool("TerrainPopulated", opts.terrain_populated);
    level.set_bool("LightPopulated", opts.light_populated);
    level.set_long("InhabitedTime", opts.inhabited_time);

    let mut sections_nbt = Vec::new();
    for (sec_y, sec_opt) in col.sections.iter().enumerate() {
        let Some(sec) = sec_opt else {
            continue;
        };

        let mut blocks = vec![0i8; SECTION_VOLUME];
        let mut data = vec![0i8; NIBBLE_LEN];
        let mut add: Option<Vec<i8>> = None;

        for (idx, &state) in sec.states.iter().enumerate() {
            let block_id = state >> 4;
            let meta = (state & 0x0F) as u8;

            blocks[idx] = (block_id & 0xFF) as u8 as i8;
            set_nibble_i8(&mut data, idx, meta);

            let high_nibble = ((block_id >> 8) & 0x0F) as u8;
            if high_nibble != 0 {
                let add_arr = add.get_or_insert_with(|| vec![0i8; NIBBLE_LEN]);
                set_nibble_i8(add_arr, idx, high_nibble);
            }
        }

        let block_light: Vec<i8> = sec.block_light.iter().map(|&b| b as i8).collect();
        let sky_light: Vec<i8> = if col.has_sky {
            sec.sky_light.iter().map(|&b| b as i8).collect()
        } else {
            vec![0i8; NIBBLE_LEN]
        };

        let mut sec_compound = NbtCompound::new();
        sec_compound.set_byte("Y", sec_y as i8);
        sec_compound.set_byte_array("Blocks", blocks);
        sec_compound.set_byte_array("Data", data);
        if let Some(add_arr) = add {
            sec_compound.set_byte_array("Add", add_arr);
        }
        sec_compound.set_byte_array("BlockLight", block_light);
        sec_compound.set_byte_array("SkyLight", sky_light);

        sections_nbt.push(NbtTag::Compound(sec_compound));
    }

    level.set_list("Sections", sections_nbt);

    let biomes: Vec<i8> = col.biomes.iter().map(|&b| b as i8).collect();
    debug_assert_eq!(biomes.len(), BIOMES_LEN);
    level.set_byte_array("Biomes", biomes);

    let entities: Vec<NbtTag> = opts
        .entities
        .iter()
        .cloned()
        .map(NbtTag::Compound)
        .collect();
    level.set_list("Entities", entities);

    let tile_entities: Vec<NbtTag> = opts
        .tile_entities
        .iter()
        .cloned()
        .map(NbtTag::Compound)
        .collect();
    level.set_list("TileEntities", tile_entities);

    if let Some(ticks) = &opts.tile_ticks {
        let tick_tags: Vec<NbtTag> = ticks.iter().cloned().map(NbtTag::Compound).collect();
        level.set_list("TileTicks", tick_tags);
    }

    let mut root = NbtCompound::new();
    root.set_compound("Level", level);
    root
}

/// Extract `Level.InhabitedTime` (ticks players have spent in a chunk) from an Anvil chunk NBT root.
///
/// Mirrors `AnvilChunkLoader.readChunkFromNBT` (`InhabitedTime`, defaulting to `0` when absent).
pub fn extract_chunk_inhabited_time(root: &NbtCompound) -> i64 {
    root.get_compound("Level")
        .and_then(|level| level.get("InhabitedTime"))
        .and_then(tag_as_i64_lossy)
        .unwrap_or(0)
}

/// Update an existing Anvil chunk root NBT with modified blocks/lighting/biomes from `col`,
/// preserving existing `Entities`, `TileEntities`, and `TileTicks`, and optionally updating
/// `Level.InhabitedTime` when `inhabited_time` is `Some` (or preserving the existing value when `None`).
pub fn update_chunk_nbt_blocks_with_inhabited_time(
    existing_root: &NbtCompound,
    chunk_pos: ChunkPos,
    col: &ChunkColumn,
    last_update: i64,
    inhabited_time: Option<i64>,
) -> NbtCompound {
    let mut opts = ChunkSaveOptions {
        last_update,
        ..ChunkSaveOptions::default()
    };

    if let Some(level) = existing_root.get_compound("Level") {
        if let Some(inhabited) = level.get("InhabitedTime").and_then(tag_as_i64_lossy) {
            opts.inhabited_time = inhabited;
        }
        if let Some(tp) = level.get_bool("TerrainPopulated") {
            opts.terrain_populated = tp;
        }
        if let Some(lp) = level.get_bool("LightPopulated") {
            opts.light_populated = lp;
        }
        if let Some(list) = level.get_list("Entities") {
            opts.entities = list
                .iter()
                .filter_map(|t| match t {
                    NbtTag::Compound(c) => Some(c.clone()),
                    _ => None,
                })
                .collect();
        }
        if let Some(list) = level.get_list("TileEntities") {
            opts.tile_entities = list
                .iter()
                .filter_map(|t| match t {
                    NbtTag::Compound(c) => Some(c.clone()),
                    _ => None,
                })
                .collect();
        }
        if let Some(list) = level.get_list("TileTicks") {
            opts.tile_ticks = Some(
                list.iter()
                    .filter_map(|t| match t {
                        NbtTag::Compound(c) => Some(c.clone()),
                        _ => None,
                    })
                    .collect(),
            );
        }
    }

    if let Some(inhabited) = inhabited_time {
        opts.inhabited_time = inhabited;
    }

    write_chunk_to_anvil_nbt_with_options(chunk_pos, col, &opts)
}

#[inline]
fn set_nibble_i8(arr: &mut [i8], idx: usize, val: u8) {
    let byte_idx = idx >> 1;
    let cur = arr[byte_idx] as u8;
    let clamped = val & 0x0F;
    let updated = if (idx & 1) == 0 {
        (cur & 0xF0) | clamped
    } else {
        (cur & 0x0F) | (clamped << 4)
    };
    arr[byte_idx] = updated as i8;
}

// ============================================================================
// 2. Anvil `.mca` 4096-byte Sector Region Writer (`RegionFile.java`)
// ============================================================================

/// Read/write builder for vanilla Minecraft 1.8.9 `.mca` Anvil region files.
///
/// Mirrors `net.minecraft.world.chunk.storage.RegionFile`:
/// - 8192-byte header (4096-byte big-endian location table + 4096-byte Unix timestamp table)
/// - 4096-byte sectors starting at sector 2
/// - Zlib-compressed (`compression_type = 2`) chunk NBT payloads prefixed by 4-byte length + 1-byte type
/// - In-place sector reuse when updated chunks fit, contiguous free-sector reuse, or clean append
#[derive(Debug, Clone)]
pub struct RegionWriter {
    path: Option<PathBuf>,
    data: Vec<u8>,
    locations: [u32; REGION_CHUNK_COUNT],
    timestamps: [u32; REGION_CHUNK_COUNT],
    sector_free: Vec<bool>,
}

impl RegionWriter {
    /// Create a fresh empty `.mca` region buffer containing only the 8192-byte zeroed header.
    pub fn new_empty() -> Self {
        Self {
            path: None,
            data: vec![0u8; HEADER_BYTES],
            locations: [0u32; REGION_CHUNK_COUNT],
            timestamps: [0u32; REGION_CHUNK_COUNT],
            sector_free: vec![false, false],
        }
    }

    /// Open an existing `.mca` file from disk, or initialize a fresh 8192-byte region if absent or empty.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, RegionError> {
        let path_buf = path.as_ref().to_path_buf();
        if !path_buf.exists() {
            let mut writer = Self::new_empty();
            writer.path = Some(path_buf);
            return Ok(writer);
        }

        let bytes = fs::read(&path_buf)?;
        if bytes.is_empty() {
            let mut writer = Self::new_empty();
            writer.path = Some(path_buf);
            return Ok(writer);
        }

        let mut writer = Self::from_bytes(bytes)?;
        writer.path = Some(path_buf);
        Ok(writer)
    }

    /// Parse an existing `.mca` byte buffer for modification.
    ///
    /// Pads any trailing partial sector to a 4096-byte boundary with zero bytes.
    pub fn from_bytes(mut data: Vec<u8>) -> Result<Self, RegionError> {
        if data.len() < HEADER_BYTES {
            return Err(RegionError::InvalidHeader {
                expected: HEADER_BYTES,
                actual: data.len(),
            });
        }

        let remainder = data.len() % SECTOR_BYTES;
        if remainder != 0 {
            data.resize(data.len() + (SECTOR_BYTES - remainder), 0);
        }

        let total_sectors = data.len() / SECTOR_BYTES;
        let mut sector_free = vec![true; total_sectors];
        sector_free[0] = false;
        sector_free[1] = false;

        let mut locations = [0u32; REGION_CHUNK_COUNT];
        for (i, slot) in locations.iter_mut().enumerate() {
            let off = i * 4;
            let entry = u32::from_be_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
            *slot = entry;
            if entry != 0 {
                let sec_off = (entry >> 8) as usize;
                let sec_cnt = (entry & 0xFF) as usize;
                if sec_off >= 2 && sec_cnt > 0 && sec_off.saturating_add(sec_cnt) <= total_sectors {
                    for flag in &mut sector_free[sec_off..sec_off + sec_cnt] {
                        *flag = false;
                    }
                }
            }
        }

        let mut timestamps = [0u32; REGION_CHUNK_COUNT];
        for (i, slot) in timestamps.iter_mut().enumerate() {
            let off = SECTOR_BYTES + i * 4;
            *slot = u32::from_be_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
        }

        Ok(Self {
            path: None,
            data,
            locations,
            timestamps,
            sector_free,
        })
    }

    #[inline]
    fn slot_index(local_x: usize, local_z: usize) -> Option<usize> {
        if local_x < REGION_CHUNKS_SIDE && local_z < REGION_CHUNKS_SIDE {
            Some(local_x + local_z * REGION_CHUNKS_SIDE)
        } else {
            None
        }
    }

    /// Return the path associated with this writer if opened via [`RegionWriter::open`].
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// Return `true` if a chunk is currently stored at `(local_x, local_z)`.
    #[inline]
    pub fn has_chunk(&self, local_x: usize, local_z: usize) -> bool {
        Self::slot_index(local_x, local_z).is_some_and(|idx| self.locations[idx] != 0)
    }

    /// Return the `(sector_offset, sector_count)` header entry for `(local_x, local_z)`, if present.
    pub fn chunk_sector_allocation(&self, local_x: usize, local_z: usize) -> Option<(usize, usize)> {
        let idx = Self::slot_index(local_x, local_z)?;
        let entry = self.locations[idx];
        if entry == 0 {
            None
        } else {
            Some(((entry >> 8) as usize, (entry & 0xFF) as usize))
        }
    }

    /// Return the 32-bit Unix timestamp recorded for `(local_x, local_z)`.
    #[inline]
    pub fn chunk_timestamp(&self, local_x: usize, local_z: usize) -> Option<u32> {
        Self::slot_index(local_x, local_z).map(|idx| self.timestamps[idx])
    }

    /// Return the number of populated chunks in this region.
    pub fn chunk_count(&self) -> usize {
        self.locations.iter().filter(|&&entry| entry != 0).count()
    }

    /// Return the total number of 4096-byte sectors in the region buffer (including the 2 header sectors).
    pub fn sector_count(&self) -> usize {
        self.sector_free.len()
    }

    /// Borrow the raw `.mca` byte buffer.
    pub fn as_bytes(&self) -> &[u8] {
        &self.data
    }

    /// Consume this writer and return the raw `.mca` byte buffer.
    pub fn into_bytes(self) -> Vec<u8> {
        self.data
    }

    /// Construct a read-only [`RegionFile`] view from the current buffer contents.
    pub fn to_region_file(&self) -> Result<RegionFile, RegionError> {
        RegionFile::from_bytes(self.data.clone())
    }

    /// Serialize and write a [`ChunkColumn`] at its region-local coordinates using the current Unix timestamp.
    pub fn write_chunk(&mut self, chunk_pos: ChunkPos, col: &ChunkColumn) -> Result<(), RegionError> {
        let (lx, lz) = local_chunk_coords(chunk_pos.x, chunk_pos.z);
        let root = write_chunk_to_anvil_nbt(chunk_pos, col);
        self.write_chunk_nbt(lx, lz, &root)
    }

    /// Compress and write a chunk's root `NbtCompound` at `(local_x, local_z)` using the current Unix timestamp.
    pub fn write_chunk_nbt(
        &mut self,
        local_x: usize,
        local_z: usize,
        root: &NbtCompound,
    ) -> Result<(), RegionError> {
        self.write_chunk_nbt_with_timestamp(local_x, local_z, root, current_unix_seconds())
    }

    /// Compress and write a chunk's root `NbtCompound` at `(local_x, local_z)` with an explicit Unix timestamp.
    ///
    /// Uses Zlib compression (`compression_type = 2`), matching vanilla `RegionFile.java`:
    /// - Reuses the chunk's existing sectors in-place when `needed_sectors <= prev_sectors`
    ///   (freeing any trailing excess sectors).
    /// - Otherwise frees the old sectors, searches for the first contiguous free sector run,
    ///   or cleanly appends new 4096-byte sectors to the end of the file.
    pub fn write_chunk_nbt_with_timestamp(
        &mut self,
        local_x: usize,
        local_z: usize,
        root: &NbtCompound,
        timestamp: u32,
    ) -> Result<(), RegionError> {
        let slot = Self::slot_index(local_x, local_z)
            .ok_or(RegionError::ChunkOutOfBounds { local_x, local_z })?;

        let mut raw_nbt = Vec::new();
        write_root_nbt(&mut raw_nbt, root).map_err(RegionError::Nbt)?;

        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&raw_nbt)?;
        let compressed = encoder.finish()?;

        // Payload on disk: 4-byte BE length (`compressed.len() + 1`), 1-byte compression ID (2),
        // followed by `compressed` bytes, zero-padded to a 4096-byte sector multiple.
        let chunk_len = compressed.len() + 1;
        let total_bytes = 4 + chunk_len;
        let needed_sectors = total_bytes.div_ceil(SECTOR_BYTES);

        if needed_sectors > MAX_CHUNK_SECTORS {
            return Err(RegionError::CorruptChunkLength {
                local_x,
                local_z,
                byte_len: chunk_len,
                max_bytes: MAX_CHUNK_SECTORS * SECTOR_BYTES,
            });
        }

        let prev_entry = self.locations[slot];
        let prev_off = (prev_entry >> 8) as usize;
        let prev_cnt = (prev_entry & 0xFF) as usize;
        let prev_valid = prev_entry != 0
            && prev_off >= 2
            && prev_cnt > 0
            && prev_off.saturating_add(prev_cnt) <= self.sector_free.len();

        let target_sector = if prev_valid && needed_sectors <= prev_cnt {
            // Reuse existing sectors in-place; release any excess trailing sectors cleanly.
            if needed_sectors < prev_cnt {
                for sec in (prev_off + needed_sectors)..(prev_off + prev_cnt) {
                    self.sector_free[sec] = true;
                    let start = sec * SECTOR_BYTES;
                    self.data[start..start + SECTOR_BYTES].fill(0);
                }
            }
            prev_off
        } else {
            // Free previously owned sectors first so an adjacent free run can be coalesced.
            if prev_valid {
                for sec in prev_off..(prev_off + prev_cnt) {
                    self.sector_free[sec] = true;
                    let start = sec * SECTOR_BYTES;
                    self.data[start..start + SECTOR_BYTES].fill(0);
                }
            }

            if let Some(run_start) = self.find_free_sector_run(needed_sectors) {
                for flag in &mut self.sector_free[run_start..run_start + needed_sectors] {
                    *flag = false;
                }
                run_start
            } else {
                let new_off = self.sector_free.len();
                if new_off > MAX_SECTOR_OFFSET {
                    return Err(RegionError::CorruptChunkOffset {
                        local_x,
                        local_z,
                        sector_offset: new_off,
                        sector_count: needed_sectors,
                        total_sectors: self.sector_free.len(),
                    });
                }
                self.data
                    .resize(self.data.len() + needed_sectors * SECTOR_BYTES, 0);
                self.sector_free
                    .resize(self.sector_free.len() + needed_sectors, false);
                new_off
            }
        };

        // Write chunk payload into `target_sector..target_sector + needed_sectors`.
        let byte_off = target_sector * SECTOR_BYTES;
        let alloc_bytes = needed_sectors * SECTOR_BYTES;
        self.data[byte_off..byte_off + 4].copy_from_slice(&(chunk_len as u32).to_be_bytes());
        self.data[byte_off + 4] = COMPRESSION_ZLIB;
        self.data[byte_off + 5..byte_off + 5 + compressed.len()].copy_from_slice(&compressed);
        self.data[byte_off + 5 + compressed.len()..byte_off + alloc_bytes].fill(0);

        // Update big-endian location entry (`(offset << 8) | count`) and timestamp table.
        let loc_entry = ((target_sector as u32) << 8) | (needed_sectors as u32);
        self.set_location_entry(slot, loc_entry);
        self.set_timestamp_entry(slot, timestamp);

        Ok(())
    }

    /// Remove a chunk from this region, zeroing its header entries and freeing its sectors.
    ///
    /// Returns `Ok(true)` if a chunk was present and removed, or `Ok(false)` if already absent.
    pub fn remove_chunk(&mut self, local_x: usize, local_z: usize) -> Result<bool, RegionError> {
        let slot = Self::slot_index(local_x, local_z)
            .ok_or(RegionError::ChunkOutOfBounds { local_x, local_z })?;

        let prev_entry = self.locations[slot];
        if prev_entry == 0 {
            return Ok(false);
        }

        let prev_off = (prev_entry >> 8) as usize;
        let prev_cnt = (prev_entry & 0xFF) as usize;
        if prev_off >= 2 && prev_cnt > 0 && prev_off.saturating_add(prev_cnt) <= self.sector_free.len()
        {
            for sec in prev_off..(prev_off + prev_cnt) {
                self.sector_free[sec] = true;
                let start = sec * SECTOR_BYTES;
                self.data[start..start + SECTOR_BYTES].fill(0);
            }
        }

        self.set_location_entry(slot, 0);
        self.set_timestamp_entry(slot, 0);
        Ok(true)
    }

    /// Atomically persist this region back to the path it was opened from.
    pub fn save(&self) -> Result<(), RegionError> {
        let path = self.path.as_deref().ok_or_else(|| {
            RegionError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "RegionWriter has no associated file path; use save_to(path)",
            ))
        })?;
        self.save_to(path)
    }

    /// Atomically write the `.mca` buffer to `path` via temp file + rename.
    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<(), RegionError> {
        atomic_write_bytes(path.as_ref(), &self.data)?;
        Ok(())
    }

    fn find_free_sector_run(&self, needed: usize) -> Option<usize> {
        let mut run_start = 0usize;
        let mut run_len = 0usize;

        for (sec, &is_free) in self.sector_free.iter().enumerate().skip(2) {
            if is_free {
                if run_len == 0 {
                    run_start = sec;
                }
                run_len += 1;
                if run_len >= needed {
                    return Some(run_start);
                }
            } else {
                run_len = 0;
            }
        }

        None
    }

    #[inline]
    fn set_location_entry(&mut self, slot: usize, entry: u32) {
        self.locations[slot] = entry;
        let off = slot * 4;
        self.data[off..off + 4].copy_from_slice(&entry.to_be_bytes());
    }

    #[inline]
    fn set_timestamp_entry(&mut self, slot: usize, timestamp: u32) {
        self.timestamps[slot] = timestamp;
        let off = SECTOR_BYTES + slot * 4;
        self.data[off..off + 4].copy_from_slice(&timestamp.to_be_bytes());
    }
}

/// Returns the vanilla 1.8.9 `.mca` region directory for `dimension`:
/// - `0` (Overworld): `<world_dir>/region`
/// - `-1` (Nether): `<world_dir>/DIM-1/region`
/// - `1` (The End): `<world_dir>/DIM1/region`
pub fn region_dir_for_dimension(world_dir: &Path, dimension: i8) -> PathBuf {
    match dimension {
        -1 => world_dir.join("DIM-1").join("region"),
        1 => world_dir.join("DIM1").join("region"),
        _ => world_dir.join("region"),
    }
}

/// Atomically writes `bytes` to `path` via temp file + rename (safe against crash corruption).
pub fn atomic_write_file(path: &Path, bytes: &[u8]) -> Result<(), RegionError> {
    atomic_write_bytes(path, bytes)?;
    Ok(())
}

/// Save a batch of modified [`ChunkColumn`]s into `<world_dir>/region/r.<rx>.<rz>.mca` files,
/// preserving existing `TileEntities`, `Entities`, `TileTicks`, and `InhabitedTime` for any
/// chunk that already existed on disk.
pub fn save_world_chunks<'a>(
    world_dir: &Path,
    chunks: impl IntoIterator<Item = (ChunkPos, &'a ChunkColumn)>,
) -> Result<usize, RegionError> {
    save_world_chunks_in_dim_with_last_update(world_dir, 0, chunks, None)
}

/// Save a batch of modified [`ChunkColumn`]s for `dimension` (`0`, `-1`, `1`) into its Anvil
/// `.mca` region directory, preserving existing `TileEntities`, `Entities`, `TileTicks`, and
/// `InhabitedTime` on disk, with an optional explicit `LastUpdate` tick timestamp.
///
/// When `last_update` is `None`, existing chunks retain their previous `LastUpdate` value
/// (defaulting to `0` if absent) and newly written chunks use `0`.
pub fn save_world_chunks_in_dim_with_last_update<'a>(
    world_dir: &Path,
    dimension: i8,
    chunks: impl IntoIterator<Item = (ChunkPos, &'a ChunkColumn)>,
    last_update: Option<i64>,
) -> Result<usize, RegionError> {
    save_world_chunks_in_dim_with_extras(world_dir, dimension, chunks, last_update, None, None)
}

/// Save a batch of modified [`ChunkColumn`]s for `dimension` (`0`, `-1`, `1`) into its Anvil
/// `.mca` region directory, with an optional explicit `LastUpdate` tick timestamp and optional
/// per-chunk `TileEntities` and `Entities` compound lists.
///
/// When `tile_entities_by_chunk` or `entities_by_chunk` is `Some(map)`, each saved chunk's
/// `Level.TileEntities` / `Level.Entities` is populated from `map.get(&cp)` (or empty if absent).
/// When `None`, any existing on-disk `TileEntities` / `Entities` are preserved.
pub fn save_world_chunks_in_dim_with_extras<'a>(
    world_dir: &Path,
    dimension: i8,
    chunks: impl IntoIterator<Item = (ChunkPos, &'a ChunkColumn)>,
    last_update: Option<i64>,
    tile_entities_by_chunk: Option<&HashMap<ChunkPos, Vec<NbtCompound>>>,
    entities_by_chunk: Option<&HashMap<ChunkPos, Vec<NbtCompound>>>,
) -> Result<usize, RegionError> {
    save_world_chunks_in_dim_with_metadata(
        world_dir,
        dimension,
        chunks,
        last_update,
        tile_entities_by_chunk,
        entities_by_chunk,
        None,
    )
}

/// Save a batch of modified [`ChunkColumn`]s for `dimension` (`0`, `-1`, `1`) into its Anvil
/// `.mca` region directory, with optional `LastUpdate`, per-chunk `TileEntities`, `Entities`,
/// and `InhabitedTime` overrides.
///
/// When `inhabited_time_by_chunk` is `Some(map)` and contains `cp`, `Level.InhabitedTime` is set
/// to that value; otherwise any existing on-disk `InhabitedTime` is preserved (or `0` for new chunks).
pub fn save_world_chunks_in_dim_with_metadata<'a>(
    world_dir: &Path,
    dimension: i8,
    chunks: impl IntoIterator<Item = (ChunkPos, &'a ChunkColumn)>,
    last_update: Option<i64>,
    tile_entities_by_chunk: Option<&HashMap<ChunkPos, Vec<NbtCompound>>>,
    entities_by_chunk: Option<&HashMap<ChunkPos, Vec<NbtCompound>>>,
    inhabited_time_by_chunk: Option<&HashMap<ChunkPos, i64>>,
) -> Result<usize, RegionError> {
    let region_dir = region_dir_for_dimension(world_dir, dimension);
    fs::create_dir_all(&region_dir)?;

    let mut grouped: HashMap<(i32, i32), Vec<(ChunkPos, &'a ChunkColumn)>> = HashMap::new();
    let mut written = 0usize;
    for (cp, col) in chunks {
        grouped
            .entry(region_coords(cp.x, cp.z))
            .or_default()
            .push((cp, col));
    }

    for ((rx, rz), region_chunks) in grouped {
        let path = region_dir.join(region_filename(rx, rz));
        let mut writer = RegionWriter::open(&path)?;
        let existing_region = writer.to_region_file().ok();
        for (cp, col) in region_chunks {
            let (lx, lz) = local_chunk_coords(cp.x, cp.z);
            let existing_nbt = existing_region
                .as_ref()
                .and_then(|rf| rf.read_chunk_nbt(lx, lz).ok().flatten());
            let explicit_inhabited = inhabited_time_by_chunk.and_then(|m| m.get(&cp).copied());
            let root = if let Some(ref existing) = existing_nbt {
                let effective_last_update = last_update.unwrap_or_else(|| {
                    existing
                        .get_compound("Level")
                        .and_then(|lvl| lvl.get_long("LastUpdate"))
                        .unwrap_or(0)
                });
                let mut updated = update_chunk_nbt_blocks_with_inhabited_time(
                    existing,
                    cp,
                    col,
                    effective_last_update,
                    explicit_inhabited,
                );
                if let Some(NbtTag::Compound(lvl)) = updated.get_mut("Level") {
                    if let Some(te_map) = tile_entities_by_chunk {
                        let te_tags = te_map
                            .get(&cp)
                            .map(|v| v.iter().cloned().map(NbtTag::Compound).collect())
                            .unwrap_or_default();
                        lvl.set_list("TileEntities", te_tags);
                    }
                    if let Some(ent_map) = entities_by_chunk {
                        let ent_tags = ent_map
                            .get(&cp)
                            .map(|v| v.iter().cloned().map(NbtTag::Compound).collect())
                            .unwrap_or_default();
                        lvl.set_list("Entities", ent_tags);
                    }
                }
                updated
            } else if last_update.is_some()
                || tile_entities_by_chunk.is_some()
                || entities_by_chunk.is_some()
                || explicit_inhabited.is_some()
            {
                write_chunk_to_anvil_nbt_with_options(
                    cp,
                    col,
                    &ChunkSaveOptions {
                        last_update: last_update.unwrap_or(0),
                        inhabited_time: explicit_inhabited.unwrap_or(0),
                        tile_entities: tile_entities_by_chunk
                            .and_then(|m| m.get(&cp).cloned())
                            .unwrap_or_default(),
                        entities: entities_by_chunk
                            .and_then(|m| m.get(&cp).cloned())
                            .unwrap_or_default(),
                        ..ChunkSaveOptions::default()
                    },
                )
            } else {
                write_chunk_to_anvil_nbt(cp, col)
            };
            writer.write_chunk_nbt(lx, lz, &root)?;
            written += 1;
        }
        writer.save()?;
    }

    Ok(written)
}

// ============================================================================
// 3. `level.dat` & `playerdata/<uuid>.dat` Writers/Readers
// ============================================================================

/// Extended vanilla Minecraft 1.8.9 `level.dat` (`Data` compound) metadata covering WorldBorder,
/// weather timers, `MapFeatures`, and `Difficulty` (`WorldInfo.java:41-50, 77-166, 242-273`).
#[derive(Debug, Clone, PartialEq)]
pub struct LevelDatExtras {
    /// World border center X (`Data.BorderCenterX`, default `0.0`).
    pub border_center_x: f64,
    /// World border center Z (`Data.BorderCenterZ`, default `0.0`).
    pub border_center_z: f64,
    /// Current world border diameter (`Data.BorderSize`, default `60_000_000.0`).
    pub border_size: f64,
    /// Remaining world border lerp duration in ms (`Data.BorderSizeLerpTime`, default `0`).
    pub border_size_lerp_time: i64,
    /// Target world border diameter (`Data.BorderSizeLerpTarget`, default `0.0`).
    pub border_size_lerp_target: f64,
    /// Safe buffer outside world border in blocks (`Data.BorderSafeZone`, default `5.0`).
    pub border_safe_zone: f64,
    /// Damage per block outside border safe zone (`Data.BorderDamagePerBlock`, default `0.2`).
    pub border_damage_per_block: f64,
    /// Warning distance in blocks (`Data.BorderWarningBlocks`, default `5`).
    pub border_warning_blocks: i32,
    /// Warning time in seconds (`Data.BorderWarningTime`, default `15`).
    pub border_warning_time: i32,
    /// Forced clear weather timer in ticks (`Data.clearWeatherTime`, default `0`).
    pub clear_weather_time: i32,
    /// Whether it is currently raining (`Data.raining`, default `false`).
    pub raining: bool,
    /// Rain state timer in ticks (`Data.rainTime`, default `0`).
    pub rain_time: i32,
    /// Whether a thunderstorm is active (`Data.thundering`, default `false`).
    pub thundering: bool,
    /// Thunder state timer in ticks (`Data.thunderTime`, default `0`).
    pub thunder_time: i32,
    /// Whether structures generate (`Data.MapFeatures`, default `true`).
    pub map_features: bool,
    /// World difficulty (`Data.Difficulty`: `0`=Peaceful, `1`=Easy, `2`=Normal, `3`=Hard; default `2`).
    pub difficulty: u8,
    /// Whether world difficulty is locked (`Data.DifficultyLocked`, default `false`).
    pub difficulty_locked: bool,
}

impl Default for LevelDatExtras {
    fn default() -> Self {
        Self {
            border_center_x: 0.0,
            border_center_z: 0.0,
            border_size: 60_000_000.0,
            border_size_lerp_time: 0,
            border_size_lerp_target: 0.0,
            border_safe_zone: 5.0,
            border_damage_per_block: 0.2,
            border_warning_blocks: 5,
            border_warning_time: 15,
            clear_weather_time: 0,
            raining: false,
            rain_time: 0,
            thundering: false,
            thunder_time: 0,
            map_features: true,
            difficulty: 2, // EnumDifficulty.NORMAL
            difficulty_locked: false,
        }
    }
}

/// Parse vanilla 1.8.9 WorldBorder, weather timers, `MapFeatures`, and `Difficulty` tags
/// from a decoded `level.dat` root compound (`WorldInfo.java:77-166`).
pub fn parse_level_dat_extras(root: &NbtCompound) -> Result<LevelDatExtras, RegionError> {
    let data = root
        .get_compound("Data")
        .ok_or(RegionError::MissingTag("Data"))?;

    let mut out = LevelDatExtras::default();
    if let Some(v) = data.get("BorderCenterX").and_then(tag_as_f64_lossy) {
        out.border_center_x = v;
    }
    if let Some(v) = data.get("BorderCenterZ").and_then(tag_as_f64_lossy) {
        out.border_center_z = v;
    }
    if let Some(v) = data.get("BorderSize").and_then(tag_as_f64_lossy) {
        out.border_size = v;
    }
    if let Some(v) = data.get("BorderSizeLerpTime").and_then(tag_as_i64_lossy) {
        out.border_size_lerp_time = v;
    }
    if let Some(v) = data.get("BorderSizeLerpTarget").and_then(tag_as_f64_lossy) {
        out.border_size_lerp_target = v;
    }
    if let Some(v) = data.get("BorderSafeZone").and_then(tag_as_f64_lossy) {
        out.border_safe_zone = v;
    }
    if let Some(v) = data.get("BorderDamagePerBlock").and_then(tag_as_f64_lossy) {
        out.border_damage_per_block = v;
    }
    if let Some(v) = data.get("BorderWarningBlocks").and_then(NbtTag::as_i32_lossy) {
        out.border_warning_blocks = v;
    }
    if let Some(v) = data.get("BorderWarningTime").and_then(NbtTag::as_i32_lossy) {
        out.border_warning_time = v;
    }
    if let Some(v) = data.get("clearWeatherTime").and_then(NbtTag::as_i32_lossy) {
        out.clear_weather_time = v;
    }
    if let Some(v) = data.get("raining").and_then(tag_as_bool_lossy) {
        out.raining = v;
    }
    if let Some(v) = data.get("rainTime").and_then(NbtTag::as_i32_lossy) {
        out.rain_time = v;
    }
    if let Some(v) = data.get("thundering").and_then(tag_as_bool_lossy) {
        out.thundering = v;
    }
    if let Some(v) = data.get("thunderTime").and_then(NbtTag::as_i32_lossy) {
        out.thunder_time = v;
    }
    if let Some(v) = data.get("MapFeatures").and_then(tag_as_bool_lossy) {
        out.map_features = v;
    }
    if let Some(v) = data.get("Difficulty").and_then(NbtTag::as_i32_lossy) {
        out.difficulty = (v.rem_euclid(4)) as u8;
    }
    if let Some(v) = data.get("DifficultyLocked").and_then(tag_as_bool_lossy) {
        out.difficulty_locked = v;
    }
    Ok(out)
}

/// Read and parse [`LevelDatExtras`] from a GZip-compressed vanilla 1.8.9 `level.dat` file.
pub fn read_level_dat_extras(path: &Path) -> Result<LevelDatExtras, RegionError> {
    let file = File::open(path)?;
    let root = read_gzip_nbt(BufReader::new(file))?;
    parse_level_dat_extras(&root)
}

/// Write all [`LevelDatExtras`] fields onto a `level.dat` `"Data"` compound (`WorldInfo.java:242-273`).
pub fn apply_level_dat_extras(data: &mut NbtCompound, extras: &LevelDatExtras) {
    data.set_bool("MapFeatures", extras.map_features);
    data.set_int("clearWeatherTime", extras.clear_weather_time);
    data.set_int("rainTime", extras.rain_time);
    data.set_bool("raining", extras.raining);
    data.set_int("thunderTime", extras.thunder_time);
    data.set_bool("thundering", extras.thundering);
    data.set_double("BorderCenterX", extras.border_center_x);
    data.set_double("BorderCenterZ", extras.border_center_z);
    data.set_double("BorderSize", extras.border_size);
    data.set_long("BorderSizeLerpTime", extras.border_size_lerp_time);
    data.set_double("BorderSizeLerpTarget", extras.border_size_lerp_target);
    data.set_double("BorderSafeZone", extras.border_safe_zone);
    data.set_double("BorderDamagePerBlock", extras.border_damage_per_block);
    // Exact vanilla 1.8.9 `WorldInfo.java:267-268`: written as Double, read via numeric getInteger.
    data.set_double("BorderWarningBlocks", f64::from(extras.border_warning_blocks));
    data.set_double("BorderWarningTime", f64::from(extras.border_warning_time));
    data.set_byte("Difficulty", (extras.difficulty & 0x03) as i8);
    data.set_bool("DifficultyLocked", extras.difficulty_locked);
}

/// Build a complete vanilla Minecraft 1.8.9 `level.dat` root `NbtCompound` (`Data` compound).
///
/// Matches `WorldInfo.updateTagCompound` and `GameRules` defaults in 1.8.9.
pub fn build_level_dat_nbt(level: &LevelDat) -> NbtCompound {
    let mut data = NbtCompound::new();
    populate_default_level_dat_tags(&mut data, level);

    let mut root = NbtCompound::new();
    root.set_compound("Data", data);
    root
}

/// Atomically save a vanilla 1.8.9 GZip-compressed `level.dat` file (temp + rename).
///
/// Mirrors `SaveHandler.saveWorldInfo`:
/// - If a valid `level.dat` already exists at `path`, preserves untouched vanilla tags
///   (such as `GameRules`, `Player` + `Player.EnderItems`, weather, border, `generatorName`, `Time`)
///   while updating all [`LevelDat`] fields and `LastPlayed`.
/// - Rotates existing `level.dat` -> `level.dat_old` and promotes `level.dat_new` -> `level.dat`.
pub fn save_level_dat(path: &Path, level: &LevelDat) -> Result<(), RegionError> {
    save_level_dat_with_extras_and_ender(path, level, None, None, None)
}

/// Atomically save `level.dat` with optional [`LevelDatExtras`] and optional [`PlayerSaveData`],
/// preserving any existing `Data.Player.EnderItems` on disk.
pub fn save_level_dat_with_extras(
    path: &Path,
    level: &LevelDat,
    extras: Option<&LevelDatExtras>,
    player: Option<&PlayerSaveData>,
) -> Result<(), RegionError> {
    save_level_dat_with_extras_and_ender(path, level, extras, player, None)
}

/// Return the exact vanilla 1.8.9 `WorldType.getGeneratorVersion()` for `generatorName`
/// (`WorldType.java:5-11`: `"default"` -> `1`, all others -> `0`).
pub fn generator_version_for_name(name: &str) -> i32 {
    if name.eq_ignore_ascii_case("default") {
        1
    } else {
        0
    }
}

/// Write vanilla 1.8.9 `<world_dir>/session.lock` containing the 8-byte big-endian Unix
/// millisecond timestamp and return that lock timestamp (`SaveHandler.java:41-55`).
pub fn write_session_lock(world_dir: &Path) -> Result<i64, RegionError> {
    fs::create_dir_all(world_dir)?;
    let ts = current_unix_millis();
    let lock_path = world_dir.join("session.lock");
    let mut file = File::create(&lock_path)?;
    file.write_all(&ts.to_be_bytes())?;
    file.flush()?;
    Ok(ts)
}

/// Verify `<world_dir>/session.lock` still holds `expected_ts` (`SaveHandler.java:63-78`).
pub fn check_session_lock(world_dir: &Path, expected_ts: i64) -> Result<bool, RegionError> {
    let lock_path = world_dir.join("session.lock");
    let bytes = fs::read(&lock_path)?;
    if bytes.len() < 8 {
        return Ok(false);
    }
    let stored = i64::from_be_bytes(bytes[..8].try_into().unwrap());
    Ok(stored == expected_ts)
}

/// Atomically save `level.dat` with optional [`LevelDatExtras`], optional [`PlayerSaveData`],
/// optional explicit `Data.Player.EnderItems`, and a custom `Data`-compound patch closure so all
/// tags are committed together after backing up the last valid primary
/// (`SaveHandler.java:113-168`).
pub fn save_level_dat_with_patch<F>(
    path: &Path,
    level: &LevelDat,
    extras: Option<&LevelDatExtras>,
    player: Option<&PlayerSaveData>,
    ender_items: Option<&[PlayerInventorySlot]>,
    patch_data: F,
) -> Result<(), RegionError>
where
    F: FnOnce(&mut NbtCompound),
{
    let mut document = LevelDocument::load(path)?
        .unwrap_or_else(|| LevelDocument::new(build_level_dat_nbt(level)));
    let root = &mut document.root;
    if let Some(NbtTag::Compound(data)) = root.get_mut("Data") {
        apply_level_dat_updates(data, level);
        if let Some(ex) = extras {
            apply_level_dat_extras(data, ex);
        }
        if let Some(p) = player {
            if let Some(NbtTag::Compound(existing_player)) = data.get_mut("Player") {
                apply_player_data_to_nbt(existing_player, p, None);
            } else {
                data.set_compound("Player", player_data_to_nbt(p));
            }
        }
        if let Some(items) = ender_items
            && let Some(NbtTag::Compound(player_nbt)) = data.get_mut("Player")
        {
            let ender_tags: Vec<NbtTag> = items
                .iter()
                .filter(|entry| !entry.item.is_empty())
                .map(|entry| {
                    let mut c = item_stack_to_nbt(&entry.item);
                    c.set_byte("Slot", entry.slot as i8);
                    NbtTag::Compound(c)
                })
                .collect();
            player_nbt.set_list("EnderItems", ender_tags);
        }
        patch_data(data);
    }

    document.save(path)
}

/// Atomically save `level.dat` with optional [`LevelDatExtras`], optional [`PlayerSaveData`],
/// and optional explicit `Data.Player.EnderItems` slots.
///
/// When `ender_items` is `None`, any existing `Data.Player.EnderItems` on disk is preserved
/// verbatim instead of being overwritten with an empty list.
pub fn save_level_dat_with_extras_and_ender(
    path: &Path,
    level: &LevelDat,
    extras: Option<&LevelDatExtras>,
    player: Option<&PlayerSaveData>,
    ender_items: Option<&[PlayerInventorySlot]>,
) -> Result<(), RegionError> {
    save_level_dat_with_patch(path, level, extras, player, ender_items, |_| {})
}

fn populate_default_level_dat_tags(data: &mut NbtCompound, level: &LevelDat) {
    data.set_int("version", ANVIL_LEVEL_VERSION);
    data.set_string("generatorName", "default");
    data.set_int("generatorVersion", 1);
    data.set_string("generatorOptions", "");
    data.set_bool("MapFeatures", true);
    data.set_long("Time", level.day_time.max(0));
    data.set_long("SizeOnDisk", 0);
    data.set_int("clearWeatherTime", 0);
    data.set_int("rainTime", 0);
    data.set_bool("raining", false);
    data.set_int("thunderTime", 0);
    data.set_bool("thundering", false);
    data.set_bool("hardcore", false);
    data.set_bool("allowCommands", level.game_type == 1);
    data.set_bool("initialized", true);
    data.set_byte("Difficulty", 2); // EnumDifficulty.NORMAL
    data.set_bool("DifficultyLocked", false);

    // Vanilla 1.8.9 world border defaults (`WorldInfo.java`)
    data.set_double("BorderCenterX", 0.0);
    data.set_double("BorderCenterZ", 0.0);
    data.set_double("BorderSize", 60_000_000.0);
    data.set_long("BorderSizeLerpTime", 0);
    data.set_double("BorderSizeLerpTarget", 0.0);
    data.set_double("BorderSafeZone", 5.0);
    data.set_double("BorderDamagePerBlock", 0.2);
    data.set_double("BorderWarningBlocks", 5.0);
    data.set_double("BorderWarningTime", 15.0);

    // Vanilla 1.8.9 default GameRules (`GameRules.java`)
    let mut rules = NbtCompound::new();
    for (k, v) in [
        ("commandBlockOutput", "true"),
        ("doDaylightCycle", "true"),
        ("doEntityDrops", "true"),
        ("doFireTick", "true"),
        ("doMobLoot", "true"),
        ("doMobSpawning", "true"),
        ("doTileDrops", "true"),
        ("keepInventory", "false"),
        ("logAdminCommands", "true"),
        ("mobGriefing", "true"),
        ("naturalRegeneration", "true"),
        ("randomTickSpeed", "3"),
        ("reducedDebugInfo", "false"),
        ("sendCommandFeedback", "true"),
        ("showDeathMessages", "true"),
    ] {
        rules.set_string(k, v);
    }
    data.set_compound("GameRules", rules);

    apply_level_dat_updates(data, level);
}

fn apply_level_dat_updates(data: &mut NbtCompound, level: &LevelDat) {
    data.set_int("version", ANVIL_LEVEL_VERSION);
    data.set_string("LevelName", &level.level_name);
    data.set_long("RandomSeed", level.seed);
    data.set_int("SpawnX", level.spawn_x);
    data.set_int("SpawnY", level.spawn_y);
    data.set_int("SpawnZ", level.spawn_z);
    data.set_int("GameType", level.game_type);
    data.set_long("DayTime", level.day_time);
    data.set_long("LastPlayed", current_unix_millis());
    let next_time = data
        .get_long("Time")
        .map_or(level.day_time.max(0), |prev| prev.max(level.day_time.max(0)));
    data.set_long("Time", next_time);
    if !data.contains_key("initialized") {
        data.set_bool("initialized", true);
    }
}

/// Vanilla 1.8.9 `abilities` sub-compound inside `playerdata/<uuid>.dat` (`PlayerCapabilities.java`).
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerAbilitiesSave {
    pub invulnerable: bool,
    pub flying: bool,
    pub may_fly: bool,
    pub instabuild: bool,
    pub may_build: bool,
    pub fly_speed: f32,
    pub walk_speed: f32,
}

impl Default for PlayerAbilitiesSave {
    fn default() -> Self {
        Self {
            invulnerable: false,
            flying: false,
            may_fly: false,
            instabuild: false,
            may_build: true,
            fly_speed: 0.05,
            walk_speed: 0.1,
        }
    }
}

/// A single occupied slot in a vanilla 1.8.9 `Inventory` NBT list (`InventoryPlayer.java`).
///
/// Vanilla slot numbering:
/// - `0..=8`: Hotbar
/// - `9..=35`: Main inventory
/// - `100`: Boots, `101`: Leggings, `102`: Chestplate, `103`: Helmet
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerInventorySlot {
    pub slot: u8,
    pub item: ItemStack,
}

impl PlayerInventorySlot {
    /// Construct a new occupied inventory slot entry.
    pub const fn new(slot: u8, item: ItemStack) -> Self {
        Self { slot, item }
    }
}

/// A single active potion effect entry in vanilla 1.8.9 `ActiveEffects` NBT (`PotionEffect.java:147-171`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SavedPotionEffect {
    /// Vanilla potion effect ID (`1..=23`, NBT byte `"Id"`).
    pub id: i8,
    /// Effect amplifier (`0` = level I, `1` = level II, ..., NBT byte `"Amplifier"`).
    pub amplifier: i8,
    /// Remaining effect duration in ticks (NBT int `"Duration"`).
    pub duration: i32,
    /// Whether the effect is ambient (e.g. from a Beacon, NBT byte `"Ambient"`).
    pub ambient: bool,
    /// Whether potion particles are displayed (NBT byte `"ShowParticles"`, default `true`).
    pub show_particles: bool,
}

impl Default for SavedPotionEffect {
    fn default() -> Self {
        Self {
            id: 1,
            amplifier: 0,
            duration: 0,
            ambient: false,
            show_particles: true,
        }
    }
}

/// Vanilla Minecraft 1.8.9 player save data (`playerdata/<uuid>.dat`).
///
/// Covers `Entity`, `EntityLivingBase`, `EntityPlayer`, `FoodStats`,
/// `InventoryPlayer`, and `PlayerCapabilities` NBT serialization.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSaveData {
    /// World position `[x, y, z]` (`Pos`).
    pub pos: [f64; 3],
    /// Velocity `[vx, vy, vz]` (`Motion`).
    pub motion: [f64; 3],
    /// Look angles `[yaw, pitch]` in degrees (`Rotation`).
    pub rotation: [f32; 2],
    /// Health in half-hearts (`HealF` float + `Health` short ceil).
    pub health: f32,
    /// Hunger level `0..=20` (`foodLevel`).
    pub food_level: i32,
    /// Saturation level (`foodSaturationLevel`).
    pub food_saturation: f32,
    /// Exhaustion level (`foodExhaustionLevel`).
    pub food_exhaustion: f32,
    /// Food tick timer (`foodTickTimer`).
    pub food_tick_timer: i32,
    /// Experience level (`XpLevel`).
    pub xp_level: i32,
    /// Experience bar progress `0.0..1.0` (`XpP`).
    pub xp_progress: f32,
    /// Total cumulative XP (`XpTotal`).
    pub xp_total: i32,
    /// Enchanting table XP seed (`XpSeed`).
    pub xp_seed: i32,
    /// Selected hotbar slot `0..=8` (`SelectedItemSlot`).
    pub selected_item_slot: i32,
    /// Occupied inventory and armor slots (`Inventory`).
    pub inventory: Vec<PlayerInventorySlot>,
    /// Dimension ID (`Dimension`: `0` = Overworld, `-1` = Nether, `1` = End).
    pub dimension: i32,
    /// Player game mode (`playerGameType`: `0`=Survival, `1`=Creative, `2`=Adventure, `3`=Spectator).
    pub game_type: i32,
    /// Whether player is standing on ground (`OnGround`).
    pub on_ground: bool,
    /// Accumulated fall distance (`FallDistance`).
    pub fall_distance: f32,
    /// Remaining underwater air ticks (`Air`, default `300`).
    pub air: i16,
    /// Remaining fire ticks (`Fire`, default `-20`).
    pub fire: i16,
    /// Absorption hearts (`AbsorptionAmount`).
    pub absorption_amount: f32,
    /// Score (`Score`).
    pub score: i32,
    /// Active potion effects (`ActiveEffects`, `EntityLivingBase.java:390-418`).
    pub active_effects: Vec<SavedPotionEffect>,
    /// Optional personal bed spawn `(x, y, z, forced)`.
    pub spawn: Option<(i32, i32, i32, bool)>,
    /// Player capabilities (`abilities`).
    pub abilities: PlayerAbilitiesSave,
}

impl Default for PlayerSaveData {
    fn default() -> Self {
        Self {
            pos: [0.0, 64.0, 0.0],
            motion: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0],
            health: 20.0,
            food_level: 20,
            food_saturation: 5.0,
            food_exhaustion: 0.0,
            food_tick_timer: 0,
            xp_level: 0,
            xp_progress: 0.0,
            xp_total: 0,
            xp_seed: 0,
            selected_item_slot: 0,
            inventory: Vec::new(),
            dimension: 0,
            game_type: 0,
            on_ground: true,
            fall_distance: 0.0,
            air: 300,
            fire: -20,
            absorption_amount: 0.0,
            score: 0,
            active_effects: Vec::new(),
            spawn: None,
            abilities: PlayerAbilitiesSave::default(),
        }
    }
}

/// Convert [`PlayerSaveData`] into a vanilla 1.8.9 player root `NbtCompound`.
pub fn player_data_to_nbt(player: &PlayerSaveData) -> NbtCompound {
    let mut root = NbtCompound::new();
    apply_player_data_to_nbt(&mut root, player, None);
    root
}

/// Parse vanilla 1.8.9 `EnderItems` slots from a player root `NbtCompound` (`EntityPlayer.java:699-702`).
pub fn parse_ender_items(player_root: &NbtCompound) -> Vec<PlayerInventorySlot> {
    let Some(ender_list) = player_root.get_list("EnderItems") else {
        return Vec::new();
    };
    let mut slots = Vec::with_capacity(ender_list.len());
    for tag in ender_list {
        let NbtTag::Compound(slot_nbt) = tag else {
            continue;
        };
        let Some(slot_byte) = slot_nbt.get_byte("Slot") else {
            continue;
        };
        if let Some(item) = item_stack_from_nbt(slot_nbt) {
            slots.push(PlayerInventorySlot {
                slot: slot_byte as u8,
                item,
            });
        }
    }
    slots
}

/// Parse a vanilla 1.8.9 player root `NbtCompound` into [`PlayerSaveData`].
pub fn parse_player_data(root: &NbtCompound) -> Result<PlayerSaveData, RegionError> {
    let mut out = PlayerSaveData::default();

    let pos_list = root
        .get_list("Pos")
        .ok_or(RegionError::MissingTag("Pos"))?;
    if pos_list.len() != 3 {
        return Err(RegionError::InvalidArrayLength {
            tag: "Pos",
            expected: 3,
            actual: pos_list.len(),
        });
    }
    out.pos = [
        tag_as_f64(&pos_list[0], "Pos")?,
        tag_as_f64(&pos_list[1], "Pos")?,
        tag_as_f64(&pos_list[2], "Pos")?,
    ];

    if let Some(motion_list) = root.get_list("Motion") {
        if motion_list.len() != 3 {
            return Err(RegionError::InvalidArrayLength {
                tag: "Motion",
                expected: 3,
                actual: motion_list.len(),
            });
        }
        out.motion = [
            tag_as_f64(&motion_list[0], "Motion")?,
            tag_as_f64(&motion_list[1], "Motion")?,
            tag_as_f64(&motion_list[2], "Motion")?,
        ];
    }

    if let Some(rot_list) = root.get_list("Rotation") {
        if rot_list.len() != 2 {
            return Err(RegionError::InvalidArrayLength {
                tag: "Rotation",
                expected: 2,
                actual: rot_list.len(),
            });
        }
        out.rotation = [
            tag_as_f32(&rot_list[0], "Rotation")?,
            tag_as_f32(&rot_list[1], "Rotation")?,
        ];
    }

    // Matches EntityLivingBase.readEntityFromNBT: prefer HealF, else Health (Float or Short), else 20.0.
    out.health = if let Some(tag) = root.get("HealF") {
        tag_as_f32_lossy(tag).unwrap_or(20.0)
    } else if let Some(tag) = root.get("Health") {
        tag_as_f32_lossy(tag).unwrap_or(20.0)
    } else {
        20.0
    };

    if let Some(food) = root.get("foodLevel").and_then(NbtTag::as_i32_lossy) {
        out.food_level = food;
        out.food_tick_timer = root
            .get("foodTickTimer")
            .and_then(NbtTag::as_i32_lossy)
            .unwrap_or(0);
        out.food_saturation = root
            .get("foodSaturationLevel")
            .and_then(tag_as_f32_lossy)
            .unwrap_or(5.0);
        out.food_exhaustion = root
            .get("foodExhaustionLevel")
            .and_then(tag_as_f32_lossy)
            .unwrap_or(0.0);
    }

    out.xp_level = root.get_int("XpLevel").unwrap_or(0);
    out.xp_progress = root.get_float("XpP").unwrap_or(0.0);
    out.xp_total = root.get_int("XpTotal").unwrap_or(0);
    out.xp_seed = root.get_int("XpSeed").unwrap_or(0);
    out.selected_item_slot = root.get_int("SelectedItemSlot").unwrap_or(0);
    out.dimension = root.get_int("Dimension").unwrap_or(0);
    out.game_type = root.get_int("playerGameType").unwrap_or(0);
    out.on_ground = root.get_bool("OnGround").unwrap_or(true);
    out.fall_distance = root
        .get("FallDistance")
        .and_then(tag_as_f32_lossy)
        .unwrap_or(0.0);
    out.air = root
        .get("Air")
        .and_then(NbtTag::as_i16_lossy)
        .unwrap_or(300);
    out.fire = root
        .get("Fire")
        .and_then(NbtTag::as_i16_lossy)
        .unwrap_or(-20);
    out.absorption_amount = root
        .get("AbsorptionAmount")
        .and_then(tag_as_f32_lossy)
        .unwrap_or(0.0);
    out.score = root
        .get("Score")
        .and_then(NbtTag::as_i32_lossy)
        .unwrap_or(0);

    // Matches `EntityLivingBase.readEntityFromNBT` + `PotionEffect.readCustomPotionEffectFromNBT`:
    // `ShowParticles` defaults to `true` when absent (`PotionEffect.java:162-165`).
    if let Some(effects_list) = root.get_list("ActiveEffects") {
        let mut effects = Vec::with_capacity(effects_list.len());
        for tag in effects_list {
            let NbtTag::Compound(eff_nbt) = tag else {
                continue;
            };
            let Some(id) = eff_nbt
                .get("Id")
                .and_then(NbtTag::as_i32_lossy)
                .and_then(|v| i8::try_from(v).ok())
            else {
                continue;
            };
            if id <= 0 {
                continue;
            }
            let amplifier = eff_nbt
                .get("Amplifier")
                .and_then(NbtTag::as_i32_lossy)
                .and_then(|v| i8::try_from(v).ok())
                .unwrap_or(0);
            let duration = eff_nbt
                .get("Duration")
                .and_then(NbtTag::as_i32_lossy)
                .unwrap_or(0);
            let ambient = eff_nbt
                .get("Ambient")
                .and_then(tag_as_bool_lossy)
                .unwrap_or(false);
            let show_particles = eff_nbt
                .get("ShowParticles")
                .and_then(tag_as_bool_lossy)
                .unwrap_or(true);
            effects.push(SavedPotionEffect {
                id,
                amplifier,
                duration,
                ambient,
                show_particles,
            });
        }
        out.active_effects = effects;
    }

    if let (Some(sx), Some(sy), Some(sz)) = (
        root.get("SpawnX").and_then(NbtTag::as_i32_lossy),
        root.get("SpawnY").and_then(NbtTag::as_i32_lossy),
        root.get("SpawnZ").and_then(NbtTag::as_i32_lossy),
    ) {
        let forced = root.get_bool("SpawnForced").unwrap_or(false);
        out.spawn = Some((sx, sy, sz, forced));
    }

    if let Some(ab) = root.get_compound("abilities") {
        out.abilities.invulnerable = ab.get_bool("invulnerable").unwrap_or(false);
        out.abilities.flying = ab.get_bool("flying").unwrap_or(false);
        out.abilities.may_fly = ab.get_bool("mayfly").unwrap_or(false);
        out.abilities.instabuild = ab.get_bool("instabuild").unwrap_or(false);
        if let Some(may_build) = ab.get_bool("mayBuild") {
            out.abilities.may_build = may_build;
        }
        if let Some(fs) = ab.get("flySpeed").and_then(tag_as_f32_lossy) {
            out.abilities.fly_speed = fs;
        }
        if let Some(ws) = ab.get("walkSpeed").and_then(tag_as_f32_lossy) {
            out.abilities.walk_speed = ws;
        }
    }

    if let Some(inv_list) = root.get_list("Inventory") {
        let mut slots = Vec::with_capacity(inv_list.len());
        for tag in inv_list {
            let NbtTag::Compound(slot_nbt) = tag else {
                return Err(RegionError::InvalidTagType {
                    tag: "Inventory[]",
                    expected: "Compound",
                });
            };
            let slot_byte = slot_nbt
                .get_byte("Slot")
                .ok_or(RegionError::MissingTag("Slot"))? as u8;
            if let Some(item) = item_stack_from_nbt(slot_nbt) {
                slots.push(PlayerInventorySlot {
                    slot: slot_byte,
                    item,
                });
            }
        }
        out.inventory = slots;
    }

    Ok(out)
}

/// Atomically save a player's state to `<world_dir>/playerdata/<uuid>.dat` (GZip NBT, temp + rename).
///
/// Mirrors `SaveHandler.writePlayerData`. Preserves untouched vanilla tags (e.g. `EnderItems`,
/// `Attributes`) if `<uuid>.dat` already exists.
pub fn save_player_dat(
    world_dir: &Path,
    uuid: &str,
    player: &PlayerSaveData,
) -> Result<(), RegionError> {
    let player_dir = world_dir.join("playerdata");
    fs::create_dir_all(&player_dir)?;
    let path = player_dir.join(format!("{uuid}.dat"));
    let parsed_uuid = parse_uuid_pair(uuid);

    let mut root = if path.is_file() {
        File::open(&path)
            .ok()
            .and_then(|f| read_gzip_nbt(BufReader::new(f)).ok())
            .unwrap_or_default()
    } else {
        NbtCompound::new()
    };

    apply_player_data_to_nbt(&mut root, player, parsed_uuid);

    let mut gz_bytes = Vec::new();
    write_gzip_nbt(&mut gz_bytes, &root).map_err(RegionError::Nbt)?;
    atomic_write_bytes(&path, &gz_bytes)?;
    Ok(())
}

/// Load a player's state from `<world_dir>/playerdata/<uuid>.dat`.
///
/// Returns `Ok(None)` if the player file does not exist yet (matching `SaveHandler.readPlayerData`).
pub fn load_player_dat(
    world_dir: &Path,
    uuid: &str,
) -> Result<Option<PlayerSaveData>, RegionError> {
    let path = world_dir.join("playerdata").join(format!("{uuid}.dat"));
    if !path.is_file() {
        return Ok(None);
    }
    load_player_dat_from_path(&path).map(Some)
}

/// Read and parse a player's GZip NBT `.dat` file from an explicit path.
pub fn load_player_dat_from_path(path: &Path) -> Result<PlayerSaveData, RegionError> {
    let file = File::open(path)?;
    let root = read_gzip_nbt(BufReader::new(file)).map_err(RegionError::Nbt)?;
    parse_player_data(&root)
}

fn apply_player_data_to_nbt(
    root: &mut NbtCompound,
    player: &PlayerSaveData,
    uuid_pair: Option<(i64, i64)>,
) {
    // Entity base tags (`Entity.java`)
    root.set_list(
        "Pos",
        vec![
            NbtTag::Double(player.pos[0]),
            NbtTag::Double(player.pos[1]),
            NbtTag::Double(player.pos[2]),
        ],
    );
    root.set_list(
        "Motion",
        vec![
            NbtTag::Double(player.motion[0]),
            NbtTag::Double(player.motion[1]),
            NbtTag::Double(player.motion[2]),
        ],
    );
    root.set_list(
        "Rotation",
        vec![
            NbtTag::Float(player.rotation[0]),
            NbtTag::Float(player.rotation[1]),
        ],
    );
    root.set_float("FallDistance", player.fall_distance);
    root.set_short("Fire", player.fire);
    root.set_short("Air", player.air);
    root.set_bool("OnGround", player.on_ground);
    root.set_int("Dimension", player.dimension);
    root.set_bool("Invulnerable", player.abilities.invulnerable);
    if !root.contains_key("PortalCooldown") {
        root.set_int("PortalCooldown", 0);
    }
    if let Some((most, least)) = uuid_pair {
        root.set_long("UUIDMost", most);
        root.set_long("UUIDLeast", least);
    }

    // EntityLivingBase tags (`EntityLivingBase.java`)
    root.set_float("HealF", player.health);
    root.set_short("Health", player.health.ceil() as i16);
    if !root.contains_key("HurtTime") {
        root.set_short("HurtTime", 0);
    }
    if !root.contains_key("HurtByTimestamp") {
        root.set_int("HurtByTimestamp", 0);
    }
    if !root.contains_key("DeathTime") {
        root.set_short("DeathTime", 0);
    }
    root.set_float("AbsorptionAmount", player.absorption_amount);
    // ActiveEffects (`EntityLivingBase.java:390-398` + `PotionEffect.java:147-154`)
    if !player.active_effects.is_empty() {
        let effect_tags: Vec<NbtTag> = player
            .active_effects
            .iter()
            .map(|eff| {
                let mut c = NbtCompound::new();
                c.set_byte("Id", eff.id);
                c.set_byte("Amplifier", eff.amplifier);
                c.set_int("Duration", eff.duration);
                c.set_bool("Ambient", eff.ambient);
                c.set_bool("ShowParticles", eff.show_particles);
                NbtTag::Compound(c)
            })
            .collect();
        root.set_list("ActiveEffects", effect_tags);
    } else {
        root.remove("ActiveEffects");
    }

    // EntityPlayer tags (`EntityPlayer.java`)
    let mut inv_tags = Vec::new();
    let mut selected_item_nbt: Option<NbtCompound> = None;

    for entry in &player.inventory {
        if entry.item.is_empty() {
            continue;
        }
        let mut item_nbt = item_stack_to_nbt(&entry.item);
        if (entry.slot as i32) == player.selected_item_slot
            && (0..9).contains(&player.selected_item_slot)
        {
            selected_item_nbt = Some(item_nbt.clone());
        }
        item_nbt.set_byte("Slot", entry.slot as i8);
        inv_tags.push(NbtTag::Compound(item_nbt));
    }

    root.set_list("Inventory", inv_tags);
    root.set_int("SelectedItemSlot", player.selected_item_slot);
    if let Some(sel) = selected_item_nbt {
        root.set_compound("SelectedItem", sel);
    } else {
        root.remove("SelectedItem");
    }

    if !root.contains_key("Sleeping") {
        root.set_bool("Sleeping", false);
    }
    if !root.contains_key("SleepTimer") {
        root.set_short("SleepTimer", 0);
    }
    root.set_float("XpP", player.xp_progress);
    root.set_int("XpLevel", player.xp_level);
    root.set_int("XpTotal", player.xp_total);
    root.set_int("XpSeed", player.xp_seed);
    root.set_int("Score", player.score);
    root.set_int("playerGameType", player.game_type);

    match player.spawn {
        Some((sx, sy, sz, forced)) => {
            root.set_int("SpawnX", sx);
            root.set_int("SpawnY", sy);
            root.set_int("SpawnZ", sz);
            root.set_bool("SpawnForced", forced);
        }
        None => {
            root.remove("SpawnX");
            root.remove("SpawnY");
            root.remove("SpawnZ");
            root.remove("SpawnForced");
        }
    }

    // FoodStats (`FoodStats.java`)
    root.set_int("foodLevel", player.food_level);
    root.set_int("foodTickTimer", player.food_tick_timer);
    root.set_float("foodSaturationLevel", player.food_saturation);
    root.set_float("foodExhaustionLevel", player.food_exhaustion);

    // PlayerCapabilities (`PlayerCapabilities.java`)
    let mut abilities = NbtCompound::new();
    abilities.set_bool("invulnerable", player.abilities.invulnerable);
    abilities.set_bool("flying", player.abilities.flying);
    abilities.set_bool("mayfly", player.abilities.may_fly);
    abilities.set_bool("instabuild", player.abilities.instabuild);
    abilities.set_bool("mayBuild", player.abilities.may_build);
    abilities.set_float("flySpeed", player.abilities.fly_speed);
    abilities.set_float("walkSpeed", player.abilities.walk_speed);
    root.set_compound("abilities", abilities);

    if !root.contains_key("EnderItems") {
        root.set_list("EnderItems", Vec::new());
    }
}

/// Serialize a vanilla 1.8.9 [`ItemStack`] into an inventory slot NBT compound (`ItemStack.writeToNBT`).
///
/// Writes `"id"` as `"minecraft:<name>"` when registered in the 1.8.9 item registry
/// (matching vanilla 1.8.9), `"Count"` as `Byte`, `"Damage"` as `Short`, and optional `"tag"`.
pub fn item_stack_to_nbt(stack: &ItemStack) -> NbtCompound {
    let mut nbt = NbtCompound::new();
    let name = item_name(stack.item_id);
    if name != "unknown" {
        nbt.set_string("id", format!("minecraft:{name}"));
    } else {
        nbt.set_short("id", stack.item_id);
    }
    nbt.set_byte("Count", stack.count as i8);
    nbt.set_short("Damage", stack.damage);
    if let Some(tag) = &stack.nbt {
        nbt.set_compound("tag", tag.clone());
    }
    nbt
}

/// Deserialize a vanilla 1.8.9 inventory slot NBT compound into an [`ItemStack`] (`ItemStack.readFromNBT`).
///
/// Supports both 1.8.9 string resource IDs (`"minecraft:diamond_sword"`, `"diamond_sword"`,
/// numeric string `"276"`) and legacy pre-1.8 numeric `Short` IDs.
pub fn item_stack_from_nbt(nbt: &NbtCompound) -> Option<ItemStack> {
    let item_id = match nbt.get("id")? {
        NbtTag::String(s) => resolve_item_name_or_id(s)?,
        numeric => numeric.as_i16_lossy()?,
    };
    if item_id < 0 {
        return None;
    }

    let raw_count = nbt.get_byte("Count").unwrap_or(0);
    if raw_count <= 0 {
        return None;
    }
    let count = raw_count as u8;
    let damage = nbt
        .get("Damage")
        .and_then(NbtTag::as_i16_lossy)
        .unwrap_or(0)
        .max(0);
    let tag = nbt.get_compound("tag").cloned();

    Some(ItemStack {
        item_id,
        count,
        damage,
        nbt: tag,
    })
}

/// Resolve a vanilla 1.8.9 item resource name (e.g. `"minecraft:diamond_sword"` or `"stone"`)
/// or numeric string (`"276"`) into its numeric 1.8.9 item ID.
///
/// Searches item IDs (`256..=431`, `2256..=2267`) before block IDs (`0..=197`) so shared names
/// like `"wheat"`, `"wooden_door"`, `"bed"`, and `"skull"` resolve to the obtainable item ID,
/// matching `Item.itemRegistry`.
fn resolve_item_name_or_id(raw: &str) -> Option<i16> {
    if let Ok(numeric) = raw.parse::<i16>() {
        return Some(numeric);
    }
    let stripped = raw.strip_prefix("minecraft:").unwrap_or(raw);
    for id in 256..=431i16 {
        if item_name(id) == stripped {
            return Some(id);
        }
    }
    for id in 2256..=2267i16 {
        if item_name(id) == stripped {
            return Some(id);
        }
    }
    for id in 0..=197i16 {
        if item_name(id) == stripped {
            return Some(id);
        }
    }
    None
}

// ============================================================================
// Internal Helpers
// ============================================================================

fn current_unix_seconds() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().min(u32::MAX as u64) as u32)
        .unwrap_or(0)
}

fn current_unix_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

fn parse_uuid_pair(uuid: &str) -> Option<(i64, i64)> {
    let hex: String = uuid.chars().filter(|&c| c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    let most = u64::from_str_radix(&hex[0..16], 16).ok()? as i64;
    let least = u64::from_str_radix(&hex[16..32], 16).ok()? as i64;
    Some((most, least))
}

fn tag_as_f64(tag: &NbtTag, name: &'static str) -> Result<f64, RegionError> {
    match *tag {
        NbtTag::Double(v) => Ok(v),
        NbtTag::Float(v) => Ok(v as f64),
        NbtTag::Int(v) => Ok(v as f64),
        NbtTag::Long(v) => Ok(v as f64),
        _ => Err(RegionError::InvalidTagType {
            tag: name,
            expected: "Double",
        }),
    }
}

fn tag_as_f32(tag: &NbtTag, name: &'static str) -> Result<f32, RegionError> {
    match *tag {
        NbtTag::Float(v) => Ok(v),
        NbtTag::Double(v) => Ok(v as f32),
        NbtTag::Int(v) => Ok(v as f32),
        _ => Err(RegionError::InvalidTagType {
            tag: name,
            expected: "Float",
        }),
    }
}

fn tag_as_f32_lossy(tag: &NbtTag) -> Option<f32> {
    match *tag {
        NbtTag::Byte(v) => Some(v as f32),
        NbtTag::Short(v) => Some(v as f32),
        NbtTag::Int(v) => Some(v as f32),
        NbtTag::Long(v) => Some(v as f32),
        NbtTag::Float(v) => Some(v),
        NbtTag::Double(v) => Some(v as f32),
        _ => None,
    }
}

fn tag_as_f64_lossy(tag: &NbtTag) -> Option<f64> {
    match *tag {
        NbtTag::Byte(v) => Some(v as f64),
        NbtTag::Short(v) => Some(v as f64),
        NbtTag::Int(v) => Some(v as f64),
        NbtTag::Long(v) => Some(v as f64),
        NbtTag::Float(v) => Some(v as f64),
        NbtTag::Double(v) => Some(v),
        _ => None,
    }
}

fn tag_as_i64_lossy(tag: &NbtTag) -> Option<i64> {
    tag.as_i64_lossy()
}

fn tag_as_bool_lossy(tag: &NbtTag) -> Option<bool> {
    match *tag {
        NbtTag::Byte(v) => Some(v != 0),
        NbtTag::Short(v) => Some(v != 0),
        NbtTag::Int(v) => Some(v != 0),
        NbtTag::Long(v) => Some(v != 0),
        _ => None,
    }
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use valkyria_nbt::Enchantment;
    use valkyria_world::{ChunkSection, blocks};

    use super::*;
    use crate::anvil::{decode_anvil_chunk, load_world_around_spawn, read_level_dat};

    fn unique_temp_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "valkyria_anvil_writer_{label}_{}_{}",
            std::process::id(),
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn test_metadata() -> LevelDat {
        LevelDat {
            level_name: "Backup".into(), seed: 777, spawn_x: 0, spawn_y: 64,
            spawn_z: 0, game_type: 0, day_time: 42,
        }
    }

    #[test]
    fn metadata_backup_failure_does_not_remove_primary() {
        let dir = unique_temp_dir("blocked_backup");
        let path = dir.join("level.dat");
        let mut level = test_metadata();
        save_level_dat(&path, &level).unwrap();
        let before = fs::read(&path).unwrap();
        fs::create_dir(dir.join("level.dat_old")).unwrap();
        level.level_name = "Changed".into();
        assert!(save_level_dat(&path, &level).is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn metadata_recovery_preserves_unknown_tags_and_the_last_good_copy() {
        let dir = unique_temp_dir("recover_metadata");
        let path = dir.join("level.dat");
        let backup = dir.join("level.dat_old");
        let mut level = test_metadata();
        save_level_dat_with_patch(&path, &level, None, None, None, |data| {
            data.set_string("CustomTag", "keep");
        }).unwrap();
        let valid = fs::read(&path).unwrap();
        save_level_dat(&path, &level).unwrap();
        fs::write(&path, b"truncated").unwrap();
        level.day_time = 1234;
        save_level_dat(&path, &level).unwrap();
        assert_eq!(fs::read(&backup).unwrap(), valid);
        assert_eq!(read_level_dat(&path).unwrap(), level);
        let root = crate::read_level_dat_nbt_from_world_dir(&dir).unwrap();
        assert_eq!(root.get_compound("Data").unwrap().get_string("CustomTag"), Some("keep"));
        fs::write(&path, b"broken").unwrap();
        fs::write(&backup, b"broken backup").unwrap();
        assert!(save_level_dat(&path, &level).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"broken");
        assert_eq!(fs::read(&backup).unwrap(), b"broken backup");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn write_chunk_to_anvil_nbt_exact_tags_and_roundtrip_with_add_nibble() {
        let pos = ChunkPos::new(-5, 11);
        let mut col = ChunkColumn::new(pos);

        // Section 0: bedrock + stone + metadata block (red wool id=35, meta=14)
        col.set_block(0, 0, 0, blocks::BEDROCK);
        col.set_block(2, 4, 6, (1 << 4) | 3); // diorite (stone meta=3)
        col.set_block(15, 15, 15, (35 << 4) | 14); // red wool

        // Section 4 (y=64..80): high block ID (>255) requiring `Add` nibble + glass (transparent)
        let high_state: u16 = (0x3A5 << 4) | 0x0B; // block_id=933 (add=3, low=0xA5), meta=11
        col.set_block(3, 68, 7, high_state);
        col.set_block(2, 70, 6, blocks::GLASS); // opacity 0 -> does NOT raise heightmap above diorite!

        // Set custom block & sky light values across even and odd x indices
        {
            let sec4 = col.sections[4].as_mut().unwrap();
            sec4.set_block_light(2, 4, 6, 13);
            sec4.set_block_light(3, 4, 7, 7);
            sec4.set_sky_light(2, 4, 6, 12);
            sec4.set_sky_light(3, 4, 7, 4);
        }

        // Custom biomes including high-bit biome ID (129 = Sunflower Plains)
        col.biomes[(6 << 4) | 2] = 2; // Desert
        col.biomes[(15 << 4) | 15] = 129;

        let root = write_chunk_to_anvil_nbt(pos, &col);
        let level = root.get_compound("Level").expect("Level compound");

        // Verify all required 1.8.9 Level tags & types
        assert_eq!(level.get_byte("V"), Some(1));
        assert_eq!(level.get_int("xPos"), Some(-5));
        assert_eq!(level.get_int("zPos"), Some(11));
        assert_eq!(level.get_long("LastUpdate"), Some(0));
        assert_eq!(level.get_bool("TerrainPopulated"), Some(true));
        assert_eq!(level.get_bool("LightPopulated"), Some(true));
        assert_eq!(level.get_long("InhabitedTime"), Some(0));
        assert_eq!(level.get_byte_array("Biomes").map(<[i8]>::len), Some(256));
        assert_eq!(level.get_list("Entities").map(<[NbtTag]>::len), Some(0));
        assert_eq!(level.get_list("TileEntities").map(<[NbtTag]>::len), Some(0));

        // Verify HeightMap (z << 4 | x):
        // (0,0): bedrock at y=0 -> height = 1
        // (2,6): diorite at y=4, glass at y=70 (opacity 0) -> height = 5
        // (15,15): wool at y=15 -> height = 16
        // (1,1): all air -> height = 0
        let hm = level.get_int_array("HeightMap").expect("HeightMap");
        assert_eq!(hm.len(), 256);
        assert_eq!(hm[0], 1);
        assert_eq!(hm[(6 << 4) | 2], 5);
        assert_eq!(hm[(15 << 4) | 15], 16);
        assert_eq!(hm[(1 << 4) | 1], 0);

        // Verify Add nibble is omitted on section 0 (all IDs <= 255) and present on section 4
        let sections = level.get_list("Sections").expect("Sections");
        assert_eq!(sections.len(), 2);
        let NbtTag::Compound(sec0_nbt) = &sections[0] else {
            panic!("expected compound");
        };
        let NbtTag::Compound(sec4_nbt) = &sections[1] else {
            panic!("expected compound");
        };
        assert_eq!(sec0_nbt.get_byte("Y"), Some(0));
        assert!(sec0_nbt.get_byte_array("Add").is_none());
        assert_eq!(sec0_nbt.get_byte_array("Blocks").map(<[i8]>::len), Some(4096));
        assert_eq!(sec0_nbt.get_byte_array("Data").map(<[i8]>::len), Some(2048));
        assert_eq!(sec0_nbt.get_byte_array("BlockLight").map(<[i8]>::len), Some(2048));
        assert_eq!(sec0_nbt.get_byte_array("SkyLight").map(<[i8]>::len), Some(2048));

        assert_eq!(sec4_nbt.get_byte("Y"), Some(4));
        assert_eq!(sec4_nbt.get_byte_array("Add").map(<[i8]>::len), Some(2048));

        // Round-trip through valkyria-region's existing decoder!
        let decoded = decode_anvil_chunk(&root).expect("decode_anvil_chunk");
        assert_eq!(decoded.pos, pos);
        assert!(decoded.has_sky);
        assert_eq!(decoded.get_block(0, 0, 0), blocks::BEDROCK);
        assert_eq!(decoded.get_block(2, 4, 6), (1 << 4) | 3);
        assert_eq!(decoded.get_block(15, 15, 15), (35 << 4) | 14);
        assert_eq!(decoded.get_block(3, 68, 7), high_state);
        assert_eq!(decoded.get_block(2, 70, 6), blocks::GLASS);
        assert_eq!(decoded.get_block_light(2, 68, 6), 13);
        assert_eq!(decoded.get_block_light(3, 68, 7), 7);
        assert_eq!(decoded.get_sky_light(2, 68, 6), 12);
        assert_eq!(decoded.get_sky_light(3, 68, 7), 4);
        assert_eq!(decoded.biomes, col.biomes);
    }

    #[test]
    fn update_chunk_nbt_blocks_preserves_entities_and_tile_entities() {
        let pos = ChunkPos::new(2, -3);
        let mut original = ChunkColumn::new(pos);
        original.set_block(4, 64, 4, blocks::STONE);

        let mut entity = NbtCompound::new();
        entity.set_string("id", "Pig");
        let mut chest = NbtCompound::new();
        chest.set_string("id", "Chest");
        chest.set_int("x", 36);
        chest.set_int("y", 65);
        chest.set_int("z", -44);

        let opts = ChunkSaveOptions {
            last_update: 100,
            inhabited_time: 9999,
            terrain_populated: true,
            light_populated: true,
            entities: vec![entity.clone()],
            tile_entities: vec![chest.clone()],
            tile_ticks: None,
        };
        let orig_nbt = write_chunk_to_anvil_nbt_with_options(pos, &original, &opts);

        // Modify block and update NBT
        original.set_block(4, 64, 4, blocks::GLOWSTONE);
        let updated = update_chunk_nbt_blocks_with_inhabited_time(&orig_nbt, pos, &original, 250, None);
        let level = updated.get_compound("Level").unwrap();
        assert_eq!(level.get_long("LastUpdate"), Some(250));
        assert_eq!(level.get_long("InhabitedTime"), Some(9999));
        assert_eq!(
            level.get_list("Entities"),
            Some([NbtTag::Compound(entity)].as_slice())
        );
        assert_eq!(
            level.get_list("TileEntities"),
            Some([NbtTag::Compound(chest)].as_slice())
        );

        let decoded = decode_anvil_chunk(&updated).unwrap();
        assert_eq!(decoded.get_block(4, 64, 4), blocks::GLOWSTONE);
    }

    #[test]
    fn region_writer_sector_allocation_reuse_shrink_grow_and_mca_roundtrip() {
        let mut writer = RegionWriter::new_empty();
        assert_eq!(writer.as_bytes().len(), HEADER_BYTES);
        assert_eq!(writer.sector_count(), 2);

        // Write chunk A at (3, 5) — fits in 1 sector (sector 2)
        let mut col_a = ChunkColumn::new(ChunkPos::new(3, 5));
        col_a.set_block(1, 64, 2, blocks::GRASS);
        col_a.set_block(1, 63, 2, blocks::DIRT);
        let nbt_a = write_chunk_to_anvil_nbt(ChunkPos::new(3, 5), &col_a);
        writer
            .write_chunk_nbt_with_timestamp(3, 5, &nbt_a, 1_700_000_001)
            .unwrap();
        assert_eq!(writer.chunk_sector_allocation(3, 5), Some((2, 1)));
        assert_eq!(writer.sector_count(), 3);
        assert_eq!(writer.as_bytes().len(), 3 * SECTOR_BYTES);

        // Write chunk B at (4, 5) — allocates sector 3
        let mut col_b = ChunkColumn::new(ChunkPos::new(4, 5));
        col_b.set_block(8, 10, 8, blocks::COBBLESTONE);
        let nbt_b = write_chunk_to_anvil_nbt(ChunkPos::new(4, 5), &col_b);
        writer
            .write_chunk_nbt_with_timestamp(4, 5, &nbt_b, 1_700_000_002)
            .unwrap();
        assert_eq!(writer.chunk_sector_allocation(4, 5), Some((3, 1)));
        assert_eq!(writer.sector_count(), 4);

        // Update chunk A with slightly modified blocks (still fits in 1 sector -> MUST reuse sector 2 in-place!)
        col_a.set_block(1, 65, 2, blocks::OAK_PLANKS);
        let nbt_a2 = write_chunk_to_anvil_nbt(ChunkPos::new(3, 5), &col_a);
        writer
            .write_chunk_nbt_with_timestamp(3, 5, &nbt_a2, 1_700_000_010)
            .unwrap();
        assert_eq!(writer.chunk_sector_allocation(3, 5), Some((2, 1)));
        assert_eq!(writer.sector_count(), 4);
        assert_eq!(writer.chunk_timestamp(3, 5), Some(1_700_000_010));

        // Grow chunk A with high-entropy blocks so its compressed NBT exceeds 1 sector (> 4091 bytes)
        // -> Must free sector 2 and append cleanly at sector 4+ without disturbing chunk B at sector 3!
        let mut col_big = ChunkColumn::new(ChunkPos::new(3, 5));
        let mut rng: u32 = 0x1234_5678;
        for sec_y in 0..8 {
            let mut sec = ChunkSection::new_empty();
            for idx in 0..SECTION_VOLUME {
                rng = rng.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let block_id = ((rng >> 16) % 190) as u16;
                let meta = ((rng >> 8) & 0x0F) as u16;
                sec.states[idx] = (block_id << 4) | meta;
            }
            sec.recount_non_air();
            col_big.sections[sec_y] = Some(sec);
        }
        let nbt_big = write_chunk_to_anvil_nbt(ChunkPos::new(3, 5), &col_big);
        writer
            .write_chunk_nbt_with_timestamp(3, 5, &nbt_big, 1_700_000_020)
            .unwrap();
        let (big_off, big_cnt) = writer.chunk_sector_allocation(3, 5).unwrap();
        assert!(big_cnt >= 2, "expected multi-sector chunk, got {big_cnt}");
        assert_eq!(big_off, 4, "expected clean append after chunk B at sector 3");
        assert_eq!(writer.chunk_sector_allocation(4, 5), Some((3, 1)));

        // Write chunk C at (0, 0) (1 sector) -> MUST reclaim freed hole at sector 2!
        let mut col_c = ChunkColumn::new(ChunkPos::new(0, 0));
        col_c.set_block(0, 60, 0, blocks::GLOWSTONE);
        let nbt_c = write_chunk_to_anvil_nbt(ChunkPos::new(0, 0), &col_c);
        writer
            .write_chunk_nbt_with_timestamp(0, 0, &nbt_c, 1_700_000_030)
            .unwrap();
        assert_eq!(writer.chunk_sector_allocation(0, 0), Some((2, 1)));

        // Now shrink chunk A back down to 1 sector -> MUST reuse its start sector (4) in-place
        // and release trailing sectors!
        writer
            .write_chunk_nbt_with_timestamp(3, 5, &nbt_a2, 1_700_000_040)
            .unwrap();
        assert_eq!(writer.chunk_sector_allocation(3, 5), Some((4, 1)));

        // Save to disk, reopen with valkyria-region's read-only RegionFile, and verify every chunk!
        let dir = unique_temp_dir("mca_rt");
        let mca_path = dir.join("r.0.0.mca");
        writer.save_to(&mca_path).unwrap();

        let bytes = fs::read(&mca_path).unwrap();
        assert_eq!(bytes.len() % SECTOR_BYTES, 0);

        // Verify raw header big-endian location & timestamp bytes directly
        let slot_a = 3 + 5 * 32;
        let raw_loc_a = u32::from_be_bytes(bytes[slot_a * 4..slot_a * 4 + 4].try_into().unwrap());
        assert_eq!(raw_loc_a, (4u32 << 8) | 1);
        let raw_ts_a = u32::from_be_bytes(
            bytes[SECTOR_BYTES + slot_a * 4..SECTOR_BYTES + slot_a * 4 + 4]
                .try_into()
                .unwrap(),
        );
        assert_eq!(raw_ts_a, 1_700_000_040);
        // Verify compression byte == 2 (Zlib)
        assert_eq!(bytes[4 * SECTOR_BYTES + 4], COMPRESSION_ZLIB);

        let reader = RegionFile::open(&mca_path).unwrap();
        assert_eq!(reader.chunk_count(), 3);
        assert_eq!(reader.chunk_timestamp(3, 5), Some(1_700_000_040));
        assert_eq!(reader.chunk_timestamp(4, 5), Some(1_700_000_002));
        assert_eq!(reader.chunk_timestamp(0, 0), Some(1_700_000_030));

        let dec_a = decode_anvil_chunk(&reader.read_chunk_nbt(3, 5).unwrap().unwrap()).unwrap();
        assert_eq!(dec_a.get_block(1, 64, 2), blocks::GRASS);
        assert_eq!(dec_a.get_block(1, 65, 2), blocks::OAK_PLANKS);

        let dec_b = decode_anvil_chunk(&reader.read_chunk_nbt(4, 5).unwrap().unwrap()).unwrap();
        assert_eq!(dec_b.get_block(8, 10, 8), blocks::COBBLESTONE);

        let dec_c = decode_anvil_chunk(&reader.read_chunk_nbt(0, 0).unwrap().unwrap()).unwrap();
        assert_eq!(dec_c.get_block(0, 60, 0), blocks::GLOWSTONE);

        // Reopen with RegionWriter::open, remove chunk B, save, verify removal
        let mut writer2 = RegionWriter::open(&mca_path).unwrap();
        assert!(writer2.remove_chunk(4, 5).unwrap());
        assert!(!writer2.remove_chunk(4, 5).unwrap());
        writer2.save().unwrap();

        let reader2 = RegionFile::open(&mca_path).unwrap();
        assert_eq!(reader2.chunk_count(), 2);
        assert_eq!(reader2.read_chunk_nbt(4, 5).unwrap(), None);
        assert!(reader2.read_chunk_nbt(3, 5).unwrap().is_some());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_level_dat_and_world_chunks_roundtrip_via_load_world_around_spawn() {
        let dir = unique_temp_dir("full_world");
        let level_path = dir.join("level.dat");

        let level = LevelDat {
            level_name: "Valkyria Offline".to_owned(),
            seed: -8_421_990_123_456,
            spawn_x: -16,
            spawn_y: 72,
            spawn_z: 32,
            game_type: 0,
            day_time: 6_000,
        };
        save_level_dat(&level_path, &level).unwrap();
        assert!(!dir.join("level.dat_new").exists());

        // Verify vanilla 1.8.9 required tags in level.dat
        let raw_root = read_gzip_nbt(BufReader::new(File::open(&level_path).unwrap())).unwrap();
        let data = raw_root.get_compound("Data").unwrap();
        assert_eq!(data.get_int("version"), Some(ANVIL_LEVEL_VERSION));
        assert_eq!(data.get_string("generatorName"), Some("default"));
        assert_eq!(data.get_bool("initialized"), Some(true));
        assert_eq!(
            data.get_compound("GameRules")
                .and_then(|gr| gr.get_string("doDaylightCycle")),
            Some("true")
        );
        assert_eq!(read_level_dat(&level_path).unwrap(), level);

        // Update level.dat and verify level.dat_old backup + preservation of extra tags
        let updated_level = LevelDat {
            day_time: 18_000,
            spawn_y: 80,
            ..level.clone()
        };
        save_level_dat(&level_path, &updated_level).unwrap();
        assert!(dir.join("level.dat_old").is_file());
        assert_eq!(read_level_dat(&level_path).unwrap(), updated_level);
        assert_eq!(read_level_dat(&dir.join("level.dat_old")).unwrap(), level);

        // Save chunks spanning negative and positive regions around spawn (-1, 2)
        let cp_neg = ChunkPos::new(-1, 2); // region (-1, 0), local (31, 2)
        let mut col_neg = ChunkColumn::new(cp_neg);
        col_neg.set_block(0, 0, 0, blocks::BEDROCK);
        col_neg.set_block(5, 71, 9, blocks::GRASS);
        col_neg.set_block(5, 72, 9, blocks::BRICK);

        let cp_pos = ChunkPos::new(0, 2); // region (0, 0), local (0, 2)
        let mut col_pos = ChunkColumn::new(cp_pos);
        col_pos.set_block(3, 64, 4, blocks::SAND);
        col_pos.set_block(3, 65, 4, blocks::WATER);

        let count = save_world_chunks(&dir, [(cp_neg, &col_neg), (cp_pos, &col_pos)]).unwrap();
        assert_eq!(count, 2);
        assert!(dir.join("region").join("r.-1.0.mca").is_file());
        assert!(dir.join("region").join("r.0.0.mca").is_file());

        // Load back using valkyria-region's existing world loader!
        let (loaded_level, loaded_world) = load_world_around_spawn(&dir, 1).unwrap();
        assert_eq!(loaded_level, updated_level);
        assert_eq!(loaded_world.chunks.len(), 2);
        assert_eq!(loaded_world.get_block(-16 + 5, 71, 32 + 9), blocks::GRASS);
        assert_eq!(loaded_world.get_block(-16 + 5, 72, 32 + 9), blocks::BRICK);
        assert_eq!(loaded_world.get_block(3, 64, 32 + 4), blocks::SAND);
        assert_eq!(loaded_world.get_block(3, 65, 32 + 4), blocks::WATER);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_and_load_player_dat_full_189_roundtrip_and_legacy_ids() {
        let dir = unique_temp_dir("playerdata");
        let uuid = "069a79f4-44e9-4726-a5be-fca90e38aaf5";

        // Missing player returns Ok(None)
        assert_eq!(load_player_dat(&dir, uuid).unwrap(), None);

        // Build enchanted diamond sword with display name & lore
        let mut sharp = NbtCompound::new();
        sharp.set_short("id", Enchantment::SHARPNESS);
        sharp.set_short("lvl", 5);
        let mut display = NbtCompound::new();
        display.set_string("Name", "§bValkyria Blade");
        display.set_list("Lore", vec![NbtTag::String("§7Saved in 1.8.9".to_owned())]);
        let mut sword_tag = NbtCompound::new();
        sword_tag.set_list("ench", vec![NbtTag::Compound(sharp)]);
        sword_tag.set_compound("display", display);

        let player = PlayerSaveData {
            pos: [-12.5, 73.0, 44.25],
            motion: [0.1, -0.0784, -0.05],
            rotation: [135.5, -12.25],
            health: 17.5,
            food_level: 16,
            food_saturation: 3.5,
            food_exhaustion: 1.25,
            food_tick_timer: 14,
            xp_level: 30,
            xp_progress: 0.625,
            xp_total: 1395,
            xp_seed: 424_242,
            selected_item_slot: 0,
            inventory: vec![
                PlayerInventorySlot::new(0, ItemStack::with_nbt(276, 1, 42, sword_tag)), // diamond_sword
                PlayerInventorySlot::new(1, ItemStack::new(1, 64, 3)),                  // diorite
                PlayerInventorySlot::new(8, ItemStack::new(296, 12, 0)),                // wheat (item 296, NOT block 59!)
                PlayerInventorySlot::new(9, ItemStack::new(324, 3, 0)),                 // wooden_door (item 324, NOT block 64!)
                PlayerInventorySlot::new(100, ItemStack::new(313, 1, 5)),               // diamond_boots
                PlayerInventorySlot::new(103, ItemStack::new(310, 1, 0)),               // diamond_helmet
            ],
            dimension: 0,
            game_type: 0,
            on_ground: false,
            fall_distance: 2.5,
            air: 280,
            fire: -20,
            absorption_amount: 4.0,
            score: 500,
            active_effects: vec![
                SavedPotionEffect {
                    id: 1, // Speed
                    amplifier: 1,
                    duration: 1200,
                    ambient: false,
                    show_particles: true,
                },
                SavedPotionEffect {
                    id: 10, // Regeneration (beacon ambient, hidden particles)
                    amplifier: 0,
                    duration: 180,
                    ambient: true,
                    show_particles: false,
                },
            ],
            spawn: Some((10, 68, -20, true)),
            abilities: PlayerAbilitiesSave {
                invulnerable: false,
                flying: false,
                may_fly: true,
                instabuild: false,
                may_build: true,
                fly_speed: 0.05,
                walk_speed: 0.1,
            },
        };

        save_player_dat(&dir, uuid, &player).unwrap();
        let pdat_path = dir.join("playerdata").join(format!("{uuid}.dat"));
        assert!(pdat_path.is_file());
        assert!(!dir.join("playerdata").join(format!("{uuid}.dat.tmp")).exists());

        // Inspect raw vanilla NBT tags
        let raw = read_gzip_nbt(BufReader::new(File::open(&pdat_path).unwrap())).unwrap();
        assert_eq!(raw.get_float("HealF"), Some(17.5));
        assert_eq!(raw.get_short("Health"), Some(18));
        assert_eq!(raw.get_int("foodLevel"), Some(16));
        assert_eq!(raw.get_int("XpLevel"), Some(30));
        assert_eq!(raw.get_float("XpP"), Some(0.625));
        assert_eq!(raw.get_int("XpSeed"), Some(424_242));
        assert_eq!(raw.get_int("SelectedItemSlot"), Some(0));
        assert_eq!(
            raw.get_compound("SelectedItem")
                .and_then(|s| s.get_string("id")),
            Some("minecraft:diamond_sword")
        );
        assert!(raw.get_long("UUIDMost").is_some());
        assert!(raw.get_long("UUIDLeast").is_some());

        // Round-trip through load_player_dat
        let loaded = load_player_dat(&dir, uuid).unwrap().expect("player exists");
        assert_eq!(loaded, player);
        assert_eq!(loaded.inventory[0].item.display_name(), Some("§bValkyria Blade"));
        assert_eq!(loaded.inventory[2].item.item_id, 296); // wheat item
        assert_eq!(loaded.inventory[3].item.item_id, 324); // wooden_door item

        // Verify legacy numeric Short item IDs also decode properly
        let mut legacy = raw.clone();
        let mut legacy_slot = NbtCompound::new();
        legacy_slot.set_byte("Slot", 2);
        legacy_slot.set_short("id", 260); // apple
        legacy_slot.set_byte("Count", 16);
        legacy_slot.set_short("Damage", 0);
        legacy.set_list("Inventory", vec![NbtTag::Compound(legacy_slot)]);
        let parsed_legacy = parse_player_data(&legacy).unwrap();
        assert_eq!(parsed_legacy.inventory.len(), 1);
        assert_eq!(parsed_legacy.inventory[0].slot, 2);
        assert_eq!(parsed_legacy.inventory[0].item, ItemStack::new(260, 16, 0));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn real_vanilla_189_mca_modify_and_roundtrip_in_temp_copy() {
        let Some(manifest_dir) = option_env!("CARGO_MANIFEST_DIR") else {
            return;
        };
        let src_world = PathBuf::from(manifest_dir)
            .join("..")
            .join("..")
            .join(".local")
            .join("test_server")
            .join("valkyria_world");
        let src_mca = src_world.join("region").join("r.0.0.mca");
        if !src_mca.is_file() {
            return;
        }

        // Copy real vanilla r.0.0.mca to a temp directory so we NEVER touch the source world
        let tmp = unique_temp_dir("vanilla_mca_copy");
        let dst_mca = tmp.join("r.0.0.mca");
        fs::copy(&src_mca, &dst_mca).unwrap();

        let before = RegionFile::open(&dst_mca).unwrap();
        let orig_count = before.chunk_count();
        assert!(orig_count > 0);

        // Pick first present chunk in r.0.0.mca, decode it, place glowstone at (8, 120, 8), save back
        let mut target = None;
        'outer: for lz in 0..32 {
            for lx in 0..32 {
                if before.has_chunk(lx, lz) {
                    target = Some((lx, lz));
                    break 'outer;
                }
            }
        }
        let (tx, tz) = target.expect("at least one chunk in r.0.0.mca");
        let orig_nbt = before.read_chunk_nbt(tx, tz).unwrap().unwrap();
        let mut col = decode_anvil_chunk(&orig_nbt).unwrap();
        let chunk_pos = col.pos;
        col.set_block(8, 120, 8, blocks::GLOWSTONE);

        let updated_nbt =
            update_chunk_nbt_blocks_with_inhabited_time(&orig_nbt, chunk_pos, &col, 42_000, None);
        let mut writer = RegionWriter::open(&dst_mca).unwrap();
        writer.write_chunk_nbt(tx, tz, &updated_nbt).unwrap();
        writer.save().unwrap();

        let after = RegionFile::open(&dst_mca).unwrap();
        assert_eq!(after.chunk_count(), orig_count);

        // Verify modified chunk has glowstone and all other chunks still decode cleanly
        let mod_nbt = after.read_chunk_nbt(tx, tz).unwrap().unwrap();
        let mod_col = decode_anvil_chunk(&mod_nbt).unwrap();
        assert_eq!(mod_col.get_block(8, 120, 8), blocks::GLOWSTONE);

        for lz in 0..32 {
            for lx in 0..32 {
                if after.has_chunk(lx, lz) && (lx, lz) != (tx, tz) {
                    let nbt = after.read_chunk_nbt(lx, lz).unwrap().unwrap();
                    let _ = decode_anvil_chunk(&nbt).unwrap();
                }
            }
        }

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn wave1b_border_lerp_target_zero_negative_count_rejected_and_last_update() {
        let level = LevelDat {
            level_name: "Parity".to_owned(),
            seed: 42,
            spawn_x: 0,
            spawn_y: 64,
            spawn_z: 0,
            game_type: 0,
            day_time: 100,
        };
        let nbt = build_level_dat_nbt(&level);
        let data = nbt.get_compound("Data").unwrap();
        assert_eq!(data.get_double("BorderSizeLerpTarget"), Some(0.0));

        // Negative or zero Count in item_stack_from_nbt must return None (never wrap to 255).
        let mut neg_item = NbtCompound::new();
        neg_item.set_string("id", "minecraft:stone");
        neg_item.set_byte("Count", -1);
        neg_item.set_short("Damage", 0);
        assert_eq!(item_stack_from_nbt(&neg_item), None);

        // Optional last_update support in save_world_chunks_in_dim_with_last_update.
        let dir = unique_temp_dir("last_update");
        let cp = ChunkPos::new(0, 0);
        let mut col = ChunkColumn::new(cp);
        col.set_block(1, 64, 1, blocks::STONE);
        save_world_chunks_in_dim_with_last_update(&dir, 0, [(cp, &col)], Some(12_345)).unwrap();
        let rf = RegionFile::open(&dir.join("region").join("r.0.0.mca")).unwrap();
        let raw = rf.read_chunk_nbt(0, 0).unwrap().unwrap();
        assert_eq!(raw.get_compound("Level").and_then(|l| l.get_long("LastUpdate")), Some(12_345));

        // Saving again with None preserves existing LastUpdate.
        col.set_block(2, 64, 2, blocks::DIRT);
        save_world_chunks(&dir, [(cp, &col)]).unwrap();
        let rf2 = RegionFile::open(&dir.join("region").join("r.0.0.mca")).unwrap();
        let raw2 = rf2.read_chunk_nbt(0, 0).unwrap().unwrap();
        assert_eq!(raw2.get_compound("Level").and_then(|l| l.get_long("LastUpdate")), Some(12_345));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wave6b1_player_active_effects_score_and_ender_items_preserved_on_shutdown() {
        let dir = unique_temp_dir("wave6b1_player_ender");
        let level_path = dir.join("level.dat");

        let level = LevelDat {
            level_name: "EnderPreserve".to_owned(),
            seed: 1_891_891_890,
            spawn_x: 0,
            spawn_y: 64,
            spawn_z: 0,
            game_type: 0,
            day_time: 1200,
        };

        let player = PlayerSaveData {
            pos: [12.5, 64.0, -8.25],
            motion: [0.25, -0.0784, -0.125],
            fall_distance: 3.75,
            air: 210,
            fire: 40,
            absorption_amount: 6.0,
            score: 4321,
            active_effects: vec![
                SavedPotionEffect {
                    id: 5, // Strength
                    amplifier: 1,
                    duration: 3600,
                    ambient: false,
                    show_particles: true,
                },
                SavedPotionEffect {
                    id: 11, // Resistance (beacon)
                    amplifier: 0,
                    duration: 160,
                    ambient: true,
                    show_particles: false,
                },
            ],
            abilities: PlayerAbilitiesSave {
                fly_speed: 0.075,
                walk_speed: 0.15,
                ..PlayerAbilitiesSave::default()
            },
            ..PlayerSaveData::default()
        };

        // 1. Verify player_data_to_nbt + parse_player_data full round-trip, including ShowParticles default.
        let mut p_nbt = player_data_to_nbt(&player);
        assert_eq!(p_nbt.get_int("Score"), Some(4321));
        assert_eq!(p_nbt.get_float("AbsorptionAmount"), Some(6.0));
        assert_eq!(p_nbt.get_float("FallDistance"), Some(3.75));
        assert_eq!(p_nbt.get_short("Air"), Some(210));
        assert_eq!(p_nbt.get_short("Fire"), Some(40));
        assert_eq!(parse_player_data(&p_nbt).unwrap(), player);

        // Vanilla 1.8.9 `PotionEffect.java:162-165`: missing `ShowParticles` defaults to `true`.
        let mut legacy_eff = NbtCompound::new();
        legacy_eff.set_byte("Id", 3); // Haste
        legacy_eff.set_byte("Amplifier", 0);
        legacy_eff.set_int("Duration", 400);
        legacy_eff.set_bool("Ambient", false);
        p_nbt.set_list("ActiveEffects", vec![NbtTag::Compound(legacy_eff)]);
        let parsed_legacy_eff = parse_player_data(&p_nbt).unwrap();
        assert_eq!(
            parsed_legacy_eff.active_effects,
            vec![SavedPotionEffect {
                id: 3,
                amplifier: 0,
                duration: 400,
                ambient: false,
                show_particles: true,
            }]
        );

        // 2. Save level.dat with player AND explicit EnderItems (5 diamonds in slot 0, 16 pearls in slot 26).
        let ender_slots = vec![
            PlayerInventorySlot::new(0, ItemStack::new(264, 5, 0)),
            PlayerInventorySlot::new(26, ItemStack::new(368, 16, 0)),
        ];
        save_level_dat_with_extras_and_ender(
            &level_path,
            &level,
            None,
            Some(&player),
            Some(&ender_slots),
        )
        .unwrap();

        // 3. Simulate server shutdown save AFTER player disconnected:
        //    `save_level_dat_with_extras(..., Some(&updated_player))` without passing ender_chest
        //    MUST preserve existing `Data.Player.EnderItems` instead of wiping to `[]`!
        let mut moved_player = player.clone();
        moved_player.pos = [20.0, 65.0, -4.0];
        moved_player.score = 9001;
        moved_player.active_effects.clear();
        save_level_dat_with_extras(&level_path, &level, None, Some(&moved_player)).unwrap();

        let raw = read_gzip_nbt(BufReader::new(File::open(&level_path).unwrap())).unwrap();
        let data = raw.get_compound("Data").unwrap();
        let pcomp = data.get_compound("Player").unwrap();
        assert_eq!(parse_ender_items(pcomp), ender_slots);
        assert_eq!(pcomp.get_int("Score"), Some(9001));
        assert!(
            pcomp.get_list("ActiveEffects").is_none(),
            "empty active_effects should omit ActiveEffects per EntityLivingBase.java:390"
        );

        // 4. Subsequent `save_level_dat(..., &level)` (player = None) must ALSO preserve Data.Player & EnderItems!
        let later_level = LevelDat {
            day_time: 6000,
            ..level
        };
        save_level_dat(&level_path, &later_level).unwrap();
        let raw2 = read_gzip_nbt(BufReader::new(File::open(&level_path).unwrap())).unwrap();
        let pcomp2 = raw2
            .get_compound("Data")
            .unwrap()
            .get_compound("Player")
            .unwrap();
        assert_eq!(parse_ender_items(pcomp2), ender_slots);
        assert_eq!(parse_player_data(pcomp2).unwrap(), moved_player);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wave6b1_level_dat_world_border_weather_difficulty_atomic_and_inhabited_time() {
        let dir = unique_temp_dir("wave6b1_level_extras");
        let level_path = dir.join("level.dat");

        let level = LevelDat {
            level_name: "BorderWeatherWorld".to_owned(),
            seed: -123_456_789,
            spawn_x: 10,
            spawn_y: 70,
            spawn_z: -20,
            game_type: 2,
            day_time: 14_000,
        };
        let extras = LevelDatExtras {
            border_center_x: 128.5,
            border_center_z: -256.25,
            border_size: 4096.0,
            border_size_lerp_time: 30_000,
            border_size_lerp_target: 512.0,
            border_safe_zone: 12.5,
            border_damage_per_block: 0.75,
            border_warning_blocks: 25,
            border_warning_time: 45,
            clear_weather_time: 0,
            raining: true,
            rain_time: 18_500,
            thundering: true,
            thunder_time: 7_200,
            map_features: false,
            difficulty: 3, // Hard
            difficulty_locked: true,
        };

        save_level_dat_with_extras(&level_path, &level, Some(&extras), None).unwrap();
        assert!(level_path.is_file());
        assert!(!dir.join("level.dat_new").exists());
        assert_eq!(read_level_dat(&level_path).unwrap(), level);
        assert_eq!(read_level_dat_extras(&level_path).unwrap(), extras);

        // Verify exact vanilla tag names & types on disk
        let raw = read_gzip_nbt(BufReader::new(File::open(&level_path).unwrap())).unwrap();
        let data = raw.get_compound("Data").unwrap();
        assert_eq!(data.get_double("BorderCenterX"), Some(128.5));
        assert_eq!(data.get_double("BorderCenterZ"), Some(-256.25));
        assert_eq!(data.get_double("BorderSize"), Some(4096.0));
        assert_eq!(data.get_long("BorderSizeLerpTime"), Some(30_000));
        assert_eq!(data.get_double("BorderSizeLerpTarget"), Some(512.0));
        assert_eq!(data.get_double("BorderSafeZone"), Some(12.5));
        assert_eq!(data.get_double("BorderDamagePerBlock"), Some(0.75));
        assert_eq!(data.get_double("BorderWarningBlocks"), Some(25.0));
        assert_eq!(data.get_double("BorderWarningTime"), Some(45.0));
        assert_eq!(data.get_int("clearWeatherTime"), Some(0));
        assert_eq!(data.get_int("rainTime"), Some(18_500));
        assert_eq!(data.get_bool("raining"), Some(true));
        assert_eq!(data.get_int("thunderTime"), Some(7_200));
        assert_eq!(data.get_bool("thundering"), Some(true));
        assert_eq!(data.get_bool("MapFeatures"), Some(false));
        assert_eq!(data.get_byte("Difficulty"), Some(3));
        assert_eq!(data.get_bool("DifficultyLocked"), Some(true));

        // Second atomic save updates clearWeatherTime & Difficulty and rotates previous file -> level.dat_old
        let updated_extras = LevelDatExtras {
            clear_weather_time: 24_000,
            raining: false,
            rain_time: 0,
            thundering: false,
            thunder_time: 0,
            difficulty: 1, // Easy
            difficulty_locked: false,
            ..extras.clone()
        };
        save_level_dat_with_extras(&level_path, &level, Some(&updated_extras), None).unwrap();
        assert!(!dir.join("level.dat_new").exists());
        assert!(dir.join("level.dat_old").is_file());
        assert_eq!(read_level_dat_extras(&level_path).unwrap(), updated_extras);
        assert_eq!(
            read_level_dat_extras(&dir.join("level.dat_old")).unwrap(),
            extras
        );

        // Verify chunk InhabitedTime write, update, and preservation via batch metadata helper
        let cp = ChunkPos::new(1, -2);
        let mut col = ChunkColumn::new(cp);
        col.set_block(4, 64, 4, blocks::STONE);
        let mut inhabited = HashMap::new();
        inhabited.insert(cp, 36_000);
        save_world_chunks_in_dim_with_metadata(
            &dir,
            0,
            [(cp, &col)],
            Some(500),
            None,
            None,
            Some(&inhabited),
        )
        .unwrap();

        let (rx, rz) = region_coords(cp.x, cp.z);
        let (lx, lz) = local_chunk_coords(cp.x, cp.z);
        let rf = RegionFile::open(dir.join("region").join(region_filename(rx, rz))).unwrap();
        let chunk_nbt = rf.read_chunk_nbt(lx, lz).unwrap().unwrap();
        assert_eq!(extract_chunk_inhabited_time(&chunk_nbt), 36_000);

        // Subsequent save with None inhabited_time preserves 36_000 on disk
        col.set_block(4, 65, 4, blocks::DIRT);
        save_world_chunks(&dir, [(cp, &col)]).unwrap();
        let rf2 = RegionFile::open(dir.join("region").join(region_filename(rx, rz))).unwrap();
        let chunk_nbt2 = rf2.read_chunk_nbt(lx, lz).unwrap().unwrap();
        assert_eq!(extract_chunk_inhabited_time(&chunk_nbt2), 36_000);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pass23_region_partial_sector_level_old_fallback_session_lock_and_worldtype_1to1() {
        use crate::anvil::{parse_level_dat, read_level_dat_from_world_dir};

        // 1. RegionFile::from_bytes pads trailing partial sector (`RegionFile.java:57-67`).
        let mut rw = RegionWriter::new_empty();
        let mut col = ChunkColumn::new(ChunkPos::new(0, 0));
        col.set_block(1, 64, 1, blocks::STONE);
        rw.write_chunk(ChunkPos::new(0, 0), &col).unwrap();
        let mut truncated = rw.into_bytes();
        // Trim trailing zero padding inside the final sector so length is NOT a 4096 multiple.
        let payload_len =
            u32::from_be_bytes(truncated[HEADER_BYTES..HEADER_BYTES + 4].try_into().unwrap())
                as usize;
        truncated.truncate(HEADER_BYTES + 4 + payload_len);
        assert_ne!(truncated.len() % SECTOR_BYTES, 0);
        let rf = RegionFile::from_bytes(truncated).expect("unpadded final sector must pad");
        let dec = decode_anvil_chunk(&rf.read_chunk_nbt(0, 0).unwrap().unwrap()).unwrap();
        assert_eq!(dec.get_block(1, 64, 1), blocks::STONE);

        // 2. decode_anvil_chunk accepts omitted `Sections` (empty void chunk, `AnvilChunkLoader.java:286`).
        let mut void_lvl = NbtCompound::new();
        void_lvl.set_int("xPos", 3);
        void_lvl.set_int("zPos", -4);
        let mut void_root = NbtCompound::new();
        void_root.set_compound("Level", void_lvl);
        let void_col = decode_anvil_chunk(&void_root).expect("chunk without Sections must decode");
        assert_eq!(void_col.pos, ChunkPos::new(3, -4));
        assert!(void_col.sections.iter().all(Option::is_none));

        // 3. parse_level_dat accepts NBTPrimitive coercion & missing optional tags (`WorldInfo.java:56-91`).
        let mut loose_data = NbtCompound::new();
        loose_data.set_string("LevelName", "Coerced");
        loose_data.set_int("RandomSeed", 777);
        loose_data.set_double("DayTime", 1234.9);
        let mut loose_root = NbtCompound::new();
        loose_root.set_compound("Data", loose_data);
        let parsed = parse_level_dat(&loose_root).unwrap();
        assert_eq!(parsed.seed, 777);
        assert_eq!(parsed.spawn_x, 0);
        assert_eq!(parsed.day_time, 1234);

        // 4. read_level_dat_from_world_dir falls back to level.dat_old on missing/corrupt level.dat
        //    (`SaveHandler.java:86-110`), and write/check_session_lock matches `SaveHandler.java:41-78`.
        let dir = unique_temp_dir("pass23_fallback_lock");
        let lvl = LevelDat {
            level_name: "BackupWorld".into(),
            seed: 99,
            spawn_x: 4,
            spawn_y: 64,
            spawn_z: -8,
            game_type: 1,
            day_time: 500,
        };
        save_level_dat(&dir.join("level.dat"), &lvl).unwrap();
        save_level_dat(&dir.join("level.dat"), &lvl).unwrap(); // rotates -> level.dat_old
        fs::write(dir.join("level.dat"), b"not-gzip-corrupt").unwrap();
        assert_eq!(read_level_dat_from_world_dir(&dir).unwrap(), lvl);

        let ts = write_session_lock(&dir).unwrap();
        assert!(check_session_lock(&dir, ts).unwrap());
        assert!(!check_session_lock(&dir, ts + 1).unwrap());
        assert_eq!(generator_version_for_name("default"), 1);
        assert_eq!(generator_version_for_name("flat"), 0);
        assert_eq!(generator_version_for_name("amplified"), 0);

        let _ = fs::remove_dir_all(&dir);
    }
}
