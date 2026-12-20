//! Minecraft 1.8.9 Overworld, Nether, End, and Superflat chunk generators.
//!
//! Strict 1-to-1 Rust port of vanilla 1.8.9 world generation primitives:
//! - Exact 48-bit `java.util.Random` LCG (`WorldGenRng` / `JavaRng`)
//! - Exact Perlin & Simplex noise (`NoiseGeneratorImproved`, `NoiseGeneratorOctaves`,
//!   `NoiseGeneratorSimplex`, `NoiseGeneratorPerlin`)
//! - Exact Superflat preset parser & generator (`FlatGeneratorInfo` / `SuperflatPreset`,
//!   `parse_flat_preset`, `generate_flat_chunk`, matching `FlatGeneratorInfo.java` &
//!   `ChunkProviderFlat.java`)
//! - Exact Overworld 3D density field (`5x33x5` trilinearly interpolated to `16x256x16`),
//!   5x5 parabolic biome height/variation blending (`ChunkProviderGenerate.parabolicField`),
//!   25+ vanilla 1.8.9 biomes (`select_biome` / `sample_biome`), `replaceBlocksForBiome`
//!   (including Mesa clay strata & Mushroom Island mycelium), `MapGenCaves` & `MapGenRavine`
//!   8-chunk-radius carvers, `WorldGenLakes`, biome-authentic trees & giant mushrooms,
//!   classic structures (`WorldGenDungeons`, `DesertPyramid`, `JunglePyramid`, `WitchHut`,
//!   `MapGenVillage`, `MapGenStronghold` + End Portal Room, `MapGenMineshaft`,
//!   `MapGenOceanMonument`, `WorldGenDesertWells`), vanilla ore veins & flora decoration,
//!   column skylight initialization, and safe spawn search (`OverworldGenerator`).
//! - Authentic Nether (`NetherGenerator`, `ChunkProviderHell` + `MapGenNetherBridge` Nether
//!   Fortresses) and End (`EndGenerator`, `ChunkProviderEnd`) dimension generators.

pub mod biomes;
mod carvers;
mod end;
mod flat;
mod lighting;
mod nether;
mod noise;
mod overworld;
mod overworld_decor;
mod overworld_structures;
mod population;
pub mod settings;
mod village;
pub use village::{VillagePiece,VillagePieceKind,VillagePlan};

#[cfg(test)]
mod tests;

pub use biomes::{BiomeInfo, VANILLA_189_BIOME_IDS, biome_info};
pub use settings::{ChunkProviderSettings, OverworldWorldType};
pub use end::{EndGenerator, EndPillars, EndPillarsIntoIter};
pub use flat::{
    FlatGeneratorInfo, FlatLayerInfo, generate_debug_chunk, generate_flat_chunk, parse_flat_preset,
};
pub use lighting::{
    compute_chunk_blocklight, compute_chunk_skylight, propagate_chunk_border_light,
};
pub use nether::NetherGenerator;
pub use noise::{
    NoiseGeneratorImproved, NoiseGeneratorOctaves, NoiseGeneratorPerlin, NoiseGeneratorSimplex,
    WorldGenRng,
};
pub use overworld::{
    OverworldGenerator, generate_big_mushroom, generate_bonus_chest, generate_ice_path,
    generate_ice_spike,
};
#[cfg(test)]
use overworld::{find_safe_spawn, spawner_entity_at, surface_height};

/// Vanilla Minecraft 1.8.9 default sea level (`ChunkProviderSettings.seaLevel = 63`).
pub const DEFAULT_SEA_LEVEL: usize = 63;

