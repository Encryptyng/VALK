//! World-generation properties of the biome registry.
//!
//! Names, IDs, families and climate live in `valkyria_core::biomes`.
//! This module adds terrain, surface blocks, decorations and block tints.

mod colors;
pub mod layers;

use super::gen_blocks;
use valkyria_core::biomes::{BiomePrecipitation, biome};

pub use valkyria_core::biomes::{VANILLA_189_BIOME_IDS, ids::*};
// Keep the original API available to downstream users of worldgen::biomes.
pub use super::settings::{ChunkProviderSettings, OverworldWorldType};

/// Static properties of a Minecraft 1.8.9 biome (`BiomeGenBase.java`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BiomeInfo {
    pub id: u8,
    pub name: &'static str,
    pub min_height: f32,
    pub max_height: f32,
    pub temperature: f32,
    pub rainfall: f32,
    pub top_block: u16,
    pub filler_block: u16,
    pub enable_snow: bool,
    pub enable_rain: bool,
    pub trees_per_chunk: i32,
    pub flowers_per_chunk: i32,
    pub grass_per_chunk: i32,
    pub reeds_per_chunk: i32,
    pub cacti_per_chunk: i32,
    pub dead_bush_per_chunk: i32,
}

/// Indexed at compile time so terrain generation can query each column directly.
static TERRAIN: [BiomeInfo; 256] = {
    let mut table = [terrain(PLAINS); 256];
    let mut i = 0;
    while i < VANILLA_189_BIOME_IDS.len() {
        let id = VANILLA_189_BIOME_IDS[i];
        table[id as usize] = terrain(id);
        i += 1;
    }
    table
};

/// Unassigned bytes resolve to the Plains entry, including its ID.
#[inline]
pub const fn biome_info(id: u8) -> BiomeInfo {
    TERRAIN[id as usize]
}

/// Most mutated biomes inherit their base surface and vegetation rules.
/// Ice Plains Spikes keeps its own snow surface and spike decoration.
#[inline]
pub(super) const fn terrain_base_id(id: u8) -> u8 {
    if id == ICE_PLAINS_SPIKES { id } else { id & 0x7f }
}

impl BiomeInfo {
    /// Resolve the top and filler blocks at one column before depth and water checks.
    #[inline]
    pub(super) fn surface_for_noise(&self, noise: f64) -> (u16, u16) {
        use gen_blocks::{COARSE_DIRT, GRAVEL, PODZOL, STONE};

        match self.id {
            EXTREME_HILLS_M | EXTREME_HILLS_PLUS_M if noise < -1.0 || noise > 2.0 => (GRAVEL, GRAVEL),
            EXTREME_HILLS | EXTREME_HILLS_M | EXTREME_HILLS_PLUS_M if noise > 1.0 => (STONE, STONE),
            MEGA_TAIGA | MEGA_TAIGA_HILLS | MEGA_SPRUCE_TAIGA | REDWOOD_TAIGA_HILLS_M if noise > 1.75 => {
                (COARSE_DIRT, self.filler_block)
            }
            MEGA_TAIGA | MEGA_TAIGA_HILLS | MEGA_SPRUCE_TAIGA | REDWOOD_TAIGA_HILLS_M if noise > -0.95 => {
                (PODZOL, self.filler_block)
            }
            SAVANNA_M | SAVANNA_PLATEAU_M if noise > 1.75 => (STONE, STONE),
            SAVANNA_M | SAVANNA_PLATEAU_M if noise > -0.5 => (COARSE_DIRT, self.filler_block),
            _ => (self.top_block, self.filler_block),
        }
    }
}

const fn terrain(id: u8) -> BiomeInfo {
    let climate = biome(id);
    let (min_height, max_height) = height_range(id);
    let (top_block, filler_block) = surface_blocks(id);
    let [
        trees_per_chunk,
        flowers_per_chunk,
        grass_per_chunk,
        reeds_per_chunk,
        cacti_per_chunk,
        dead_bush_per_chunk,
    ] = decoration_counts(id);

    BiomeInfo {
        id,
        name: climate.name,
        temperature: climate.temperature,
        rainfall: climate.rainfall,
        enable_snow: matches!(climate.precipitation, BiomePrecipitation::Snow),
        enable_rain: !matches!(climate.precipitation, BiomePrecipitation::None),
        min_height,
        max_height,
        top_block,
        filler_block,
        trees_per_chunk,
        flowers_per_chunk,
        grass_per_chunk,
        reeds_per_chunk,
        cacti_per_chunk,
        dead_bush_per_chunk,
    }
}

