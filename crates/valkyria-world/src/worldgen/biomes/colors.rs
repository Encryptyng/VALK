//! Fallback colors used when the active pack has no usable biome colormaps.

use super::*;

impl BiomeInfo {
    #[inline]
    pub const fn water_tint_hex_for(id: u8) -> u32 {
        match id {
            SWAMPLAND | SWAMPLAND_M => 0xE0_FF_AE,
            _ => 0xFF_FF_FF,
        }
    }

    #[inline]
    pub const fn grass_tint_hex_for(id: u8) -> u32 {
        vegetation(id).0
    }

    #[inline]
    pub const fn foliage_tint_hex_for(id: u8) -> u32 {
        vegetation(id).1
    }

    /// Exact vanilla Minecraft 1.8.9 water tint (`0xRRGGBB`) for this biome.
    #[inline]
    pub const fn water_tint_hex(self) -> u32 {
        Self::water_tint_hex_for(self.id)
    }

    /// Exact vanilla Minecraft 1.8.9 grass tint (`0xRRGGBB`) for this biome.
    #[inline]
    pub const fn grass_tint_hex(self) -> u32 {
        Self::grass_tint_hex_for(self.id)
    }

    /// Exact vanilla Minecraft 1.8.9 foliage tint (`0xRRGGBB`) for this biome.
    #[inline]
    pub const fn foliage_tint_hex(self) -> u32 {
        Self::foliage_tint_hex_for(self.id)
    }
}

/// Grass and foliage in RGB order. Unknown bytes use Plains.
const fn vegetation(id: u8) -> (u32, u32) {
    match id {
        OCEAN | RIVER | SKY | DEEP_OCEAN => (0x8E_B9_71, 0x71_A7_4D),
        DESERT | HELL | DESERT_HILLS | SAVANNA | SAVANNA_PLATEAU | DESERT_M | SAVANNA_M | SAVANNA_PLATEAU_M => {
            (0xBF_B7_55, 0xAE_A4_2A)
        }
        EXTREME_HILLS | EXTREME_HILLS_EDGE | STONE_BEACH | EXTREME_HILLS_PLUS | EXTREME_HILLS_M
        | EXTREME_HILLS_PLUS_M => (0x8A_B6_89, 0x6D_A3_6B),
        FOREST | FOREST_HILLS | FLOWER_FOREST => (0x79_C0_5A, 0x59_AE_30),
        TAIGA | TAIGA_HILLS | TAIGA_M | MEGA_SPRUCE_TAIGA | REDWOOD_TAIGA_HILLS_M => (0x86_B7_83, 0x68_A4_64),
        SWAMPLAND | SWAMPLAND_M => (0x6A_70_39, 0x6A_70_39),
        FROZEN_OCEAN | FROZEN_RIVER | ICE_PLAINS | ICE_MOUNTAINS | COLD_TAIGA | COLD_TAIGA_HILLS
        | ICE_PLAINS_SPIKES | COLD_TAIGA_M => (0x80_B4_97, 0x60_A1_7B),
        MUSHROOM_ISLAND | MUSHROOM_ISLAND_SHORE => (0x55_C9_3F, 0x2B_BB_0F),
        JUNGLE | JUNGLE_HILLS | JUNGLE_M => (0x59_C9_3C, 0x30_BB_0B),
        JUNGLE_EDGE | JUNGLE_EDGE_M => (0x64_C7_3F, 0x3E_B8_0F),
        COLD_BEACH => (0x83_B5_93, 0x64_A2_78),
        BIRCH_FOREST | BIRCH_FOREST_HILLS | BIRCH_FOREST_M | BIRCH_FOREST_HILLS_M => (0x88_BB_66, 0x6B_A9_40),
        ROOFED_FOREST | ROOFED_FOREST_M => (0x50_7A_32, 0x59_AE_30),
        MEGA_TAIGA | MEGA_TAIGA_HILLS => (0x86_B8_7F, 0x68_A5_5F),
        MESA | MESA_PLATEAU_F | MESA_PLATEAU | MESA_BRYCE | MESA_PLATEAU_F_M | MESA_PLATEAU_M => {
            (0x90_81_4D, 0x9E_81_4D)
        }
        _ => (0x91_BD_59, 0x77_AB_2F),
    }
}