/// Exact vanilla 1.8.9 numeric block states (`(block_id << 4) | metadata`) used by worldgen.
pub mod gen_blocks {
    pub const AIR: u16 = 0;
    pub const STONE: u16 = 1 << 4;
    pub const GRANITE: u16 = (1 << 4) | 1;
    pub const DIORITE: u16 = (1 << 4) | 3;
    pub const ANDESITE: u16 = (1 << 4) | 5;
    pub const GRASS: u16 = 2 << 4;
    pub const DIRT: u16 = 3 << 4;
    pub const COARSE_DIRT: u16 = (3 << 4) | 1;
    pub const PODZOL: u16 = (3 << 4) | 2;
    pub const COBBLESTONE: u16 = 4 << 4;
    pub const OAK_PLANKS: u16 = (5 << 4) | 0;
    pub const SPRUCE_PLANKS: u16 = (5 << 4) | 1;
    pub const BIRCH_PLANKS: u16 = (5 << 4) | 2;
    pub const JUNGLE_PLANKS: u16 = (5 << 4) | 3;
    pub const ACACIA_PLANKS: u16 = (5 << 4) | 4;
    pub const DARK_OAK_PLANKS: u16 = (5 << 4) | 5;
    pub const BEDROCK: u16 = 7 << 4;
    pub const FLOWING_WATER: u16 = 8 << 4;
    pub const WATER: u16 = 9 << 4;
    pub const FLOWING_LAVA: u16 = 10 << 4;
    pub const LAVA: u16 = 11 << 4;
    pub const SAND: u16 = (12 << 4) | 0;
    pub const RED_SAND: u16 = (12 << 4) | 1;
    pub const GRAVEL: u16 = 13 << 4;
    pub const GOLD_ORE: u16 = 14 << 4;
    pub const IRON_ORE: u16 = 15 << 4;
    pub const COAL_ORE: u16 = 16 << 4;
    pub const OAK_LOG: u16 = (17 << 4) | 0;
    pub const OAK_LOG_X: u16 = (17 << 4) | 4;
    pub const OAK_LOG_Z: u16 = (17 << 4) | 8;
    pub const SPRUCE_LOG: u16 = (17 << 4) | 1;
    pub const BIRCH_LOG: u16 = (17 << 4) | 2;
    pub const JUNGLE_LOG: u16 = (17 << 4) | 3;
    pub const OAK_LEAVES: u16 = (18 << 4) | 0;
    pub const SPRUCE_LEAVES: u16 = (18 << 4) | 1;
    pub const BIRCH_LEAVES: u16 = (18 << 4) | 2;
    pub const JUNGLE_LEAVES: u16 = (18 << 4) | 3;
    pub const WET_SPONGE: u16 = (19 << 4) | 1;
    pub const LAPIS_ORE: u16 = 21 << 4;
    pub const DISPENSER_NORTH: u16 = (23 << 4) | 2;
    pub const DISPENSER_SOUTH: u16 = (23 << 4) | 3;
    pub const DISPENSER_WEST: u16 = (23 << 4) | 4;
    pub const DISPENSER_EAST: u16 = (23 << 4) | 5;
    pub const SANDSTONE: u16 = (24 << 4) | 0;
    pub const CHISELED_SANDSTONE: u16 = (24 << 4) | 1;
    pub const SMOOTH_SANDSTONE: u16 = (24 << 4) | 2;
    pub const STICKY_PISTON_UP: u16 = (29 << 4) | 1;
    pub const STICKY_PISTON_WEST: u16 = (29 << 4) | 4;
    pub const STICKY_PISTON_EAST: u16 = (29 << 4) | 5;
    pub const COBWEB: u16 = 30 << 4;
    pub const TALL_GRASS: u16 = (31 << 4) | 1;
    pub const FERN: u16 = (31 << 4) | 2;
    pub const DEAD_BUSH: u16 = 32 << 4;
    pub const BLACK_WOOL: u16 = (35 << 4) | 15;
    pub const DANDELION: u16 = 37 << 4;
    pub const POPPY: u16 = (38 << 4) | 0;
    pub const BLUE_ORCHID: u16 = (38 << 4) | 1;
    pub const ALLIUM: u16 = (38 << 4) | 2;
    pub const AZURE_BLUET: u16 = (38 << 4) | 3;
    pub const RED_TULIP: u16 = (38 << 4) | 4;
    pub const ORANGE_TULIP: u16 = (38 << 4) | 5;
    pub const WHITE_TULIP: u16 = (38 << 4) | 6;
    pub const PINK_TULIP: u16 = (38 << 4) | 7;
    pub const OXEYE_DAISY: u16 = (38 << 4) | 8;
    pub const BROWN_MUSHROOM: u16 = 39 << 4;
    pub const RED_MUSHROOM: u16 = 40 << 4;
    pub const GOLD_BLOCK: u16 = 41 << 4;
    pub const DOUBLE_STONE_SLAB: u16 = 43 << 4;
    pub const STONE_SLAB: u16 = (44 << 4) | 0;
    pub const SANDSTONE_SLAB: u16 = (44 << 4) | 1;
    pub const STONE_BRICK_SLAB: u16 = (44 << 4) | 5;
    pub const TNT: u16 = 46 << 4;
    pub const BOOKSHELF: u16 = 47 << 4;
    pub const MOSSY_COBBLESTONE: u16 = 48 << 4;
    pub const OBSIDIAN: u16 = 49 << 4;
    pub const TORCH_EAST: u16 = (50 << 4) | 1;
    pub const TORCH_WEST: u16 = (50 << 4) | 2;
    pub const TORCH_SOUTH: u16 = (50 << 4) | 3;
    pub const TORCH_NORTH: u16 = (50 << 4) | 4;
    pub const TORCH_UP: u16 = (50 << 4) | 5;
    pub const FIRE: u16 = 51 << 4;
    pub const MOB_SPAWNER: u16 = 52 << 4;
    pub const OAK_STAIRS_EAST: u16 = (53 << 4) | 0;
    pub const OAK_STAIRS_WEST: u16 = (53 << 4) | 1;
    pub const OAK_STAIRS_SOUTH: u16 = (53 << 4) | 2;
    pub const OAK_STAIRS_NORTH: u16 = (53 << 4) | 3;
    pub const CHEST_NORTH: u16 = (54 << 4) | 2;
    pub const CHEST_SOUTH: u16 = (54 << 4) | 3;
    pub const CHEST_WEST: u16 = (54 << 4) | 4;
    pub const CHEST_EAST: u16 = (54 << 4) | 5;
    pub const REDSTONE_WIRE: u16 = 55 << 4;
    pub const DIAMOND_ORE: u16 = 56 << 4;
    pub const CRAFTING_TABLE: u16 = 58 << 4;
    pub const WHEAT: u16 = 59 << 4;
    pub const WHEAT_MATURE: u16 = (59 << 4) | 7;
    pub const FARMLAND_WET: u16 = (60 << 4) | 7;
    pub const FURNACE_NORTH: u16 = (61 << 4) | 2;
    pub const FURNACE_SOUTH: u16 = (61 << 4) | 3;
    pub const FURNACE_WEST: u16 = (61 << 4) | 4;
    pub const FURNACE_EAST: u16 = (61 << 4) | 5;
    pub const OAK_DOOR_LOWER_EAST: u16 = (64 << 4) | 0;
    pub const OAK_DOOR_LOWER_SOUTH: u16 = (64 << 4) | 1;
    pub const OAK_DOOR_LOWER_WEST: u16 = (64 << 4) | 2;
    pub const OAK_DOOR_LOWER_NORTH: u16 = (64 << 4) | 3;
    pub const OAK_DOOR_UPPER: u16 = (64 << 4) | 8;
    pub const LADDER_NORTH: u16 = (65 << 4) | 2;
    pub const LADDER_SOUTH: u16 = (65 << 4) | 3;
    pub const LADDER_WEST: u16 = (65 << 4) | 4;
    pub const LADDER_EAST: u16 = (65 << 4) | 5;
    pub const RAIL_NS: u16 = (66 << 4) | 0;
    pub const RAIL_EW: u16 = (66 << 4) | 1;
    pub const COBBLESTONE_STAIRS_EAST: u16 = (67 << 4) | 0;
    pub const COBBLESTONE_STAIRS_WEST: u16 = (67 << 4) | 1;
    pub const COBBLESTONE_STAIRS_SOUTH: u16 = (67 << 4) | 2;
    pub const COBBLESTONE_STAIRS_NORTH: u16 = (67 << 4) | 3;
    pub const LEVER_EAST: u16 = (69 << 4) | 1;
    pub const LEVER_WEST: u16 = (69 << 4) | 2;
    pub const LEVER_SOUTH: u16 = (69 << 4) | 3;
    pub const LEVER_NORTH: u16 = (69 << 4) | 4;
    pub const STONE_PRESSURE_PLATE: u16 = 70 << 4;
    pub const IRON_DOOR_LOWER_EAST: u16 = (71 << 4) | 0;
    pub const IRON_DOOR_LOWER_SOUTH: u16 = (71 << 4) | 1;
    pub const IRON_DOOR_LOWER_WEST: u16 = (71 << 4) | 2;
    pub const IRON_DOOR_LOWER_NORTH: u16 = (71 << 4) | 3;
    pub const IRON_DOOR_UPPER: u16 = (71 << 4) | 8;
    pub const WOODEN_PRESSURE_PLATE: u16 = 72 << 4;
    pub const REDSTONE_ORE: u16 = 73 << 4;
    pub const SNOW_LAYER: u16 = 78 << 4;
    pub const ICE: u16 = 79 << 4;
    pub const SNOW_BLOCK: u16 = 80 << 4;
    pub const CACTUS: u16 = 81 << 4;
    pub const CLAY: u16 = 82 << 4;
    pub const REEDS: u16 = 83 << 4;
    pub const OAK_FENCE: u16 = 85 << 4;
    pub const PUMPKIN: u16 = 86 << 4;
    pub const NETHERRACK: u16 = 87 << 4;
    pub const SOUL_SAND: u16 = 88 << 4;
    pub const GLOWSTONE: u16 = 89 << 4;
    pub const UNPOWERED_REPEATER_SOUTH: u16 = (93 << 4) | 0;
    pub const MONSTER_EGG_STONE: u16 = 97 << 4;
    pub const MONSTER_EGG_STONEBRICK: u16 = (97 << 4) | 2;
    pub const STONEBRICK: u16 = (98 << 4) | 0;
    pub const MOSSY_STONEBRICK: u16 = (98 << 4) | 1;
    pub const CRACKED_STONEBRICK: u16 = (98 << 4) | 2;
    pub const CHISELED_STONEBRICK: u16 = (98 << 4) | 3;
    pub const BROWN_MUSHROOM_BLOCK: u16 = 99 << 4;
    pub const BROWN_MUSHROOM_BLOCK_STEM: u16 = (99 << 4) | 10;
    pub const BROWN_MUSHROOM_BLOCK_CAP: u16 = (99 << 4) | 14;
    pub const RED_MUSHROOM_BLOCK: u16 = 100 << 4;
    pub const RED_MUSHROOM_BLOCK_STEM: u16 = (100 << 4) | 10;
    pub const RED_MUSHROOM_BLOCK_CAP: u16 = (100 << 4) | 14;
    pub const IRON_BARS: u16 = 101 << 4;
    pub const GLASS_PANE: u16 = 102 << 4;
    pub const MELON_BLOCK: u16 = 103 << 4;
    pub const VINE_SOUTH: u16 = (106 << 4) | 1;
    pub const VINE_WEST: u16 = (106 << 4) | 2;
    pub const VINE_NORTH: u16 = (106 << 4) | 4;
    pub const VINE_EAST: u16 = (106 << 4) | 8;
    pub const STONE_BRICK_STAIRS_EAST: u16 = (109 << 4) | 0;
    pub const STONE_BRICK_STAIRS_WEST: u16 = (109 << 4) | 1;
    pub const STONE_BRICK_STAIRS_SOUTH: u16 = (109 << 4) | 2;
    pub const STONE_BRICK_STAIRS_NORTH: u16 = (109 << 4) | 3;
    pub const MYCELIUM: u16 = 110 << 4;
    pub const WATERLILY: u16 = 111 << 4;
    pub const NETHER_BRICK: u16 = 112 << 4;
    pub const NETHER_BRICK_FENCE: u16 = 113 << 4;
    pub const NETHER_BRICK_STAIRS_EAST: u16 = (114 << 4) | 0;
    pub const NETHER_BRICK_STAIRS_WEST: u16 = (114 << 4) | 1;
    pub const NETHER_BRICK_STAIRS_SOUTH: u16 = (114 << 4) | 2;
    pub const NETHER_BRICK_STAIRS_NORTH: u16 = (114 << 4) | 3;
    pub const NETHER_WART: u16 = (115 << 4) | 0;
    pub const NETHER_WART_MATURE: u16 = (115 << 4) | 3;
    pub const CAULDRON: u16 = 118 << 4;
    pub const END_PORTAL: u16 = 119 << 4;
    pub const END_PORTAL_FRAME: u16 = 120 << 4;
    pub const END_PORTAL_FRAME_SOUTH: u16 = (120 << 4) | 0;
    pub const END_PORTAL_FRAME_WEST: u16 = (120 << 4) | 1;
    pub const END_PORTAL_FRAME_NORTH: u16 = (120 << 4) | 2;
    pub const END_PORTAL_FRAME_EAST: u16 = (120 << 4) | 3;
    pub const END_STONE: u16 = 121 << 4;
    pub const DRAGON_EGG: u16 = 122 << 4;
    pub const COCOA: u16 = 127 << 4;
    pub const SANDSTONE_STAIRS_EAST: u16 = (128 << 4) | 0;
    pub const SANDSTONE_STAIRS_WEST: u16 = (128 << 4) | 1;
    pub const SANDSTONE_STAIRS_SOUTH: u16 = (128 << 4) | 2;
    pub const SANDSTONE_STAIRS_NORTH: u16 = (128 << 4) | 3;
    pub const EMERALD_ORE: u16 = 129 << 4;
    pub const TRIPWIRE_HOOK_SOUTH: u16 = (131 << 4) | 0;
    pub const TRIPWIRE_HOOK_WEST: u16 = (131 << 4) | 1;
    pub const TRIPWIRE_HOOK_NORTH: u16 = (131 << 4) | 2;
    pub const TRIPWIRE_HOOK_EAST: u16 = (131 << 4) | 3;
    pub const TRIPWIRE: u16 = 132 << 4;
    pub const SPRUCE_STAIRS_EAST: u16 = (134 << 4) | 0;
    pub const SPRUCE_STAIRS_WEST: u16 = (134 << 4) | 1;
    pub const SPRUCE_STAIRS_SOUTH: u16 = (134 << 4) | 2;
    pub const SPRUCE_STAIRS_NORTH: u16 = (134 << 4) | 3;
    pub const FLOWER_POT: u16 = 140 << 4;
    pub const CARROTS: u16 = 141 << 4;
    pub const CARROTS_MATURE: u16 = (141 << 4) | 7;
    pub const POTATOES: u16 = 142 << 4;
    pub const POTATOES_MATURE: u16 = (142 << 4) | 7;
    pub const QUARTZ_ORE: u16 = 153 << 4;
    pub const STAINED_CLAY_WHITE: u16 = (159 << 4) | 0;
    pub const STAINED_CLAY_ORANGE: u16 = (159 << 4) | 1;
    pub const STAINED_CLAY_YELLOW: u16 = (159 << 4) | 4;
    pub const STAINED_CLAY_SILVER: u16 = (159 << 4) | 8;
    pub const STAINED_CLAY_BLUE: u16 = (159 << 4) | 11;
    pub const STAINED_CLAY_BROWN: u16 = (159 << 4) | 12;
    pub const STAINED_CLAY_RED: u16 = (159 << 4) | 14;
    pub const ACACIA_LEAVES: u16 = (161 << 4) | 0;
    pub const DARK_OAK_LEAVES: u16 = (161 << 4) | 1;
    pub const ACACIA_LOG: u16 = (162 << 4) | 0;
    pub const DARK_OAK_LOG: u16 = (162 << 4) | 1;
    pub const ACACIA_STAIRS_EAST: u16 = (163 << 4) | 0;
    pub const ACACIA_STAIRS_WEST: u16 = (163 << 4) | 1;
    pub const ACACIA_STAIRS_SOUTH: u16 = (163 << 4) | 2;
    pub const ACACIA_STAIRS_NORTH: u16 = (163 << 4) | 3;
    pub const PRISMARINE: u16 = (168 << 4) | 0;
    pub const PRISMARINE_BRICKS: u16 = (168 << 4) | 1;
    pub const DARK_PRISMARINE: u16 = (168 << 4) | 2;
    pub const SEA_LANTERN: u16 = 169 << 4;
    pub const HARDENED_CLAY: u16 = 172 << 4;
    pub const PACKED_ICE: u16 = 174 << 4;
    pub const DOUBLE_PLANT_SUNFLOWER: u16 = (175 << 4) | 0;
    pub const DOUBLE_PLANT_LILAC: u16 = (175 << 4) | 1;
    pub const DOUBLE_PLANT_TALLGRASS: u16 = (175 << 4) | 2;
    pub const DOUBLE_PLANT_FERN: u16 = (175 << 4) | 3;
    pub const DOUBLE_PLANT_ROSE_BUSH: u16 = (175 << 4) | 4;
    pub const DOUBLE_PLANT_PEONY: u16 = (175 << 4) | 5;
    pub const DOUBLE_PLANT_UPPER: u16 = (175 << 4) | 8;
    pub const RED_SANDSTONE: u16 = (179 << 4) | 0;
    pub const ACACIA_FENCE: u16 = 192 << 4;
    pub const ACACIA_DOOR_LOWER_EAST: u16 = (196 << 4) | 0;
    pub const ACACIA_DOOR_LOWER_SOUTH: u16 = (196 << 4) | 1;
    pub const ACACIA_DOOR_LOWER_WEST: u16 = (196 << 4) | 2;
    pub const ACACIA_DOOR_LOWER_NORTH: u16 = (196 << 4) | 3;
    pub const ACACIA_DOOR_UPPER: u16 = (196 << 4) | 8;
}

