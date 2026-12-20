//! Overworld generation settings and level types.

use super::DEFAULT_SEA_LEVEL;
use valkyria_core::biomes::ids::HELL;

/// Exact default `ChunkProviderSettings` constants from Minecraft 1.8.9 `ChunkProviderSettings.java`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChunkProviderSettings {
    pub coordinate_scale: f32,
    pub height_scale: f32,
    pub upper_limit_scale: f32,
    pub lower_limit_scale: f32,
    pub depth_noise_scale_x: f32,
    pub depth_noise_scale_z: f32,
    pub depth_noise_scale_exponent: f32,
    pub main_noise_scale_x: f32,
    pub main_noise_scale_y: f32,
    pub main_noise_scale_z: f32,
    pub base_size: f32,
    pub stretch_y: f32,
    pub biome_depth_weight: f32,
    pub biome_depth_offset: f32,
    pub biome_scale_weight: f32,
    pub biome_scale_offset: f32,
    pub sea_level: usize,
    // Exact vanilla 1.8.9 feature, structure, lake, ocean, and biome-scale toggles (`ChunkProviderSettings.java:34-50`):
    pub use_caves: bool,
    pub use_dungeons: bool,
    pub dungeon_chance: i32,
    pub use_strongholds: bool,
    pub use_villages: bool,
    pub use_mineshafts: bool,
    pub use_temples: bool,
    pub use_monuments: bool,
    pub use_ravines: bool,
    pub use_water_lakes: bool,
    pub water_lake_chance: i32,
    pub use_lava_lakes: bool,
    pub lava_lake_chance: i32,
    pub use_lava_oceans: bool,
    pub fixed_biome: i32,
    pub biome_size: i32,
    pub river_size: i32,
    // Exact vanilla 1.8.9 ore generation parameters:
    pub dirt_size: usize,
    pub dirt_count: usize,
    pub dirt_min_height: i32,
    pub dirt_max_height: i32,
    pub gravel_size: usize,
    pub gravel_count: usize,
    pub gravel_min_height: i32,
    pub gravel_max_height: i32,
    pub granite_size: usize,
    pub granite_count: usize,
    pub granite_min_height: i32,
    pub granite_max_height: i32,
    pub diorite_size: usize,
    pub diorite_count: usize,
    pub diorite_min_height: i32,
    pub diorite_max_height: i32,
    pub andesite_size: usize,
    pub andesite_count: usize,
    pub andesite_min_height: i32,
    pub andesite_max_height: i32,
    pub coal_size: usize,
    pub coal_count: usize,
    pub coal_min_height: i32,
    pub coal_max_height: i32,
    pub iron_size: usize,
    pub iron_count: usize,
    pub iron_min_height: i32,
    pub iron_max_height: i32,
    pub gold_size: usize,
    pub gold_count: usize,
    pub gold_min_height: i32,
    pub gold_max_height: i32,
    pub redstone_size: usize,
    pub redstone_count: usize,
    pub redstone_min_height: i32,
    pub redstone_max_height: i32,
    pub diamond_size: usize,
    pub diamond_count: usize,
    pub diamond_min_height: i32,
    pub diamond_max_height: i32,
    pub lapis_size: usize,
    pub lapis_count: usize,
    pub lapis_center_height: i32,
    pub lapis_spread: i32,
}

impl Default for ChunkProviderSettings {
    fn default() -> Self {
        Self::vanilla_189()
    }
}

