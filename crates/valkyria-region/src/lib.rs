//! Vanilla Minecraft 1.8.9 Anvil region (`.mca`), chunk NBT, and `level.dat` loader.
//!
//! Matches vanilla 1.8.9 `RegionFile.java`, `RegionFileCache.java`, `AnvilChunkLoader.java`,
//! `SaveHandler.java`, and `WorldInfo.java`.

pub mod anvil;
pub mod anvil_writer;
mod level_file;
pub mod region;

use std::io;

use valkyria_nbt::NbtError;
use thiserror::Error;

pub use anvil::{
    LevelDat, decode_anvil_chunk, extract_chunk_entities, extract_chunk_tile_entities,
    load_world_around_spawn, parse_level_dat, read_level_dat, read_level_dat_from_world_dir,
    read_level_dat_nbt_from_world_dir,
};
pub use region::{
    HEADER_BYTES, RegionFile, SECTOR_BYTES, local_chunk_coords, region_coords, region_filename,
};

/// Errors produced while reading vanilla 1.8.9 `.mca` region files, Anvil chunk NBT, or `level.dat`.
#[derive(Debug, Error)]
pub enum RegionError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("NBT decode error: {0}")]
    Nbt(#[from] NbtError),
    #[error("region file too short for header: expected at least {expected} bytes, got {actual}")]
    InvalidHeader { expected: usize, actual: usize },
    #[error("local chunk coordinates ({local_x}, {local_z}) out of bounds (expected 0..32)")]
    ChunkOutOfBounds { local_x: usize, local_z: usize },
    #[error(
        "corrupt chunk sector entry at ({local_x}, {local_z}): offset={sector_offset}, count={sector_count}, total_sectors={total_sectors}"
    )]
    CorruptChunkOffset {
        local_x: usize,
        local_z: usize,
        sector_offset: usize,
        sector_count: usize,
        total_sectors: usize,
    },
    #[error(
        "corrupt chunk byte length at ({local_x}, {local_z}): length={byte_len}, max_bytes={max_bytes}"
    )]
    CorruptChunkLength {
        local_x: usize,
        local_z: usize,
        byte_len: usize,
        max_bytes: usize,
    },
    #[error("unsupported chunk compression scheme: {0} (expected 1=GZip or 2=Zlib)")]
    UnsupportedCompression(u8),
    #[error("missing required NBT tag '{0}'")]
    MissingTag(&'static str),
    #[error("unexpected NBT tag type for '{tag}': expected {expected}")]
    InvalidTagType {
        tag: &'static str,
        expected: &'static str,
    },
    #[error("invalid Anvil section Y coordinate: {0} (expected 0..16)")]
    InvalidSectionY(i8),
    #[error("invalid NBT array length for '{tag}': expected {expected} bytes, got {actual}")]
    InvalidArrayLength {
        tag: &'static str,
        expected: usize,
        actual: usize,
    },
}