/// Alias for [`WorldGenRng`] matching `java.util.Random`.
pub type JavaRng = WorldGenRng;
/// Alias for [`FlatGeneratorInfo`] representing a parsed Superflat preset.
pub type SuperflatPreset = FlatGeneratorInfo;

// ============================================================================
// Shared Chunk-Clipped Structure Placement & Grid Search Helpers
// ============================================================================

/// Sets a block at world `(wx, wy, wz)` inside `col` if it falls within `(chunk_x, chunk_z)`
/// and `min_y <= wy < max_y_excl`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub(super) fn set_world_block_in_y_range(
    col: &mut crate::ChunkColumn,
    chunk_x: i32,
    chunk_z: i32,
    wx: i32,
    wy: i32,
    wz: i32,
    min_y: i32,
    max_y_excl: i32,
    state: u16,
) {
    let lx = wx - chunk_x * 16;
    let lz = wz - chunk_z * 16;
    if (0..16).contains(&lx) && (0..16).contains(&lz) && (min_y..max_y_excl).contains(&wy) {
        col.set_block(lx as usize, wy as usize, lz as usize, state);
    }
}

/// Scans the `3x3` neighborhood of `spacing`-chunk grid cells around `(chunk_x, chunk_z)`,
/// passing `(gx, gz, c_x0, c_x1, c_z0, c_z1)` to `check` and returning the first `Some`.
#[inline]
pub(super) fn find_in_grid_3x3<T, F>(
    chunk_x: i32,
    chunk_z: i32,
    spacing: i32,
    mut check: F,
) -> Option<T>
where
    F: FnMut(i32, i32, i32, i32, i32, i32) -> Option<T>,
{
    let base_gx = chunk_x.div_euclid(spacing);
    let base_gz = chunk_z.div_euclid(spacing);
    let c_x0 = chunk_x * 16;
    let c_x1 = c_x0 + 15;
    let c_z0 = chunk_z * 16;
    let c_z1 = c_z0 + 15;
    for gx in (base_gx - 1)..=(base_gx + 1) {
        for gz in (base_gz - 1)..=(base_gz + 1) {
            if let Some(found) = check(gx, gz, c_x0, c_x1, c_z0, c_z1) {
                return Some(found);
            }
        }
    }
    None
}

/// Selects a `[North, East, South, West]` block state for horizontal direction `dir & 3`.
#[inline]
pub(super) const fn dir4(dir: u8, n: u16, e: u16, s: u16, w: u16) -> u16 {
    match dir & 3 {
        0 => n,
        1 => e,
        2 => s,
        _ => w,
    }
}

#[inline]
pub(super) const fn torch_for_dir(dir: u8) -> u16 {
    dir4(
        dir,
        gen_blocks::TORCH_NORTH,
        gen_blocks::TORCH_EAST,
        gen_blocks::TORCH_SOUTH,
        gen_blocks::TORCH_WEST,
    )
}
