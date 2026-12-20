//! Native Rust 1.8.9 Singleplayer World Persistence, Settings (`options.txt`),
//! Resource Pack discovery, and Anvil `.mca` / `OverworldGenerator` chunk provider.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use valkyria_assets::RgbaTexture;
use valkyria_assets::reload_snapshot::load_pack_icon_png;
use valkyria_assets::resource_packs::discover_resource_packs;
use valkyria_core::ChunkPos;
use valkyria_nbt::NbtCompound;
use valkyria_region::anvil_writer::{
    LevelDatExtras, generator_version_for_name, save_level_dat_with_patch, save_world_chunks,
};
use valkyria_region::{
    LevelDat, RegionError, RegionFile, decode_anvil_chunk, parse_level_dat,
    read_level_dat_nbt_from_world_dir, region_coords, region_filename,
};
use valkyria_server::{ChunkColumnData, ChunkProvider, ChunkSectionData};
use valkyria_settings::VanillaOptions;
use valkyria_ui::resource_pack_and_lang_screens::ResourcePackEntryUi;
use valkyria_ui::world_and_server_screens::{SavedWorldEntry, WorldGameMode};
use valkyria_world::ChunkColumn;
use valkyria_world::worldgen::{
    FlatGeneratorInfo, OverworldGenerator, OverworldWorldType, generate_bonus_chest,
    generate_debug_chunk, generate_flat_chunk, parse_flat_preset,
};

/// Default vanilla 1.8.9 Classic Superflat preset (`FlatGeneratorInfo.getDefaultFlatGenerator`).
pub const DEFAULT_FLAT_PRESET: &str = "3;minecraft:bedrock,2*minecraft:dirt,minecraft:grass;1";

/// Keep a saved scale, including Auto. A new VALK installation starts at Normal.
pub fn load_or_init_options() -> VanillaOptions {
    options_at(&crate::paths().options)
}

fn options_at(path: &Path) -> VanillaOptions {
    if path.is_file() {
        match VanillaOptions::load_file(path) {
            Ok(opts) => {
                log::info!(
                    "Loaded options.txt (FOV {:.0}°, sens {:.2}, RD {})",
                    opts.fov_degrees(),
                    opts.mouse_sensitivity,
                    opts.render_distance
                );
                return opts;
            }
            Err(e) => log::warn!("Failed to read options.txt (using defaults): {}", e),
        }
    }
    let mut opts = VanillaOptions::default();
    opts.gui_scale = 2;
    let (rec_rd, rec_fancy) = valkyria_render::hardware::recommended_first_run_video_defaults();
    opts.render_distance = rec_rd;
    opts.fancy_graphics = rec_fancy;
    opts
}

