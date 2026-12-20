//! Vanilla Minecraft 1.8.9 Anvil chunk NBT decoder, `level.dat` reader, and world loader.
//!
//! Mirrors `AnvilChunkLoader.java`, `SaveHandler.java`, and `WorldInfo.java`.

use std::collections::HashMap;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use valkyria_core::ChunkPos;
use valkyria_nbt::{NbtCompound, NbtTag, read_gzip_nbt};
use valkyria_world::{
    ChunkColumn, ChunkSection, ClientWorld, NIBBLE_LEN, SECTION_VOLUME, SECTIONS_PER_CHUNK,
};

use crate::RegionError;
use crate::region::{RegionFile, local_chunk_coords, region_coords, region_filename};

const BIOMES_LEN: usize = 256;

/// World metadata decoded from a vanilla 1.8.9 `level.dat` (`Data` compound).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelDat {
    pub level_name: String,
    pub seed: i64,
    pub spawn_x: i32,
    pub spawn_y: i32,
    pub spawn_z: i32,
    pub game_type: i32,
    pub day_time: i64,
}

/// Read and parse a vanilla 1.8.9 GZip-compressed `level.dat` file.
///
/// Mirrors `SaveHandler.loadWorldInfo()` and `WorldInfo(NBTTagCompound)`.
pub fn read_level_dat(path: &Path) -> Result<LevelDat, RegionError> {
    let file = File::open(path)?;
    let root = read_gzip_nbt(BufReader::new(file))?;
    parse_level_dat(&root)
}

/// Read the raw root `NbtCompound` from `<world_dir>/level.dat`, falling back to
/// `<world_dir>/level.dat_old` if `level.dat` is missing or unreadable.
///
/// Matches exact vanilla 1.8.9 `SaveHandler.loadWorldInfo()` (`SaveHandler.java:86-110`)
/// and `SaveFormatOld.getWorldInfo()` (`SaveFormatOld.java:32-54`).
pub fn read_level_dat_nbt_from_world_dir(world_dir: &Path) -> Result<NbtCompound, RegionError> {
    crate::level_file::LevelDocument::read_world(world_dir)
}

/// Read and parse [`LevelDat`] from `<world_dir>/level.dat`, falling back to `level.dat_old`
/// (`SaveHandler.java:86-110`).
pub fn read_level_dat_from_world_dir(world_dir: &Path) -> Result<LevelDat, RegionError> {
    let root = read_level_dat_nbt_from_world_dir(world_dir)?;
    parse_level_dat(&root)
}

/// Parse a `LevelDat` from an already-decoded root NBT compound containing `"Data"`.
///
/// Mirrors `WorldInfo(NBTTagCompound)` (`WorldInfo.java:55-96`): accepts any numeric
/// `NBTPrimitive` for numeric fields and defaults absent `RandomSeed`/`SpawnX/Y/Z` to `0`.
pub fn parse_level_dat(root: &NbtCompound) -> Result<LevelDat, RegionError> {
    let data = root
        .get_compound("Data")
        .ok_or(RegionError::MissingTag("Data"))?;

    let level_name = data.get_string("LevelName").unwrap_or("").to_owned();
    let seed = data
        .get("RandomSeed")
        .and_then(NbtTag::as_i64_lossy)
        .unwrap_or(0);
    let spawn_x = data
        .get("SpawnX")
        .and_then(NbtTag::as_i32_lossy)
        .unwrap_or(0);
    let spawn_y = data
        .get("SpawnY")
        .and_then(NbtTag::as_i32_lossy)
        .unwrap_or(0);
    let spawn_z = data
        .get("SpawnZ")
        .and_then(NbtTag::as_i32_lossy)
        .unwrap_or(0);
    let game_type = data
        .get("GameType")
        .and_then(NbtTag::as_i32_lossy)
        .unwrap_or(0);
    // Matches WorldInfo.java lines 86-91: `hasKey("DayTime", 99)` falls back to `Time`.
    let day_time = data
        .get("DayTime")
        .and_then(NbtTag::as_i64_lossy)
        .or_else(|| data.get("Time").and_then(NbtTag::as_i64_lossy))
        .unwrap_or(0);

    Ok(LevelDat {
        level_name,
        seed,
        spawn_x,
        spawn_y,
        spawn_z,
        game_type,
        day_time,
    })
}

