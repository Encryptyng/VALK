//! The wire format stores biome IDs as bytes. GenLayer uses signed values
//! because intermediate cells can contain flags or the sentinel -1.
//! Generate both views and the ordered list from the same rows.

use super::{Biome, BiomeClass, BiomePrecipitation};

macro_rules! biomes {
    ($($key:ident = $id:literal, $name:literal, $class:ident, $temp:expr, $rain:expr, $weather:ident;)*) => {
        pub mod ids {
            $(pub const $key: u8 = $id;)*
        }

        pub mod layer_ids {
            $(pub const $key: i32 = $id;)*
        }

        pub const VANILLA_189_BIOME_IDS: [u8; 61] = [$($id,)*];

        const ROWS: [Biome; VANILLA_189_BIOME_IDS.len()] = [
            $(Biome {
                id: $id,
                name: $name,
                class: BiomeClass::$class,
                temperature: $temp,
                rainfall: $rain,
                precipitation: BiomePrecipitation::$weather,
            },)*
        ];
    };
}

// ID, display name, family, base temperature, rainfall and precipitation.
biomes! {
    OCEAN                   =   0, "Ocean",                  Ocean,            0.5, 0.5, Rain;
    PLAINS                  =   1, "Plains",                 Plains,           0.8, 0.4, Rain;
    DESERT                  =   2, "Desert",                 Desert,           2.0, 0.0, None;
    EXTREME_HILLS           =   3, "Extreme Hills",          Hills,            0.2, 0.3, Rain;
    FOREST                  =   4, "Forest",                 Forest,           0.7, 0.8, Rain;
    TAIGA                   =   5, "Taiga",                  Taiga,           0.25, 0.8, Rain;
    SWAMPLAND               =   6, "Swampland",              Swamp,            0.8, 0.9, Rain;
    RIVER                   =   7, "River",                  River,            0.5, 0.5, Rain;
    HELL                    =   8, "Hell",                   Hell,             2.0, 0.0, None;
    SKY                     =   9, "The End",                End,              0.5, 0.5, None;
    FROZEN_OCEAN            =  10, "FrozenOcean",            Ocean,            0.0, 0.5, Snow;
    FROZEN_RIVER            =  11, "FrozenRiver",            River,            0.0, 0.5, Snow;
    ICE_PLAINS              =  12, "Ice Plains",             Snow,             0.0, 0.5, Snow;
    ICE_MOUNTAINS           =  13, "Ice Mountains",          Snow,             0.0, 0.5, Snow;
    MUSHROOM_ISLAND         =  14, "MushroomIsland",         MushroomIsland,   0.9, 1.0, Rain;
    MUSHROOM_ISLAND_SHORE   =  15, "MushroomIslandShore",    MushroomIsland,   0.9, 1.0, Rain;
    BEACH                   =  16, "Beach",                  Beach,            0.8, 0.4, Rain;
    DESERT_HILLS            =  17, "DesertHills",            Desert,           2.0, 0.0, None;
    FOREST_HILLS            =  18, "ForestHills",            Forest,           0.7, 0.8, Rain;
    TAIGA_HILLS             =  19, "TaigaHills",             Taiga,           0.25, 0.8, Rain;
    EXTREME_HILLS_EDGE      =  20, "Extreme Hills Edge",     Hills,            0.2, 0.3, Rain;
    JUNGLE                  =  21, "Jungle",                 Jungle,          0.95, 0.9, Rain;
    JUNGLE_HILLS            =  22, "JungleHills",            Jungle,          0.95, 0.9, Rain;
    JUNGLE_EDGE             =  23, "JungleEdge",             Jungle,          0.95, 0.8, Rain;
    DEEP_OCEAN              =  24, "Deep Ocean",             Ocean,            0.5, 0.5, Rain;
    STONE_BEACH             =  25, "Stone Beach",            StoneBeach,       0.2, 0.3, Rain;
    COLD_BEACH              =  26, "Cold Beach",             Beach,           0.05, 0.3, Snow;
    BIRCH_FOREST            =  27, "Birch Forest",           Forest,           0.6, 0.6, Rain;
    BIRCH_FOREST_HILLS      =  28, "Birch Forest Hills",     Forest,           0.6, 0.6, Rain;
    ROOFED_FOREST           =  29, "Roofed Forest",          Forest,           0.7, 0.8, Rain;
    COLD_TAIGA              =  30, "Cold Taiga",             Taiga,           -0.5, 0.4, Snow;
    COLD_TAIGA_HILLS        =  31, "Cold Taiga Hills",       Taiga,           -0.5, 0.4, Snow;
    MEGA_TAIGA              =  32, "Mega Taiga",             Taiga,            0.3, 0.8, Rain;
    MEGA_TAIGA_HILLS        =  33, "Mega Taiga Hills",       Taiga,            0.3, 0.8, Rain;
    EXTREME_HILLS_PLUS      =  34, "Extreme Hills+",         Hills,            0.2, 0.3, Rain;
    SAVANNA                 =  35, "Savanna",                Savanna,          1.2, 0.0, None;
    SAVANNA_PLATEAU         =  36, "Savanna Plateau",        Savanna,          1.0, 0.0, None;
    MESA                    =  37, "Mesa",                   Mesa,             2.0, 0.0, None;
    MESA_PLATEAU_F          =  38, "Mesa Plateau F",         Mesa,             2.0, 0.0, None;
    MESA_PLATEAU            =  39, "Mesa Plateau",           Mesa,             2.0, 0.0, None;

    // Mutations retain the family of the base biome.
    SUNFLOWER_PLAINS        = 129, "Sunflower Plains",       Plains,           0.8, 0.4, Rain;
    DESERT_M                = 130, "Desert M",               Desert,           2.0, 0.0, None;
    EXTREME_HILLS_M         = 131, "Extreme Hills M",        Hills,            0.2, 0.3, Rain;
    FLOWER_FOREST           = 132, "Flower Forest",          Forest,           0.7, 0.8, Rain;
    TAIGA_M                 = 133, "Taiga M",                Taiga,           0.25, 0.8, Rain;
    SWAMPLAND_M             = 134, "Swampland M",            Swamp,            0.8, 0.9, Rain;
    ICE_PLAINS_SPIKES       = 140, "Ice Plains Spikes",      Snow,             0.0, 0.5, Snow;
    JUNGLE_M                = 149, "Jungle M",               Jungle,          0.95, 0.9, Rain;
    JUNGLE_EDGE_M           = 151, "JungleEdge M",           Jungle,          0.95, 0.8, Rain;
    BIRCH_FOREST_M          = 155, "Birch Forest M",         Forest,           0.6, 0.6, Rain;
    BIRCH_FOREST_HILLS_M    = 156, "Birch Forest Hills M",   Forest,           0.6, 0.6, Rain;
    ROOFED_FOREST_M         = 157, "Roofed Forest M",        Forest,           0.7, 0.8, Rain;
    COLD_TAIGA_M            = 158, "Cold Taiga M",           Taiga,           -0.5, 0.4, Snow;
    MEGA_SPRUCE_TAIGA       = 160, "Mega Spruce Taiga",      Taiga,           0.25, 0.8, Rain;
    REDWOOD_TAIGA_HILLS_M   = 161, "Redwood Taiga Hills M",  Taiga,           0.25, 0.8, Rain;
    EXTREME_HILLS_PLUS_M    = 162, "Extreme Hills+ M",       Hills,            0.2, 0.3, Rain;
    SAVANNA_M               = 163, "Savanna M",              Savanna,          1.1, 0.0, None;
    SAVANNA_PLATEAU_M       = 164, "Savanna Plateau M",      Savanna,          1.0, 0.0, None;
    MESA_BRYCE              = 165, "Mesa (Bryce)",           Mesa,             2.0, 0.0, None;
    MESA_PLATEAU_F_M        = 166, "Mesa Plateau F M",       Mesa,             2.0, 0.0, None;
    MESA_PLATEAU_M          = 167, "Mesa Plateau M",         Mesa,             2.0, 0.0, None;
}

// Chunk decoding and weather rendering are hot paths. Expand the sparse
// registry once at compile time. Unassigned IDs resolve to Plains.
pub(super) static BY_ID: [Biome; 256] = {
    let plains = ROWS[ids::PLAINS as usize];
    assert!(plains.id == ids::PLAINS);
    let mut table = [plains; 256];
    let mut i = 0;
    while i < ROWS.len() {
        let row = ROWS[i];
        table[row.id as usize] = row;
        i += 1;
    }
    table
};