impl ChunkProviderSettings {
    pub const fn vanilla_189() -> Self {
        Self {
            coordinate_scale: 684.412,
            height_scale: 684.412,
            upper_limit_scale: 512.0,
            lower_limit_scale: 512.0,
            depth_noise_scale_x: 200.0,
            depth_noise_scale_z: 200.0,
            depth_noise_scale_exponent: 0.5,
            main_noise_scale_x: 80.0,
            main_noise_scale_y: 160.0,
            main_noise_scale_z: 80.0,
            base_size: 8.5,
            stretch_y: 12.0,
            biome_depth_weight: 1.0,
            biome_depth_offset: 0.0,
            biome_scale_weight: 1.0,
            biome_scale_offset: 0.0,
            sea_level: DEFAULT_SEA_LEVEL,
            use_caves: true,
            use_dungeons: true,
            dungeon_chance: 8,
            use_strongholds: true,
            use_villages: true,
            use_mineshafts: true,
            use_temples: true,
            use_monuments: true,
            use_ravines: true,
            use_water_lakes: true,
            water_lake_chance: 4,
            use_lava_lakes: true,
            lava_lake_chance: 80,
            use_lava_oceans: false,
            fixed_biome: -1,
            biome_size: 4,
            river_size: 4,
            dirt_size: 33,
            dirt_count: 10,
            dirt_min_height: 0,
            dirt_max_height: 256,
            gravel_size: 33,
            gravel_count: 8,
            gravel_min_height: 0,
            gravel_max_height: 256,
            granite_size: 33,
            granite_count: 10,
            granite_min_height: 0,
            granite_max_height: 80,
            diorite_size: 33,
            diorite_count: 10,
            diorite_min_height: 0,
            diorite_max_height: 80,
            andesite_size: 33,
            andesite_count: 10,
            andesite_min_height: 0,
            andesite_max_height: 80,
            coal_size: 17,
            coal_count: 20,
            coal_min_height: 0,
            coal_max_height: 128,
            iron_size: 9,
            iron_count: 20,
            iron_min_height: 0,
            iron_max_height: 64,
            gold_size: 9,
            gold_count: 2,
            gold_min_height: 0,
            gold_max_height: 32,
            redstone_size: 8,
            redstone_count: 8,
            redstone_min_height: 0,
            redstone_max_height: 16,
            diamond_size: 8,
            diamond_count: 1,
            diamond_min_height: 0,
            diamond_max_height: 16,
            lapis_size: 7,
            lapis_count: 1,
            lapis_center_height: 16,
            lapis_spread: 16,
        }
    }

