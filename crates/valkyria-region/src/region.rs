//! Vanilla Minecraft 1.8.9 Anvil region file (`.mca`) reader.
//!
//! Mirrors `net.minecraft.world.chunk.storage.RegionFile` and `RegionFileCache`:
//! - 4096-byte sectors
//! - Sector 0 (`0..4096`): 1024 big-endian `u32` chunk location entries (`(offset << 8) | count`)
//!   indexed by `local_x + local_z * 32`
//! - Sector 1 (`4096..8192`): 1024 big-endian `u32` chunk timestamps (Unix seconds)
//! - Sector 2+: chunk payloads prefixed with 4-byte big-endian length (including compression byte)
//!   and 1-byte compression type (`1` = GZip, `2` = Zlib), followed by compressed NBT root compound.

use std::fs;
use std::path::Path;

use flate2::read::{GzDecoder, ZlibDecoder};
use valkyria_nbt::{NbtCompound, read_root_nbt};

use crate::RegionError;

/// Size of a single Anvil region sector in bytes (`4096`).
pub const SECTOR_BYTES: usize = 4096;

/// Size of the two-sector Anvil region header in bytes (`8192`).
pub const HEADER_BYTES: usize = SECTOR_BYTES * 2;

/// Number of chunks along each axis of a region (`32` -> 1024 chunks per `.mca`).
pub const REGION_CHUNKS_SIDE: usize = 32;

/// Number of chunk entries in a region header (`32 * 32 = 1024`).
pub const REGION_CHUNK_COUNT: usize = REGION_CHUNKS_SIDE * REGION_CHUNKS_SIDE;

/// Compression scheme ID for GZip (`RegionFile.java`: `var7 == 1`).
pub const COMPRESSION_GZIP: u8 = 1;

/// Compression scheme ID for Zlib (`RegionFile.java`: `var7 == 2`).
pub const COMPRESSION_ZLIB: u8 = 2;

/// Convert world chunk coordinates `(chunk_x, chunk_z)` to region file coordinates `(rx, rz)`.
///
/// Matches `RegionFileCache.java`: `chunk_x >> 5`, `chunk_z >> 5`.
#[inline]
pub const fn region_coords(chunk_x: i32, chunk_z: i32) -> (i32, i32) {
    (chunk_x >> 5, chunk_z >> 5)
}

/// Convert world chunk coordinates `(chunk_x, chunk_z)` to region-local coordinates in `0..32`.
///
/// Matches `RegionFileCache.java`: `chunk_x & 31`, `chunk_z & 31`.
#[inline]
pub const fn local_chunk_coords(chunk_x: i32, chunk_z: i32) -> (usize, usize) {
    ((chunk_x & 31) as usize, (chunk_z & 31) as usize)
}

/// Format the vanilla Anvil region filename `r.<rx>.<rz>.mca`.
pub fn region_filename(region_x: i32, region_z: i32) -> String {
    format!("r.{region_x}.{region_z}.mca")
}

/// Read-only handle to a parsed vanilla 1.8.9 `.mca` Anvil region file.
#[derive(Debug, Clone)]
pub struct RegionFile {
    data: Vec<u8>,
    locations: [u32; REGION_CHUNK_COUNT],
    timestamps: [u32; REGION_CHUNK_COUNT],
}