#[test]
fn new_options_start_at_normal_and_existing_scales_are_untouched() {
    let dir = std::env::temp_dir().join(format!("valk-scale-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let path = dir.join("options.txt");
    assert_eq!(options_at(&path).gui_scale, 2);
    assert!(!path.exists());
    for scale in [0, 1, 2, 3] {
        let contents = format!("guiScale:{scale}\n");
        fs::write(&path, &contents).unwrap();
        assert_eq!(options_at(&path).gui_scale, scale);
        assert_eq!(fs::read_to_string(&path).unwrap(), contents);
    }
    fs::remove_file(path).unwrap();
    fs::remove_dir(dir).unwrap();
}

/// Persist vanilla 1.8.9 `options.txt` to disk.
pub fn save_options(opts: &VanillaOptions) {
    let options = &crate::paths().options;
    if crate::paths::newer_options(options) {
        log::warn!("Leaving versioned Minecraft options untouched: {:?}", options);
        return;
    }
    if let Err(e) = opts.save_file(options) {
        log::warn!("Failed to save options.txt: {}", e);
    }
}

/// Stable 64-bit FNV-1a key for keyed 2D UI icons (`pack.png` thumbnails & server favicons).
pub fn ui_icon_key(tag: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in tag.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Discover all valid 1.8.9 resource packs in `resourcepacks/`, decoding each pack's real
/// `pack.png` icon when present (packs without `pack.png` leave `icon_key = None` and render
/// vanilla `assets/minecraft/textures/misc/unknown_pack.png`).
pub fn load_available_resource_packs() -> Vec<(ResourcePackEntryUi, Option<(u64, RgbaTexture)>)> {
    let dir = &crate::paths().packs;
    let _ = fs::create_dir_all(dir);
    discover_resource_packs(dir)
        .into_iter()
        .map(|meta| {
            let icon = load_pack_icon_png(&meta.path).map(|tex| {
                let key = ui_icon_key(&format!("pack:{}", meta.name));
                (key, tex)
            });
            let icon_key = icon.as_ref().map(|(k, _)| *k);
            let entry = ResourcePackEntryUi {
                id: meta.name.clone(),
                name: meta.name,
                description: meta.description,
                pack_format: meta.pack_format,
                is_default: false,
                icon_key,
            };
            (entry, icon)
        })
        .collect()
}

/// Discovered singleplayer world record combining UI metadata and exact `level.dat` parameters.
#[derive(Debug, Clone)]
pub struct DiscoveredWorld {
    pub entry: SavedWorldEntry,
    pub seed: i64,
    pub superflat: bool,
    pub generator_name: String,
    pub generator_options: String,
    pub map_features: bool,
    pub last_played_ms: i64,
    pub world_dir: PathBuf,
}

/// Converts Unix epoch days (1970-01-01 = 0) into proleptic Gregorian `(year, month, day)`.
/// Uses Howard Hinnant's exact civil-from-days algorithm (zero external date crates).
pub(crate) fn civil_from_unix_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let year = y + i64::from(m <= 2);
    (year, m as u32, d as u32)
}

/// Formats a `level.dat` `LastPlayed` Unix epoch millisecond timestamp matching vanilla 1.8.9
/// `GuiSelectWorld`'s compact `M/d/yy h:mm AM/PM` display (e.g., `"12/9/26 12:30 AM"`).
pub fn format_last_played_ms(last_played_ms: i64) -> String {
    if last_played_ms <= 0 {
        return "Unknown".to_owned();
    }
    let total_secs = last_played_ms.div_euclid(1000);
    let days = total_secs.div_euclid(86_400);
    let secs_of_day = total_secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_unix_days(days);
    let hour24 = (secs_of_day / 3600) as u32;
    let minute = ((secs_of_day % 3600) / 60) as u32;
    let (hour12, ampm) = match hour24 {
        0 => (12, "AM"),
        1..=11 => (hour24, "AM"),
        12 => (12, "PM"),
        _ => (hour24 - 12, "PM"),
    };
    let yy = year.rem_euclid(100);
    format!("{month}/{day}/{yy:02} {hour12}:{minute:02} {ampm}")
}

/// Reads extra vanilla 1.8.9 `level.dat` `Data` fields (`generatorName`, `generatorOptions`,
/// `allowCommands`, `hardcore`, `MapFeatures`, `LastPlayed`) directly from the GZip NBT file.
fn read_level_dat_extras(level_dat_path: &Path, data: &NbtCompound) -> (String, String, Option<bool>, bool, bool, i64) {
    let fallback_mtime_ms = fs::metadata(level_dat_path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let gen_name = data
        .get_string("generatorName")
        .unwrap_or("default")
        .to_owned();
    let gen_opts = data
        .get_string("generatorOptions")
        .unwrap_or("")
        .to_owned();
    let allow_commands = data.get_bool("allowCommands");
    let hardcore = data.get_bool("hardcore").unwrap_or(false);
    let map_features = data.get_bool("MapFeatures").unwrap_or(true);
    let last_played_ms = data
        .get_long("LastPlayed")
        .filter(|&ts| ts > 0)
        .unwrap_or(fallback_mtime_ms);
    (
        gen_name,
        gen_opts,
        allow_commands,
        hardcore,
        map_features,
        last_played_ms,
    )
}

/// Scan `saves/*/level.dat` on disk and return all saved singleplayer worlds sorted by
/// `LastPlayed` descending (exact vanilla `GuiSelectWorld` / `SaveFormatComparator.compareTo`).
/// Never fabricates fake worlds when `saves/` is empty.
pub fn discover_saved_worlds() -> Vec<DiscoveredWorld> {
    discover_worlds_in(&crate::paths().saves)
}

fn compatible_world(data: &NbtCompound) -> bool {
    // Pre-DataVersion Anvil saves only. Newer chunk formats must never be resaved as 1.8.9.
    !data.contains_key("DataVersion")
        && !data.contains_key("Version")
        && data.get_int("version").is_none_or(|v| v == valkyria_region::anvil_writer::ANVIL_LEVEL_VERSION)
}

pub(crate) fn discover_worlds_in(saves_dir: &Path) -> Vec<DiscoveredWorld> {
    let _ = fs::create_dir_all(saves_dir);
    let mut out = Vec::new();

    if let Ok(entries) = fs::read_dir(saves_dir) {
        for dir_ent in entries.flatten() {
            let path = dir_ent.path();
            if !dir_ent.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let level_dat_path = path.join("level.dat");
            if !level_dat_path.is_file() && !path.join("level.dat_old").is_file() {
                continue;
            }
            let folder_name = path
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("world")
                .to_owned();
            if let Ok(root) = read_level_dat_nbt_from_world_dir(&path)
                && let Some(data) = root.get_compound("Data")
                && compatible_world(data)
                && let Ok(level) = parse_level_dat(&root)
            {
                let (
                    generator_name,
                    generator_options,
                    allow_commands,
                    hardcore,
                    map_features,
                    last_played_ms,
                ) = read_level_dat_extras(&level_dat_path, data);
                let gamemode = if hardcore {
                    WorldGameMode::Hardcore
                } else {
                    match level.game_type {
                        1 => WorldGameMode::Creative,
                        2 => WorldGameMode::Adventure,
                        3 => WorldGameMode::Spectator,
                        _ => WorldGameMode::Survival,
                    }
                };
                let is_flat = generator_name.eq_ignore_ascii_case("flat");
                let cheats_enabled = allow_commands.unwrap_or(level.game_type == 1) && !hardcore;
                out.push(DiscoveredWorld {
                    entry: SavedWorldEntry {
                        world_name: level.level_name,
                        folder_name,
                        last_played: format_last_played_ms(last_played_ms),
                        gamemode,
                        cheats_enabled,
                        requires_conversion: false,
                        version: Some("1.8.9".to_owned()),
                    },
                    seed: level.seed,
                    superflat: is_flat,
                    generator_name,
                    generator_options,
                    map_features,
                    last_played_ms,
                    world_dir: path,
                });
            }
        }
    }

    out.sort_by(|a, b| {
        b.last_played_ms
            .cmp(&a.last_played_ms)
            .then_with(|| a.entry.world_name.cmp(&b.entry.world_name))
    });
    out
}

/// Persist a newly created world's `level.dat` (including `MapFeatures`, `Difficulty`,
/// `DifficultyLocked`) and initial 3×3 spawn region `.mca` (plus optional Bonus Chest) on disk!
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn ensure_world_on_disk_ex(
    world_dir: &Path,
    world_name: &str,
    seed: i64,
    gamemode: u8,
    superflat: bool,
    generator_name: &str,
    generator_options: &str,
    allow_commands: bool,
    hardcore: bool,
) {
    ensure_world_on_disk_full(
        world_dir,
        world_name,
        seed,
        gamemode,
        superflat,
        generator_name,
        generator_options,
        allow_commands,
        hardcore,
        true,
        false,
    ).unwrap();
}

/// Full vanilla 1.8.9 new-world creation helper writing `MapFeatures`, Hardcore `Difficulty=3` /
/// `DifficultyLocked=true`, and generating the vanilla Bonus Chest when `bonus_chest` is checked.
#[allow(clippy::too_many_arguments)]
pub fn ensure_world_on_disk_full(
    world_dir: &Path,
    world_name: &str,
    seed: i64,
    gamemode: u8,
    superflat: bool,
    generator_name: &str,
    generator_options: &str,
    allow_commands: bool,
    hardcore: bool,
    generate_structures: bool,
    bonus_chest: bool,
) -> Result<(), RegionError> {
    fs::create_dir_all(world_dir)?;
    let level_path = world_dir.join("level.dat");
    if level_path.try_exists()? || world_dir.join("level.dat_old").try_exists()? {
        // Never regenerate spawn or reset the seed of a world recovered from its backup.
        let root = read_level_dat_nbt_from_world_dir(world_dir)?;
        if !root.get_compound("Data").is_some_and(compatible_world) {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData,
                "This world is incompatible with 1.8.9. Open it with its original version.").into());
        }
        parse_level_dat(&root)?;
        return Ok(());
    }

    let preset_str = if generator_options.trim().is_empty() {
        DEFAULT_FLAT_PRESET
    } else {
        generator_options.trim()
    };
    let is_debug = generator_name.eq_ignore_ascii_case("debug_all_block_states");
    let flat_info = parse_flat_preset(preset_str);
    let ov = OverworldGenerator::new_with_options(
        seed,
        OverworldWorldType::from_level_type(generator_name),
        generator_options,
        generate_structures,
    );
    let spawn = if is_debug {
        [0, 62, 0]
    } else if superflat {
        let top_y = flat_info.total_height().clamp(1, 250) as i32;
        [0, top_y + 1, 0]
    } else {
        ov.find_spawn_point()
    };
    let level = LevelDat {
        level_name: world_name.to_owned(),
        seed,
        spawn_x: spawn[0],
        spawn_y: spawn[1],
        spawn_z: spawn[2],
        game_type: gamemode as i32,
        day_time: 1000,
    };
    let extras = LevelDatExtras {
        map_features: generate_structures,
        difficulty: if hardcore { 3 } else { 2 },
        difficulty_locked: hardcore,
        ..LevelDatExtras::default()
    };
    let gen_name = if superflat {
        "flat"
    } else if generator_name.trim().is_empty() {
        "default"
    } else {
        generator_name.trim()
    };
    save_level_dat_with_patch(&level_path, &level, Some(&extras), None, None, |data| {
        data.set_string("generatorName", gen_name);
        data.set_int("generatorVersion", generator_version_for_name(gen_name));
        data.set_string("generatorOptions", generator_options.trim());
        data.set_bool("allowCommands", allow_commands && !hardcore);
        data.set_bool("hardcore", hardcore);
        data.set_bool("BonusChest", bonus_chest);
    })?;

    let spawn_cx = spawn[0].div_euclid(16);
    let spawn_cz = spawn[2].div_euclid(16);
    let mut init_chunks: Vec<(ChunkPos, ChunkColumn)> = Vec::new();
    for cx in (spawn_cx - 1)..=(spawn_cx + 1) {
        for cz in (spawn_cz - 1)..=(spawn_cz + 1) {
            let mut col = if is_debug {
                generate_debug_chunk(cx, cz)
            } else if superflat {
                generate_flat_chunk(&flat_info, cx, cz)
            } else {
                ov.generate_chunk(cx, cz)
            };
            if bonus_chest && cx == spawn_cx && cz == spawn_cz {
                if let Some((bx, by, bz)) =
                    generate_bonus_chest(&mut col, seed, spawn[0], spawn[2])
                {
                    log::info!(
                        "Generated vanilla Bonus Chest at ({}, {}, {}) for '{}'",
                        bx,
                        by,
                        bz,
                        world_name
                    );
                }
            }
            init_chunks.push((ChunkPos::new(cx, cz), col));
        }
    }
    let refs: Vec<(ChunkPos, &ChunkColumn)> =
        init_chunks.iter().map(|(p, c)| (*p, c)).collect();
    let count = save_world_chunks(world_dir, refs)?;
    log::info!("Saved {count} initial Anvil chunks to {world_dir:?}");
    Ok(())
}


/// Safely delete a saved world folder inside `saves/`.
pub fn delete_world_folder(world_dir: &Path) {
    if world_dir.parent() == Some(crate::paths().saves.as_path())
        && world_dir.file_name().is_some()
        && world_dir.symlink_metadata().is_ok_and(|m| m.is_dir() && !m.is_symlink())
    {
        if let Err(e) = fs::remove_dir_all(world_dir) {
            log::warn!("Failed to delete world {:?}: {}", world_dir, e);
        } else {
            log::info!("Deleted world directory {:?}", world_dir);
        }
    }
}

/// Persistent chunk provider bridging disk `.mca` Anvil regions + `OverworldGenerator` / Superflat
/// / Debug worldgen straight into `IntegratedServer::start_with_provider`.
pub struct PersistentSingleplayerProvider {
    world_dir: PathBuf,
    overworld: OverworldGenerator,
    superflat: bool,
    debug_world: bool,
    flat_info: FlatGeneratorInfo,
    region_cache: Mutex<HashMap<(i32, i32), Option<RegionFile>>>,
}

impl PersistentSingleplayerProvider {
    #[allow(dead_code)]
    pub fn new(world_dir: PathBuf, seed: i64, superflat: bool) -> Self {
        Self::new_with_options(world_dir, seed, superflat, "")
    }

    #[allow(dead_code)]
    pub fn new_with_options(
        world_dir: PathBuf,
        seed: i64,
        superflat: bool,
        generator_options: &str,
    ) -> Self {
        Self::new_full(
            world_dir,
            seed,
            superflat,
            if superflat { "flat" } else { "default" },
            generator_options,
            true,
        )
    }

    pub fn new_full(
        world_dir: PathBuf,
        seed: i64,
        superflat: bool,
        world_type: &str,
        generator_options: &str,
        map_features: bool,
    ) -> Self {
        let preset_str = if generator_options.trim().is_empty() {
            DEFAULT_FLAT_PRESET
        } else {
            generator_options.trim()
        };
        let debug_world = world_type.eq_ignore_ascii_case("debug_all_block_states");
        let is_flat = superflat || world_type.eq_ignore_ascii_case("flat");
        Self {
            world_dir,
            overworld: OverworldGenerator::new_with_options(
                seed,
                OverworldWorldType::from_level_type(world_type),
                generator_options,
                map_features,
            ),
            superflat: is_flat,
            debug_world,
            flat_info: parse_flat_preset(preset_str),
            region_cache: Mutex::new(HashMap::new()),
        }
    }

    fn load_disk_chunk(&self, cx: i32, cz: i32) -> Option<ChunkColumn> {
        let (rx, rz) = region_coords(cx, cz);
        let mut cache = self.region_cache.lock().ok()?;
        let reg_opt = cache.entry((rx, rz)).or_insert_with(|| {
            let path = self.world_dir.join("region").join(region_filename(rx, rz));
            RegionFile::open(&path).ok()
        });
        let reg = reg_opt.as_mut()?;
        let (lx, lz) = valkyria_region::local_chunk_coords(cx, cz);
        let nbt = reg.read_chunk_nbt(lx, lz).ok()??;
        decode_anvil_chunk(&nbt).ok()
    }
}

impl ChunkProvider for PersistentSingleplayerProvider {
    fn overworld_generator(&self) -> Option<&OverworldGenerator> {
        (!self.superflat && !self.debug_world).then_some(&self.overworld)
    }

    fn generate_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumnData {
        self.generate_chunk_with_flower_pots(chunk_x, chunk_z).0
    }

    fn generate_chunk_with_flower_pots(
        &self,
        chunk_x: i32,
        chunk_z: i32,
    ) -> (ChunkColumnData, Vec<([u8; 3], (u16, u8))>) {
        let mut col = self.load_disk_chunk(chunk_x, chunk_z).unwrap_or_else(|| {
            if self.debug_world {
                generate_debug_chunk(chunk_x, chunk_z)
            } else if self.superflat {
                generate_flat_chunk(&self.flat_info, chunk_x, chunk_z)
            } else {
                self.overworld.generate_chunk(chunk_x, chunk_z)
            }
        });
        let sections = std::array::from_fn(|y| {
            col.sections[y].take().map(|sec| ChunkSectionData {
                states: sec.states,
                block_light: sec.block_light,
                sky_light: sec.sky_light,
                non_air_count: sec.non_air_count,
            })
        });
        let data = ChunkColumnData {
            chunk_x,
            chunk_z,
            sections,
            biomes: col.biomes,
        };
        (data, col.flower_pots.into_iter().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_worlds_are_not_eligible_for_legacy_writes() {
        let mut data = NbtCompound::default();
        data.set_int("version", 19133);
        assert!(compatible_world(&data));
        data.set_int("DataVersion", 4000);
        assert!(!compatible_world(&data));
        let mut newer = NbtCompound::default();
        newer.set_compound("Version", NbtCompound::default());
        assert!(!compatible_world(&newer));
    }

    #[test]
    fn backup_world_keeps_metadata_and_is_never_reinitialized() {
        let saves = std::env::temp_dir().join(format!("valk_backup_scan_{}", std::process::id()));
        fs::create_dir(&saves).unwrap();
        let dir = saves.join("only");
        let primary = dir.join("level.dat");
        let backup = dir.join("level.dat_old");
        ensure_world_on_disk_ex(&dir, "Recovered", 123, 0, true, "flat", DEFAULT_FLAT_PRESET, false, true);
        fs::rename(&primary, &backup).unwrap();
        let before = fs::read(&backup).unwrap();
        let worlds = discover_worlds_in(&saves);
        assert_eq!(worlds.len(), 1);
        assert!(worlds[0].superflat);
        assert_eq!(worlds[0].seed, 123);
        assert_eq!(worlds[0].generator_options, DEFAULT_FLAT_PRESET);
        ensure_world_on_disk_ex(&dir, "New", 900, 0, false, "default", "", false, false);
        assert!(!primary.exists());
        fs::write(&primary, b"broken").unwrap();
        assert_eq!(discover_worlds_in(&saves)[0].entry.world_name, "Recovered");
        assert_eq!(fs::read(&backup).unwrap(), before);
        fs::remove_dir_all(&saves).unwrap();
    }

    #[test]
    fn level_dat_extras_round_trip_superflat_hardcore_and_custom_preset() {
        let dir = std::env::temp_dir().join(format!(
            "valkyria_wave3_world_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let custom_preset = "3;minecraft:bedrock,5*minecraft:stone,minecraft:grass;1";
        ensure_world_on_disk_ex(
            &dir,
            "Wave3 Flat Test",
            12345,
            0,
            true,
            "flat",
            custom_preset,
            false,
            true,
        );
        let level_path = dir.join("level.dat");
        assert!(level_path.is_file());
        let (gen_name, gen_opts, allow_cmds, hardcore, map_features, last_played_ms) =
            read_level_dat_extras(&level_path, read_level_dat_nbt_from_world_dir(&dir).unwrap().get_compound("Data").unwrap());
        assert_eq!(gen_name, "flat");
        assert_eq!(gen_opts, custom_preset);
        assert_eq!(allow_cmds, Some(false));
        assert!(hardcore);
        assert!(map_features);
        assert!(last_played_ms > 0);

        let provider = PersistentSingleplayerProvider::new_with_options(
            dir.clone(),
            12345,
            true,
            custom_preset,
        );
        let chunk = provider.generate_chunk(4, 4);
        let sec0 = chunk.sections[0].as_ref().expect("section 0");
        // Layer 0 = bedrock (7), layers 1..=5 = stone (1), layer 6 = grass (2)
        assert_eq!(sec0.states[0] >> 4, 7);
        assert_eq!(sec0.states[1 * 256] >> 4, 1);
        assert_eq!(sec0.states[6 * 256] >> 4, 2);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wave6c2_hardcore_world_writes_difficulty_3_locked_map_features_and_bonus_chest() {
        let dir = std::env::temp_dir().join(format!(
            "valkyria_wave6c2_hardcore_bonus_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        ensure_world_on_disk_full(
            &dir,
            "Hardcore Bonus",
            2026_189,
            0,
            true,
            "flat",
            DEFAULT_FLAT_PRESET,
            true, // should be forced false by Hardcore
            true, // hardcore
            false, // generate_structures = false
            true,  // bonus_chest = true
        ).unwrap();

        let level_path = dir.join("level.dat");
        assert!(level_path.is_file());
        assert!(!dir.join("level.dat_old").exists(), "creation should write all metadata in one pass");
        let root = read_level_dat_nbt_from_world_dir(&dir).unwrap();
        let data = root.get_compound("Data").expect("Data compound");
        assert_eq!(data.get_byte("Difficulty"), Some(3));
        assert_eq!(data.get_bool("DifficultyLocked"), Some(true));
        assert_eq!(data.get_bool("MapFeatures"), Some(false));
        assert_eq!(data.get_bool("hardcore"), Some(true));
        assert_eq!(data.get_bool("allowCommands"), Some(false));
        assert_eq!(data.get_bool("BonusChest"), Some(true));

        // Verify Bonus Chest (`54`) was placed in the persisted spawn chunk `(0, 0)`.
        let provider = PersistentSingleplayerProvider::new_with_options(
            dir.clone(),
            2026_189,
            true,
            DEFAULT_FLAT_PRESET,
        );
        let chunk = provider.generate_chunk(0, 0);
        let sec0 = chunk.sections[0].as_ref().expect("section 0");
        let has_chest = sec0.states.iter().any(|&st| (st >> 4) == 54);
        assert!(has_chest, "expected bonus chest (block 54) in spawn chunk");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn wave6c2_last_played_timestamp_format_and_descending_sort() {
        assert_eq!(format_last_played_ms(0), "Unknown");
        // 2023-11-14 22:13:20 UTC = 1_700_000_000_000 ms
        assert_eq!(format_last_played_ms(1_700_000_000_000), "11/14/23 10:13 PM");
        // 1970-01-01 00:05:00 UTC = 300_000 ms
        assert_eq!(format_last_played_ms(300_000), "1/1/70 12:05 AM");

        // Verify civil_from_unix_days for key holiday dates used by holiday_splash_override
        // 2026-12-24 -> days since 1970-01-01 = 20446
        assert_eq!(civil_from_unix_days(20_446), (2025, 12, 24));
        assert_eq!(civil_from_unix_days(20_811), (2026, 12, 24));
    }
}