/// Decode a vanilla 1.8.9 Anvil chunk root NBT compound into a [`ChunkColumn`].
///
/// Matches `AnvilChunkLoader.readChunkFromNBT`:
/// - Reads `Level.xPos`, `Level.zPos`, optional `Level.Biomes` (256 bytes), and `Level.Sections`
/// - For each section: reads `Y` (`0..16`), `Blocks` (4096 bytes), optional `Add` (2048 nibble bytes),
///   `Data` (2048 metadata nibble bytes), `BlockLight` (2048 bytes), and `SkyLight` (2048 bytes)
/// - Packs every block state as `((block_id << 4) | meta)` where
///   `block_id = (add_nibble << 8) | (blocks[idx] as u8)`.
pub fn decode_anvil_chunk(root: &NbtCompound) -> Result<ChunkColumn, RegionError> {
    let level = root
        .get_compound("Level")
        .ok_or(RegionError::MissingTag("Level"))?;

    let x_pos = level
        .get_int("xPos")
        .ok_or(RegionError::MissingTag("xPos"))?;
    let z_pos = level
        .get_int("zPos")
        .ok_or(RegionError::MissingTag("zPos"))?;

    // Matches `AnvilChunkLoader.java:286`: missing `Sections` yields an empty chunk.
    let sections_list = level.get_list("Sections").unwrap_or(&[]);

    let mut col = ChunkColumn::new(ChunkPos::new(x_pos, z_pos));

    if let Some(biomes) = level.get_byte_array("Biomes") {
        if biomes.len() != BIOMES_LEN {
            return Err(RegionError::InvalidArrayLength {
                tag: "Biomes",
                expected: BIOMES_LEN,
                actual: biomes.len(),
            });
        }
        for (dst, &src) in col.biomes.iter_mut().zip(biomes.iter()) {
            *dst = src as u8;
        }
    }

    let mut any_section_missing_sky = false;

    for tag in sections_list {
        let sec_nbt = match tag {
            NbtTag::Compound(c) => c,
            _ => {
                return Err(RegionError::InvalidTagType {
                    tag: "Sections[]",
                    expected: "Compound",
                });
            }
        };

        let y_byte = sec_nbt
            .get_byte("Y")
            .ok_or(RegionError::MissingTag("Y"))?;
        if !(0..SECTIONS_PER_CHUNK as i8).contains(&y_byte) {
            return Err(RegionError::InvalidSectionY(y_byte));
        }
        let y_idx = y_byte as usize;

        let blocks = sec_nbt
            .get_byte_array("Blocks")
            .ok_or(RegionError::MissingTag("Blocks"))?;
        if blocks.len() != SECTION_VOLUME {
            return Err(RegionError::InvalidArrayLength {
                tag: "Blocks",
                expected: SECTION_VOLUME,
                actual: blocks.len(),
            });
        }

        let data = sec_nbt
            .get_byte_array("Data")
            .ok_or(RegionError::MissingTag("Data"))?;
        if data.len() != NIBBLE_LEN {
            return Err(RegionError::InvalidArrayLength {
                tag: "Data",
                expected: NIBBLE_LEN,
                actual: data.len(),
            });
        }

        let add = match sec_nbt.get_byte_array("Add") {
            Some(arr) => {
                if arr.len() != NIBBLE_LEN {
                    return Err(RegionError::InvalidArrayLength {
                        tag: "Add",
                        expected: NIBBLE_LEN,
                        actual: arr.len(),
                    });
                }
                Some(arr)
            }
            None => None,
        };

        let mut sec = ChunkSection::new_empty();

        // Both Anvil section arrays and ChunkSection use `(y << 8) | (z << 4) | x` indexing,
        // and both NibbleArray and ChunkSection pack even indices in the low nibble and odd
        // indices in the high nibble.
        for idx in 0..SECTION_VOLUME {
            let byte_idx = idx >> 1;
            let shift = (idx & 1) << 2;

            let block_low = (blocks[idx] as u8) as u16;
            let add_nibble = match add {
                Some(arr) => (((arr[byte_idx] as u8) >> shift) & 0x0F) as u16,
                None => 0,
            };
            let meta = (((data[byte_idx] as u8) >> shift) & 0x0F) as u16;

            let block_id = (add_nibble << 8) | block_low;
            sec.states[idx] = (block_id << 4) | meta;
        }

        if let Some(block_light) = sec_nbt.get_byte_array("BlockLight") {
            if block_light.len() != NIBBLE_LEN {
                return Err(RegionError::InvalidArrayLength {
                    tag: "BlockLight",
                    expected: NIBBLE_LEN,
                    actual: block_light.len(),
                });
            }
            for (dst, &src) in sec.block_light.iter_mut().zip(block_light.iter()) {
                *dst = src as u8;
            }
        }

        if let Some(sky_light) = sec_nbt.get_byte_array("SkyLight") {
            if sky_light.len() != NIBBLE_LEN {
                return Err(RegionError::InvalidArrayLength {
                    tag: "SkyLight",
                    expected: NIBBLE_LEN,
                    actual: sky_light.len(),
                });
            }
            for (dst, &src) in sec.sky_light.iter_mut().zip(sky_light.iter()) {
                *dst = src as u8;
            }
        } else {
            sec.sky_light.fill(0);
            any_section_missing_sky = true;
        }

        sec.recount_non_air();
        sec.dirty = true;
        col.sections[y_idx] = Some(sec);
    }

    if any_section_missing_sky {
        col.has_sky = false;
    }
    col.dirty = true;

    Ok(col)
}