    /// Parses a vanilla 1.8.9 Customized world JSON string matching
    /// `ChunkProviderSettings.Factory.jsonToFactory` & `ChunkProviderSettings.Serializer.deserialize`
    /// (`ChunkProviderSettings.java:260-270, 616-709`), falling back to defaults on empty/invalid JSON
    /// and applying the exact vanilla `fixedBiome` adjustment (`>= 8` skips Hell/End via `+= 2`).
    pub fn from_json(json: &str) -> Self {
        let mut s = Self::vanilla_189();
        let trimmed = json.trim();
        if trimmed.is_empty() {
            return s;
        }
        let inner = match trimmed.strip_prefix('{').and_then(|r| r.strip_suffix('}')) {
            Some(body) => body,
            None => return s,
        };
        let mut saw_fixed_biome = false;
        for pair in inner.split(',') {
            let Some((raw_k, raw_v)) = pair.split_once(':') else {
                continue;
            };
            let key = raw_k.trim().trim_matches('"');
            let val = raw_v.trim().trim_matches('"');
            let parse_f32 = |cur: f32| val.parse::<f32>().unwrap_or(cur);
            let parse_i32 = |cur: i32| val.parse::<i32>().unwrap_or(cur);
            let parse_usize = |cur: usize| val.parse::<i32>().map(|v| v.max(0) as usize).unwrap_or(cur);
            let parse_bool = |cur: bool| match val {
                "true" | "TRUE" | "1" => true,
                "false" | "FALSE" | "0" => false,
                _ => cur,
            };
            match key {
                "coordinateScale" => s.coordinate_scale = parse_f32(s.coordinate_scale),
                "heightScale" => s.height_scale = parse_f32(s.height_scale),
                "lowerLimitScale" => s.lower_limit_scale = parse_f32(s.lower_limit_scale),
                "upperLimitScale" => s.upper_limit_scale = parse_f32(s.upper_limit_scale),
                "depthNoiseScaleX" => s.depth_noise_scale_x = parse_f32(s.depth_noise_scale_x),
                "depthNoiseScaleZ" => s.depth_noise_scale_z = parse_f32(s.depth_noise_scale_z),
                "depthNoiseScaleExponent" => {
                    s.depth_noise_scale_exponent = parse_f32(s.depth_noise_scale_exponent);
                }
                "mainNoiseScaleX" => s.main_noise_scale_x = parse_f32(s.main_noise_scale_x),
                "mainNoiseScaleY" => s.main_noise_scale_y = parse_f32(s.main_noise_scale_y),
                "mainNoiseScaleZ" => s.main_noise_scale_z = parse_f32(s.main_noise_scale_z),
                "baseSize" => s.base_size = parse_f32(s.base_size),
                "stretchY" => s.stretch_y = parse_f32(s.stretch_y),
                "biomeDepthWeight" => s.biome_depth_weight = parse_f32(s.biome_depth_weight),
                "biomeDepthOffset" => s.biome_depth_offset = parse_f32(s.biome_depth_offset),
                "biomeScaleWeight" => s.biome_scale_weight = parse_f32(s.biome_scale_weight),
                "biomeScaleOffset" => s.biome_scale_offset = parse_f32(s.biome_scale_offset),
                "seaLevel" => s.sea_level = parse_usize(s.sea_level).clamp(1, 255),
                "useCaves" => s.use_caves = parse_bool(s.use_caves),
                "useDungeons" => s.use_dungeons = parse_bool(s.use_dungeons),
                "dungeonChance" => s.dungeon_chance = parse_i32(s.dungeon_chance),
                "useStrongholds" => s.use_strongholds = parse_bool(s.use_strongholds),
                "useVillages" => s.use_villages = parse_bool(s.use_villages),
                "useMineShafts" => s.use_mineshafts = parse_bool(s.use_mineshafts),
                "useTemples" => s.use_temples = parse_bool(s.use_temples),
                "useMonuments" => s.use_monuments = parse_bool(s.use_monuments),
                "useRavines" => s.use_ravines = parse_bool(s.use_ravines),
                "useWaterLakes" => s.use_water_lakes = parse_bool(s.use_water_lakes),
                "waterLakeChance" => s.water_lake_chance = parse_i32(s.water_lake_chance),
                "useLavaLakes" => s.use_lava_lakes = parse_bool(s.use_lava_lakes),
                "lavaLakeChance" => s.lava_lake_chance = parse_i32(s.lava_lake_chance),
                "useLavaOceans" => s.use_lava_oceans = parse_bool(s.use_lava_oceans),
                "fixedBiome" => {
                    s.fixed_biome = parse_i32(s.fixed_biome);
                    saw_fixed_biome = true;
                }
                "biomeSize" => s.biome_size = parse_i32(s.biome_size),
                "riverSize" => s.river_size = parse_i32(s.river_size),
                "dirtSize" => s.dirt_size = parse_usize(s.dirt_size),
                "dirtCount" => s.dirt_count = parse_usize(s.dirt_count),
                "dirtMinHeight" => s.dirt_min_height = parse_i32(s.dirt_min_height),
                "dirtMaxHeight" => s.dirt_max_height = parse_i32(s.dirt_max_height),
                "gravelSize" => s.gravel_size = parse_usize(s.gravel_size),
                "gravelCount" => s.gravel_count = parse_usize(s.gravel_count),
                "gravelMinHeight" => s.gravel_min_height = parse_i32(s.gravel_min_height),
                "gravelMaxHeight" => s.gravel_max_height = parse_i32(s.gravel_max_height),
                "graniteSize" => s.granite_size = parse_usize(s.granite_size),
                "graniteCount" => s.granite_count = parse_usize(s.granite_count),
                "graniteMinHeight" => s.granite_min_height = parse_i32(s.granite_min_height),
                "graniteMaxHeight" => s.granite_max_height = parse_i32(s.granite_max_height),
                "dioriteSize" => s.diorite_size = parse_usize(s.diorite_size),
                "dioriteCount" => s.diorite_count = parse_usize(s.diorite_count),
                "dioriteMinHeight" => s.diorite_min_height = parse_i32(s.diorite_min_height),
                "dioriteMaxHeight" => s.diorite_max_height = parse_i32(s.diorite_max_height),
                "andesiteSize" => s.andesite_size = parse_usize(s.andesite_size),
                "andesiteCount" => s.andesite_count = parse_usize(s.andesite_count),
                "andesiteMinHeight" => s.andesite_min_height = parse_i32(s.andesite_min_height),
                "andesiteMaxHeight" => s.andesite_max_height = parse_i32(s.andesite_max_height),
                "coalSize" => s.coal_size = parse_usize(s.coal_size),
                "coalCount" => s.coal_count = parse_usize(s.coal_count),
                "coalMinHeight" => s.coal_min_height = parse_i32(s.coal_min_height),
                "coalMaxHeight" => s.coal_max_height = parse_i32(s.coal_max_height),
                "ironSize" => s.iron_size = parse_usize(s.iron_size),
                "ironCount" => s.iron_count = parse_usize(s.iron_count),
                "ironMinHeight" => s.iron_min_height = parse_i32(s.iron_min_height),
                "ironMaxHeight" => s.iron_max_height = parse_i32(s.iron_max_height),
                "goldSize" => s.gold_size = parse_usize(s.gold_size),
                "goldCount" => s.gold_count = parse_usize(s.gold_count),
                "goldMinHeight" => s.gold_min_height = parse_i32(s.gold_min_height),
                "goldMaxHeight" => s.gold_max_height = parse_i32(s.gold_max_height),
                "redstoneSize" => s.redstone_size = parse_usize(s.redstone_size),
                "redstoneCount" => s.redstone_count = parse_usize(s.redstone_count),
                "redstoneMinHeight" => s.redstone_min_height = parse_i32(s.redstone_min_height),
                "redstoneMaxHeight" => s.redstone_max_height = parse_i32(s.redstone_max_height),
                "diamondSize" => s.diamond_size = parse_usize(s.diamond_size),
                "diamondCount" => s.diamond_count = parse_usize(s.diamond_count),
                "diamondMinHeight" => s.diamond_min_height = parse_i32(s.diamond_min_height),
                "diamondMaxHeight" => s.diamond_max_height = parse_i32(s.diamond_max_height),
                "lapisSize" => s.lapis_size = parse_usize(s.lapis_size),
                "lapisCount" => s.lapis_count = parse_usize(s.lapis_count),
                "lapisCenterHeight" => s.lapis_center_height = parse_i32(s.lapis_center_height),
                "lapisSpread" => s.lapis_spread = parse_i32(s.lapis_spread),
                _ => {}
            }
        }
        // Exact `ChunkProviderSettings.Serializer.deserialize` lines 653-657:
        // skip Hell (8) and Sky (9) by shifting indices >= 8 up by 2; out-of-range resets to -1.
        if saw_fixed_biome {
            if s.fixed_biome >= 38 || s.fixed_biome < -1 {
                s.fixed_biome = -1;
            } else if s.fixed_biome >= HELL as i32 {
                s.fixed_biome += 2;
            }
        }
        s
    }
}

/// Vanilla Minecraft 1.8.9 Overworld terrain type (`WorldType.java`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverworldWorldType {
    #[default]
    Default,
    Default11,
    LargeBiomes,
    Amplified,
    Customized,
}

impl OverworldWorldType {
    /// Parses a vanilla 1.8.9 `level.dat` `generatorName` string (`WorldType.parseWorldType`).
    pub fn from_level_type(level_type: &str) -> Self {
        match level_type.trim().to_ascii_lowercase().as_str() {
            "default_1_1" => Self::Default11,
            "largebiomes" => Self::LargeBiomes,
            "amplified" => Self::Amplified,
            "customized" => Self::Customized,
            _ => Self::Default,
        }
    }
}