/// Height and variation for the generator's parabolic blending pass.
const fn height_range(id: u8) -> (f32, f32) {
    match id {
        OCEAN | FROZEN_OCEAN => (-1.0, 0.1),
        PLAINS | DESERT | ICE_PLAINS | SAVANNA | SUNFLOWER_PLAINS => (0.125, 0.05),
        EXTREME_HILLS | EXTREME_HILLS_PLUS | EXTREME_HILLS_M | EXTREME_HILLS_PLUS_M => (1.0, 0.5),
        FOREST | HELL | SKY | JUNGLE | JUNGLE_EDGE | BIRCH_FOREST | ROOFED_FOREST | MESA | MESA_BRYCE => (0.1, 0.2),
        TAIGA | COLD_TAIGA | MEGA_TAIGA | MEGA_SPRUCE_TAIGA | REDWOOD_TAIGA_HILLS_M => (0.2, 0.2),
        SWAMPLAND => (-0.2, 0.1),
        RIVER | FROZEN_RIVER => (-0.5, 0.0),
        ICE_MOUNTAINS | DESERT_HILLS | FOREST_HILLS | TAIGA_HILLS | JUNGLE_HILLS | BIRCH_FOREST_HILLS
        | COLD_TAIGA_HILLS | MEGA_TAIGA_HILLS | MESA_PLATEAU_F_M | MESA_PLATEAU_M => (0.45, 0.3),
        MUSHROOM_ISLAND => (0.2, 0.3),
        MUSHROOM_ISLAND_SHORE | BEACH | COLD_BEACH => (0.0, 0.025),
        EXTREME_HILLS_EDGE => (0.8, 0.3),
        DEEP_OCEAN => (-1.8, 0.1),
        STONE_BEACH => (0.1, 0.8),
        SAVANNA_PLATEAU | MESA_PLATEAU_F | MESA_PLATEAU => (1.5, 0.025),
        DESERT_M => (0.225, 0.25),
        FLOWER_FOREST => (0.1, 0.4),
        TAIGA_M | COLD_TAIGA_M => (0.3, 0.4),
        SWAMPLAND_M => (-0.1, 0.3),
        ICE_PLAINS_SPIKES => (0.425, 0.45),
        JUNGLE_M | JUNGLE_EDGE_M | BIRCH_FOREST_M | ROOFED_FOREST_M => (0.2, 0.4),
        BIRCH_FOREST_HILLS_M => (0.55, 0.5),
        SAVANNA_M => (0.3625, 1.225),
        SAVANNA_PLATEAU_M => (1.05, 1.2125),
        _ => panic!("missing biome height"),
    }
}

const fn surface_blocks(id: u8) -> (u16, u16) {
    match id {
        DESERT | BEACH | DESERT_HILLS | COLD_BEACH | DESERT_M => (gen_blocks::SAND, gen_blocks::SAND),
        HELL => (gen_blocks::NETHERRACK, gen_blocks::NETHERRACK),
        SKY => (gen_blocks::END_STONE, gen_blocks::END_STONE),
        MUSHROOM_ISLAND | MUSHROOM_ISLAND_SHORE => (gen_blocks::MYCELIUM, gen_blocks::DIRT),
        STONE_BEACH => (gen_blocks::STONE, gen_blocks::STONE),
        MESA | MESA_PLATEAU_F | MESA_PLATEAU | MESA_BRYCE | MESA_PLATEAU_F_M | MESA_PLATEAU_M => {
            (gen_blocks::RED_SAND, gen_blocks::STAINED_CLAY_WHITE)
        }
        ICE_PLAINS_SPIKES => (gen_blocks::SNOW_BLOCK, gen_blocks::DIRT),
        _ => (gen_blocks::GRASS, gen_blocks::DIRT),
    }
}