/// Extracts all `Level.TileEntities` NBT compounds from a decoded Anvil chunk root.
pub fn extract_chunk_tile_entities(root: &NbtCompound) -> Vec<NbtCompound> {
    root.get_compound("Level")
        .and_then(|lvl| lvl.get_list("TileEntities"))
        .map(|list| {
            list.iter()
                .filter_map(|tag| match tag {
                    NbtTag::Compound(c) => Some(c.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Extracts all `Level.Entities` NBT compounds from a decoded Anvil chunk root.
pub fn extract_chunk_entities(root: &NbtCompound) -> Vec<NbtCompound> {
    root.get_compound("Level")
        .and_then(|lvl| lvl.get_list("Entities"))
        .map(|list| {
            list.iter()
                .filter_map(|tag| match tag {
                    NbtTag::Compound(c) => Some(c.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Load a vanilla 1.8.9 save directory's `level.dat` and all generated chunks within
/// `radius_chunks` (Chebyshev square `[spawn_cx - r ..= spawn_cx + r] x [spawn_cz - r ..= spawn_cz + r]`)
/// around the world's spawn point into a [`ClientWorld`].
///
/// Missing `.mca` region files or ungenerated chunk slots are skipped gracefully.
pub fn load_world_around_spawn(
    world_dir: &Path,
    radius_chunks: i32,
) -> Result<(LevelDat, ClientWorld), RegionError> {
    let level_dat = read_level_dat_from_world_dir(world_dir)?;
    let mut world = ClientWorld::new();

    if radius_chunks < 0 {
        return Ok((level_dat, world));
    }

    let region_dir = world_dir.join("region");
    let spawn_cx = level_dat.spawn_x >> 4;
    let spawn_cz = level_dat.spawn_z >> 4;

    let mut region_cache: HashMap<(i32, i32), Option<RegionFile>> = HashMap::new();

    for cz in (spawn_cz - radius_chunks)..=(spawn_cz + radius_chunks) {
        for cx in (spawn_cx - radius_chunks)..=(spawn_cx + radius_chunks) {
            let r_coords = region_coords(cx, cz);
            let region_opt = match region_cache.entry(r_coords) {
                std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let path = region_dir.join(region_filename(r_coords.0, r_coords.1));
                    let loaded = if path.is_file() {
                        Some(RegionFile::open(&path)?)
                    } else {
                        None
                    };
                    entry.insert(loaded)
                }
            };

            let Some(region) = region_opt.as_ref() else {
                continue;
            };

            let (lx, lz) = local_chunk_coords(cx, cz);
            if let Some(root_nbt) = region.read_chunk_nbt(lx, lz)? {
                let mut col = decode_anvil_chunk(&root_nbt)?;
                let cp = ChunkPos::new(cx, cz);
                col.pos = cp;
                world.chunks.insert(cp, col);
                world.dirty_chunks.insert(cp);
            }
        }
    }

    Ok((level_dat, world))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use valkyria_nbt::{NbtCompound, NbtTag, write_gzip_nbt};
    use valkyria_world::{ChunkSection, blocks};

    use super::*;

    fn set_nibble_i8(arr: &mut [i8], idx: usize, val: u8) {
        let byte_idx = idx >> 1;
        let cur = arr[byte_idx] as u8;
        let updated = if (idx & 1) == 0 {
            (cur & 0xF0) | (val & 0x0F)
        } else {
            (cur & 0x0F) | ((val & 0x0F) << 4)
        };
        arr[byte_idx] = updated as i8;
    }

    #[test]
    fn decode_anvil_chunk_with_add_meta_light_and_biomes() {
        let mut blocks_arr = vec![0i8; SECTION_VOLUME];
        let mut data_arr = vec![0i8; NIBBLE_LEN];
        let mut add_arr = vec![0i8; NIBBLE_LEN];
        let mut block_light = vec![0i8; NIBBLE_LEN];
        let mut sky_light = vec![0i8; NIBBLE_LEN];

        // Even x: stone with meta 3 (diorite: block_id=1, meta=3 -> state = 0x0013)
        let idx_even = ChunkSection::index(2, 4, 6);
        blocks_arr[idx_even] = 1;
        set_nibble_i8(&mut data_arr, idx_even, 3);
        set_nibble_i8(&mut block_light, idx_even, 11);
        set_nibble_i8(&mut sky_light, idx_even, 15);

        // Odd x: high block ID using Add nibble (add=2, low=0xA5 -> block_id=0x2A5=677, meta=14)
        let idx_odd = ChunkSection::index(3, 4, 6);
        blocks_arr[idx_odd] = 0xA5u8 as i8;
        set_nibble_i8(&mut add_arr, idx_odd, 0x02);
        set_nibble_i8(&mut data_arr, idx_odd, 14);
        set_nibble_i8(&mut block_light, idx_odd, 5);
        set_nibble_i8(&mut sky_light, idx_odd, 9);

        let mut sec_nbt = NbtCompound::new();
        sec_nbt.set_byte("Y", 4);
        sec_nbt.set_byte_array("Blocks", blocks_arr);
        sec_nbt.set_byte_array("Data", data_arr);
        sec_nbt.set_byte_array("Add", add_arr);
        sec_nbt.set_byte_array("BlockLight", block_light);
        sec_nbt.set_byte_array("SkyLight", sky_light);

        let mut biomes = vec![4i8; BIOMES_LEN]; // Forest
        biomes[(6 << 4) | 2] = 2; // Desert
        biomes[(15 << 4) | 15] = 129u8 as i8; // Sunflower Plains (high bit set)

        let mut level = NbtCompound::new();
        level.set_int("xPos", -7);
        level.set_int("zPos", 12);
        level.set_byte_array("Biomes", biomes);
        level.set_list("Sections", vec![NbtTag::Compound(sec_nbt)]);

        let mut root = NbtCompound::new();
        root.set_compound("Level", level);

        let col = decode_anvil_chunk(&root).unwrap();
        assert_eq!(col.pos, ChunkPos::new(-7, 12));
        assert!(col.has_sky);
        assert!(col.dirty);

        // Section Y=4 covers world Y=64..80 -> local y=4 is world y=68.
        assert_eq!(col.get_block(2, 68, 6), (1 << 4) | 3);
        assert_eq!(col.get_block(3, 68, 6), (0x2A5 << 4) | 14);
        assert_eq!(col.get_block(0, 0, 0), blocks::AIR);

        assert_eq!(col.get_block_light(2, 68, 6), 11);
        assert_eq!(col.get_block_light(3, 68, 6), 5);
        assert_eq!(col.get_sky_light(2, 68, 6), 15);
        assert_eq!(col.get_sky_light(3, 68, 6), 9);

        let sec4 = col.sections[4].as_ref().unwrap();
        assert_eq!(sec4.non_air_count, 2);
        assert!(sec4.dirty);

        assert_eq!(col.biomes[(6 << 4) | 2], 2);
        assert_eq!(col.biomes[(15 << 4) | 15], 129);
    }

    #[test]
    fn decode_anvil_chunk_validates_malformed_inputs() {
        let empty = NbtCompound::new();
        assert!(matches!(
            decode_anvil_chunk(&empty),
            Err(RegionError::MissingTag("Level"))
        ));

        let mut sec_bad_y = NbtCompound::new();
        sec_bad_y.set_byte("Y", 16);
        sec_bad_y.set_byte_array("Blocks", vec![0i8; SECTION_VOLUME]);
        sec_bad_y.set_byte_array("Data", vec![0i8; NIBBLE_LEN]);

        let mut level = NbtCompound::new();
        level.set_int("xPos", 0);
        level.set_int("zPos", 0);
        level.set_list("Sections", vec![NbtTag::Compound(sec_bad_y)]);

        let mut root = NbtCompound::new();
        root.set_compound("Level", level);
        assert!(matches!(
            decode_anvil_chunk(&root),
            Err(RegionError::InvalidSectionY(16))
        ));
    }

    #[test]
    fn parse_and_read_synthetic_level_dat() {
        let mut data = NbtCompound::new();
        data.set_string("LevelName", "Valkyria Test");
        data.set_long("RandomSeed", 189);
        data.set_int("SpawnX", -48);
        data.set_int("SpawnY", 72);
        data.set_int("SpawnZ", 96);
        data.set_int("GameType", 1);
        data.set_long("DayTime", 6000);

        let mut root = NbtCompound::new();
        root.set_compound("Data", data);

        let mut gz_bytes = Vec::new();
        write_gzip_nbt(&mut gz_bytes, &root).unwrap();

        let tmp_path = std::env::temp_dir().join("valkyria_region_test_level.dat");
        std::fs::write(&tmp_path, &gz_bytes).unwrap();
        let parsed = read_level_dat(&tmp_path).unwrap();
        let _ = std::fs::remove_file(&tmp_path);

        assert_eq!(
            parsed,
            LevelDat {
                level_name: "Valkyria Test".to_owned(),
                seed: 189,
                spawn_x: -48,
                spawn_y: 72,
                spawn_z: 96,
                game_type: 1,
                day_time: 6000,
            }
        );
    }

    #[test]
    fn decode_anvil_chunk_handles_missing_optional_arrays_and_day_time_fallback() {
        let mut blocks_arr = vec![0i8; SECTION_VOLUME];
        blocks_arr[ChunkSection::index(0, 0, 0)] = 87; // Netherrack

        let mut sec_nbt = NbtCompound::new();
        sec_nbt.set_byte("Y", 0);
        sec_nbt.set_byte_array("Blocks", blocks_arr);
        sec_nbt.set_byte_array("Data", vec![0i8; NIBBLE_LEN]);
        // Omit Add, BlockLight, SkyLight

        let mut level = NbtCompound::new();
        level.set_int("xPos", 1);
        level.set_int("zPos", -2);
        // Omit Biomes
        level.set_list("Sections", vec![NbtTag::Compound(sec_nbt)]);

        let mut root = NbtCompound::new();
        root.set_compound("Level", level);

        let col = decode_anvil_chunk(&root).unwrap();
        assert_eq!(col.get_block(0, 0, 0), 87 << 4);
        assert!(!col.has_sky);
        assert_eq!(col.get_sky_light(0, 0, 0), 0);
        assert_eq!(col.get_block_light(0, 0, 0), 0);
        assert_eq!(col.biomes[0], 1); // Default Plains

        // level.dat without DayTime should fall back to Time
        let mut data = NbtCompound::new();
        data.set_string("LevelName", "Fallback");
        data.set_long("RandomSeed", 42);
        data.set_int("SpawnX", 0);
        data.set_int("SpawnY", 64);
        data.set_int("SpawnZ", 0);
        data.set_long("Time", 12345);
        let mut ld_root = NbtCompound::new();
        ld_root.set_compound("Data", data);
        let parsed = parse_level_dat(&ld_root).unwrap();
        assert_eq!(parsed.day_time, 12345);
    }

    #[test]
    fn loads_real_vanilla_189_valkyria_world_if_present() {
        let world_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join(".local")
            .join("test_server")
            .join("valkyria_world");

        if !world_dir.join("level.dat").is_file() {
            eprintln!(
                "Skipping real vanilla 1.8.9 world test: {} not present",
                world_dir.display()
            );
            return;
        }

        let level_dat = read_level_dat(&world_dir.join("level.dat")).unwrap();
        assert_eq!(level_dat.seed, 189, "expected vanilla test world seed 189");
        assert!(!level_dat.level_name.is_empty());

        let (loaded_level, world) = load_world_around_spawn(&world_dir, 6).unwrap();
        assert_eq!(loaded_level, level_dat);
        assert!(
            world.chunks.len() >= 24,
            "expected dozens of real .mca chunks around spawn, loaded {}",
            world.chunks.len()
        );

        let mut total_non_air_blocks: usize = 0;
        let mut saw_bedrock = false;
        let mut saw_stone = false;
        let mut saw_surface_grass_or_dirt = false;
        let mut saw_full_skylight = false;
        let mut saw_dark_underground = false;

        for col in world.chunks.values() {
            assert!(col.has_sky);
            for sec in col.sections.iter().flatten() {
                total_non_air_blocks += sec.non_air_count as usize;
            }
            if blocks::block_id(col.get_block(8, 0, 8)) == 7 {
                saw_bedrock = true;
            }
            for y in 1..60 {
                let id = blocks::block_id(col.get_block(8, y, 8));
                if id == 1 {
                    saw_stone = true;
                }
                if col.get_sky_light(8, y, 8) == 0 {
                    saw_dark_underground = true;
                }
            }
            for y in 60..120 {
                let id = blocks::block_id(col.get_block(8, y, 8));
                if id == 2 || id == 3 {
                    saw_surface_grass_or_dirt = true;
                }
                if id == 0 && col.get_sky_light(8, y, 8) == 15 {
                    saw_full_skylight = true;
                }
            }
        }

        assert!(
            total_non_air_blocks > 100_000,
            "expected substantial real terrain blocks, got {total_non_air_blocks}"
        );
        assert!(saw_bedrock, "expected bedrock at y=0 in vanilla terrain");
        assert!(saw_stone, "expected stone underground in vanilla terrain");
        assert!(
            saw_surface_grass_or_dirt,
            "expected grass/dirt near surface in vanilla terrain"
        );
        assert!(
            saw_full_skylight,
            "expected skylight=15 in open air above terrain"
        );
        assert!(
            saw_dark_underground,
            "expected skylight=0 underground in vanilla terrain"
        );
        eprintln!(
            "Loaded real vanilla 1.8.9 world '{}' (seed={}, spawn=({}, {}, {}), game_type={}, day_time={}): {} chunks, {} non-air blocks",
            level_dat.level_name,
            level_dat.seed,
            level_dat.spawn_x,
            level_dat.spawn_y,
            level_dat.spawn_z,
            level_dat.game_type,
            level_dat.day_time,
            world.chunks.len(),
            total_non_air_blocks
        );
    }
}