impl RegionFile {
    /// Open and parse a vanilla 1.8.9 `r.<rx>.<rz>.mca` file from disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, RegionError> {
        let data = fs::read(path)?;
        Self::from_bytes(data)
    }

    /// Parse an Anvil region file from an in-memory byte buffer.
    ///
    /// Pads any trailing partial sector to a 4096-byte boundary with zero bytes,
    /// matching vanilla `RegionFile.java:57-67`.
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

        let mut locations = [0u32; REGION_CHUNK_COUNT];
        for (i, slot) in locations.iter_mut().enumerate() {
            let off = i * 4;
            *slot = u32::from_be_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
        }

        let mut timestamps = [0u32; REGION_CHUNK_COUNT];
        for (i, slot) in timestamps.iter_mut().enumerate() {
            let off = SECTOR_BYTES + i * 4;
            *slot = u32::from_be_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]);
        }

        Ok(Self {
            data,
            locations,
            timestamps,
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

    /// Return `true` if the region header records chunk data at `(local_x, local_z)`.
    ///
    /// Matches `RegionFile::isChunkSaved(int, int)`. Returns `false` for out-of-bounds coordinates.
    #[inline]
    pub fn has_chunk(&self, local_x: usize, local_z: usize) -> bool {
        match Self::slot_index(local_x, local_z) {
            Some(idx) => self.locations[idx] != 0,
            None => false,
        }
    }

    /// Return the 32-bit Unix timestamp recorded in the header for `(local_x, local_z)`.
    #[inline]
    pub fn chunk_timestamp(&self, local_x: usize, local_z: usize) -> Option<u32> {
        Self::slot_index(local_x, local_z).map(|idx| self.timestamps[idx])
    }

    /// Return the total number of populated chunk slots in this region file.
    pub fn chunk_count(&self) -> usize {
        self.locations.iter().filter(|&&entry| entry != 0).count()
    }

    /// Read and decompress the root `NbtCompound` for the chunk at `(local_x, local_z)`.
    ///
    /// Returns `Ok(None)` if the chunk slot is empty (`location == 0`).
    /// Supports both compression scheme `1` (GZip) and `2` (Zlib), matching `RegionFile.java`.
    pub fn read_chunk_nbt(
        &self,
        local_x: usize,
        local_z: usize,
    ) -> Result<Option<NbtCompound>, RegionError> {
        let idx = Self::slot_index(local_x, local_z)
            .ok_or(RegionError::ChunkOutOfBounds { local_x, local_z })?;

        let entry = self.locations[idx];
        if entry == 0 {
            return Ok(None);
        }

        let sector_offset = (entry >> 8) as usize;
        let sector_count = (entry & 0xFF) as usize;
        let total_sectors = self.data.len() / SECTOR_BYTES;

        if sector_offset < 2
            || sector_count == 0
            || sector_offset.saturating_add(sector_count) > total_sectors
        {
            return Err(RegionError::CorruptChunkOffset {
                local_x,
                local_z,
                sector_offset,
                sector_count,
                total_sectors,
            });
        }

        let byte_offset = sector_offset * SECTOR_BYTES;
        let max_sector_bytes = sector_count * SECTOR_BYTES;

        let chunk_len = u32::from_be_bytes([
            self.data[byte_offset],
            self.data[byte_offset + 1],
            self.data[byte_offset + 2],
            self.data[byte_offset + 3],
        ]) as usize;

        // `chunk_len` counts the 1-byte compression ID plus the compressed payload bytes.
        // Vanilla requires `0 < chunk_len <= 4096 * sector_count`, and the 4-byte length prefix
        // plus `chunk_len` bytes must remain within the file buffer.
        if chunk_len == 0
            || 4 + chunk_len > max_sector_bytes
            || byte_offset.saturating_add(4 + chunk_len) > self.data.len()
        {
            return Err(RegionError::CorruptChunkLength {
                local_x,
                local_z,
                byte_len: chunk_len,
                max_bytes: max_sector_bytes,
            });
        }

        let compression = self.data[byte_offset + 4];
        let payload = &self.data[byte_offset + 5..byte_offset + 4 + chunk_len];

        let compound = match compression {
            COMPRESSION_GZIP => {
                let mut decoder = GzDecoder::new(payload);
                read_root_nbt(&mut decoder)?
            }
            COMPRESSION_ZLIB => {
                let mut decoder = ZlibDecoder::new(payload);
                read_root_nbt(&mut decoder)?
            }
            other => return Err(RegionError::UnsupportedCompression(other)),
        };

        Ok(Some(compound))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::Compression;
    use flate2::write::{GzEncoder, ZlibEncoder};
    use valkyria_nbt::{NbtCompound, write_root_nbt};

    use super::*;

    /// Build a valid synthetic `.mca` buffer from `(local_x, local_z, timestamp, compression, nbt)`.
    fn build_synthetic_region(entries: &[(usize, usize, u32, u8, NbtCompound)]) -> Vec<u8> {
        let mut buf = vec![0u8; HEADER_BYTES];
        let mut next_sector: usize = 2;

        for (lx, lz, ts, compression, nbt) in entries {
            let mut raw_nbt = Vec::new();
            write_root_nbt(&mut raw_nbt, nbt).unwrap();

            let compressed = match *compression {
                COMPRESSION_GZIP => {
                    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
                    enc.write_all(&raw_nbt).unwrap();
                    enc.finish().unwrap()
                }
                COMPRESSION_ZLIB => {
                    let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
                    enc.write_all(&raw_nbt).unwrap();
                    enc.finish().unwrap()
                }
                _ => raw_nbt,
            };

            let chunk_len = compressed.len() + 1;
            let total_bytes = 4 + chunk_len;
            let sector_count = total_bytes.div_ceil(SECTOR_BYTES);
            let slot = lx + lz * REGION_CHUNKS_SIDE;

            let loc = ((next_sector as u32) << 8) | (sector_count as u32);
            buf[slot * 4..slot * 4 + 4].copy_from_slice(&loc.to_be_bytes());
            buf[SECTOR_BYTES + slot * 4..SECTOR_BYTES + slot * 4 + 4]
                .copy_from_slice(&ts.to_be_bytes());

            let start = buf.len();
            buf.resize(start + sector_count * SECTOR_BYTES, 0);
            buf[start..start + 4].copy_from_slice(&(chunk_len as u32).to_be_bytes());
            buf[start + 4] = *compression;
            buf[start + 5..start + 5 + compressed.len()].copy_from_slice(&compressed);

            next_sector += sector_count;
        }

        buf
    }

    #[test]
    fn region_coords_and_local_coords_handle_negative_chunks() {
        assert_eq!(region_coords(0, 0), (0, 0));
        assert_eq!(local_chunk_coords(0, 0), (0, 0));

        assert_eq!(region_coords(31, 32), (0, 1));
        assert_eq!(local_chunk_coords(31, 32), (31, 0));

        assert_eq!(region_coords(-1, -1), (-1, -1));
        assert_eq!(local_chunk_coords(-1, -1), (31, 31));

        assert_eq!(region_coords(-32, -33), (-1, -2));
        assert_eq!(local_chunk_coords(-32, -33), (0, 31));

        assert_eq!(region_filename(-1, 0), "r.-1.0.mca");
    }

    #[test]
    fn reads_both_zlib_and_gzip_chunks_and_timestamps() {
        let mut c1 = NbtCompound::new();
        c1.set_string("kind", "zlib");
        c1.set_int("xPos", 3);

        let mut c2 = NbtCompound::new();
        c2.set_string("kind", "gzip");
        c2.set_int("xPos", 19);

        let bytes = build_synthetic_region(&[
            (3, 5, 1_700_000_001, COMPRESSION_ZLIB, c1.clone()),
            (19, 31, 1_700_000_002, COMPRESSION_GZIP, c2.clone()),
        ]);

        let region = RegionFile::from_bytes(bytes).unwrap();
        assert_eq!(region.chunk_count(), 2);
        assert!(region.has_chunk(3, 5));
        assert!(region.has_chunk(19, 31));
        assert!(!region.has_chunk(0, 0));
        assert!(!region.has_chunk(32, 0));

        assert_eq!(region.chunk_timestamp(3, 5), Some(1_700_000_001));
        assert_eq!(region.chunk_timestamp(19, 31), Some(1_700_000_002));
        assert_eq!(region.chunk_timestamp(32, 0), None);

        assert_eq!(region.read_chunk_nbt(3, 5).unwrap(), Some(c1));
        assert_eq!(region.read_chunk_nbt(19, 31).unwrap(), Some(c2));
        assert_eq!(region.read_chunk_nbt(0, 0).unwrap(), None);
    }

    #[test]
    fn rejects_short_header_oob_and_bad_compression() {
        assert!(matches!(
            RegionFile::from_bytes(vec![0u8; 4096]),
            Err(RegionError::InvalidHeader {
                expected: 8192,
                actual: 4096
            })
        ));

        let mut c = NbtCompound::new();
        c.set_int("xPos", 0);
        let bytes = build_synthetic_region(&[(0, 0, 0, 3, c)]);
        let region = RegionFile::from_bytes(bytes).unwrap();

        assert!(matches!(
            region.read_chunk_nbt(32, 0),
            Err(RegionError::ChunkOutOfBounds {
                local_x: 32,
                local_z: 0
            })
        ));
        assert!(matches!(
            region.read_chunk_nbt(0, 0),
            Err(RegionError::UnsupportedCompression(3))
        ));
    }

    #[test]
    fn rejects_corrupt_sector_offset_and_length() {
        let mut bytes = vec![0u8; HEADER_BYTES + SECTOR_BYTES];
        // Slot (1, 0): offset=99 (past end of file), count=1
        let bad_offset = (99u32 << 8) | 1;
        bytes[4..8].copy_from_slice(&bad_offset.to_be_bytes());

        // Slot (2, 0): offset=2, count=1, but length=0
        let valid_offset = (2u32 << 8) | 1;
        bytes[8..12].copy_from_slice(&valid_offset.to_be_bytes());
        bytes[HEADER_BYTES..HEADER_BYTES + 4].copy_from_slice(&0u32.to_be_bytes());

        let region = RegionFile::from_bytes(bytes).unwrap();
        assert!(matches!(
            region.read_chunk_nbt(1, 0),
            Err(RegionError::CorruptChunkOffset { .. })
        ));
        assert!(matches!(
            region.read_chunk_nbt(2, 0),
            Err(RegionError::CorruptChunkLength { .. })
        ));
    }
}