/// Trees, flowers, grass, reeds, cacti and dead bushes per chunk.
/// Negative counts suppress vanilla bonus placements.
const fn decoration_counts(id: u8) -> [i32; 6] {
    match id {
        OCEAN | FROZEN_OCEAN | DEEP_OCEAN => [0, 0, 0, 0, 0, 0],
        PLAINS | SUNFLOWER_PLAINS => [-999, 4, 10, 0, 0, 0],
        DESERT | DESERT_HILLS | DESERT_M => [-999, 0, 0, 50, 10, 2],
        EXTREME_HILLS | RIVER | FROZEN_RIVER | ICE_PLAINS | ICE_MOUNTAINS | EXTREME_HILLS_M | ICE_PLAINS_SPIKES
        | EXTREME_HILLS_PLUS_M => [0, 2, 1, 0, 0, 0],
        FOREST | FOREST_HILLS | BIRCH_FOREST | BIRCH_FOREST_HILLS | ROOFED_FOREST | BIRCH_FOREST_M
        | BIRCH_FOREST_HILLS_M | ROOFED_FOREST_M => [10, 2, 2, 0, 0, 0],
        TAIGA | TAIGA_HILLS | COLD_TAIGA | COLD_TAIGA_HILLS | TAIGA_M | COLD_TAIGA_M => [10, 2, 1, 0, 0, 0],
        SWAMPLAND | SWAMPLAND_M => [2, 1, 5, 10, 0, 1],
        HELL | SKY | BEACH | STONE_BEACH | COLD_BEACH => [-999, 0, 0, 0, 0, 0],
        MUSHROOM_ISLAND | MUSHROOM_ISLAND_SHORE => [-100, -100, -100, 0, 0, 0],
        EXTREME_HILLS_EDGE | EXTREME_HILLS_PLUS => [3, 2, 1, 0, 0, 0],
        JUNGLE | JUNGLE_HILLS | JUNGLE_M => [50, 4, 25, 0, 0, 0],
        JUNGLE_EDGE | JUNGLE_EDGE_M => [2, 4, 25, 0, 0, 0],
        MEGA_TAIGA | MEGA_TAIGA_HILLS | MEGA_SPRUCE_TAIGA | REDWOOD_TAIGA_HILLS_M => [10, 2, 7, 0, 0, 1],
        SAVANNA | SAVANNA_PLATEAU => [1, 4, 20, 0, 0, 0],
        MESA | MESA_PLATEAU | MESA_BRYCE | MESA_PLATEAU_M => [-999, 0, 0, 3, 5, 20],
        MESA_PLATEAU_F | MESA_PLATEAU_F_M => [5, 0, 0, 3, 5, 20],
        FLOWER_FOREST => [6, 100, 1, 0, 0, 0],
        SAVANNA_M | SAVANNA_PLATEAU_M => [2, 2, 5, 0, 0, 0],
        _ => panic!("missing biome decorations"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_variants_preserve_their_thresholds_and_filler_blocks() {
        use gen_blocks::{COARSE_DIRT, DIRT, GRASS, GRAVEL, PODZOL, STONE};

        assert_eq!(terrain_base_id(ICE_PLAINS_SPIKES), ICE_PLAINS_SPIKES);
        assert_eq!(terrain_base_id(FLOWER_FOREST), FOREST);
        let hills = biome_info(EXTREME_HILLS_M);
        assert_eq!(hills.surface_for_noise(-1.), (GRASS, DIRT));
        assert_eq!(hills.surface_for_noise(1.), (GRASS, DIRT));
        assert_eq!(hills.surface_for_noise(2.), (STONE, STONE));
        assert_eq!(hills.surface_for_noise(2.01), (GRAVEL, GRAVEL));
        assert_eq!(biome_info(EXTREME_HILLS_PLUS).surface_for_noise(2.01), (GRASS, DIRT));
        let mega = biome_info(MEGA_SPRUCE_TAIGA);
        assert_eq!(mega.surface_for_noise(-0.95), (GRASS, DIRT));
        assert_eq!(mega.surface_for_noise(1.75), (PODZOL, DIRT));
        assert_eq!(mega.surface_for_noise(1.76), (COARSE_DIRT, DIRT));
        let savanna = biome_info(SAVANNA_M);
        assert_eq!(savanna.surface_for_noise(-0.5), (GRASS, DIRT));
        assert_eq!(savanna.surface_for_noise(1.75), (COARSE_DIRT, DIRT));
        assert_eq!(savanna.surface_for_noise(1.76), (STONE, STONE));
    }

    #[test]
    fn worldgen_matches_the_shared_registry_for_all_chunk_bytes() {
        for id in 0..=u8::MAX {
            let info = biome_info(id);
            let def = biome(id);
            assert_eq!(info.id, def.id);
            assert_eq!(info.name, def.name);
            assert_eq!(info.temperature, def.temperature);
            assert_eq!(info.rainfall, def.rainfall);
            assert_eq!(info.enable_snow, def.precipitation == BiomePrecipitation::Snow);
            assert_eq!(info.enable_rain, def.precipitation != BiomePrecipitation::None);
            assert_eq!(info, biome_info(def.id));
        }
    }
}
