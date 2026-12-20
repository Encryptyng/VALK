//! Cell rules for climate, biome transitions, shores and rivers.
//! Inputs are signed because some layers work with climate flags or an empty river marker.

use super::rng::LayerRng;
use valkyria_core::biomes::{BiomeClass, BiomePrecipitation, find_biome, layer_ids::*};

const WARM: [i32; 6] = [DESERT, DESERT, DESERT, SAVANNA, SAVANNA, PLAINS];
const WARM_1_1: [i32; 6] = [DESERT, FOREST, EXTREME_HILLS, SWAMPLAND, PLAINS, TAIGA];
const MEDIUM: [i32; 6] = [FOREST, ROOFED_FOREST, EXTREME_HILLS, PLAINS, BIRCH_FOREST, SWAMPLAND];
const COOL: [i32; 4] = [FOREST, EXTREME_HILLS, TAIGA, PLAINS];
const ICE: [i32; 4] = [ICE_PLAINS, ICE_PLAINS, ICE_PLAINS, COLD_TAIGA];

#[inline]
fn oceanic(id: i32) -> bool {
    matches!(id, OCEAN | FROZEN_OCEAN | DEEP_OCEAN)
}

#[inline]
fn family(id: i32) -> Option<BiomeClass> {
    find_biome(id).map(|b| b.class)
}

/// Vanilla's mesa plateau comparison is asymmetric. The first operand is
/// the neighbor in most transition checks. Do not swap it with the center.
#[inline]
fn same_biome(a: i32, b: i32) -> bool {
    if a == b {
        true
    } else if matches!(a, MESA_PLATEAU_F | MESA_PLATEAU) {
        matches!(b, MESA_PLATEAU_F | MESA_PLATEAU)
    } else {
        family(a).is_some_and(|kind| Some(kind) == family(b))
    }
}

/// Extreme Hills belongs to the medium temperature band, which fits
/// beside any known biome. Unknown layer values cannot border it.
#[inline(always)]
pub(super) fn edge(center: i32, adjacent: [i32; 4]) -> i32 {
    if same_biome(center, EXTREME_HILLS) {
        return if adjacent.into_iter().all(|id| find_biome(id).is_some()) {
            center
        } else {
            EXTREME_HILLS_EDGE
        };
    }

    match center {
        MESA_PLATEAU_F | MESA_PLATEAU | MEGA_TAIGA => {
            if adjacent.into_iter().all(|id| same_biome(id, center)) {
                center
            } else if center == MEGA_TAIGA {
                TAIGA
            } else {
                MESA
            }
        }
        DESERT if adjacent.contains(&ICE_PLAINS) => EXTREME_HILLS_PLUS,
        SWAMPLAND
            if adjacent
                .into_iter()
                .any(|id| matches!(id, DESERT | COLD_TAIGA | ICE_PLAINS)) =>
        {
            PLAINS
        }
        SWAMPLAND if adjacent.contains(&JUNGLE) => JUNGLE_EDGE,
        _ => center,
    }
}

#[inline(always)]
pub(super) fn shore(center: i32, adjacent: [i32; 4]) -> i32 {
    let coastal = adjacent.into_iter().any(oceanic);
    let snowy = find_biome(center).is_some_and(|b| b.precipitation == BiomePrecipitation::Snow);
    match center {
        MUSHROOM_ISLAND => {
            if adjacent.contains(&OCEAN) {
                MUSHROOM_ISLAND_SHORE
            } else {
                center
            }
        }
        _ if family(center) == Some(BiomeClass::Jungle) => {
            let compatible = |id| family(id) == Some(BiomeClass::Jungle) || matches!(id, FOREST | TAIGA) || oceanic(id);
            if !adjacent.into_iter().all(compatible) {
                JUNGLE_EDGE
            } else if coastal {
                BEACH
            } else {
                center
            }
        }
        EXTREME_HILLS | EXTREME_HILLS_PLUS | EXTREME_HILLS_EDGE if coastal => STONE_BEACH,
        _ if snowy => {
            if !oceanic(center) && coastal {
                COLD_BEACH
            } else {
                center
            }
        }
        MESA | MESA_PLATEAU_F => {
            if coastal || adjacent.into_iter().all(|id| family(id) == Some(BiomeClass::Mesa)) {
                center
            } else {
                DESERT
            }
        }
        OCEAN | DEEP_OCEAN | RIVER | SWAMPLAND => center,
        _ if coastal => BEACH,
        _ => center,
    }
}

/// The diagonal scan order (NW, NE, SW, SE) determines which land cell
/// wins the reservoir sample. Each non-ocean neighbor consumes one draw.
/// Lazily initializes `rng` only when a random draw is actually needed.
#[inline(always)]
pub(super) fn add_island_lazy(center: i32, diagonals: [i32; 4], x: i64, z: i64, rng: &mut LayerRng) -> i32 {
    if center != 0 || diagonals == [0; 4] {
        if center > 0 && center != 4 && diagonals.contains(&0) {
            rng.init_chunk_seed(x, z);
            if rng.next_int(5) == 0 {
                return 0;
            }
        }
        return center;
    }

    rng.init_chunk_seed(x, z);
    let mut count = 0;
    let mut choice = 1;
    for cell in diagonals {
        if cell != 0 {
            count += 1;
            if rng.next_int(count) == 0 {
                choice = cell;
            }
        }
    }
    if rng.next_int(3) == 0 || choice == 4 { choice } else { 0 }
}

#[inline(always)]
pub(super) fn select_biome_lazy(raw: i32, fixed_biome: i32, legacy: bool, x: i64, z: i64, rng: &mut LayerRng) -> i32 {
    if fixed_biome >= 0 {
        return fixed_biome;
    }
    let special = raw & 0xF00 != 0;
    let band = raw & !0xF00;
    let choices: &[i32] = match band {
        MUSHROOM_ISLAND | OCEAN | DEEP_OCEAN | FROZEN_OCEAN => return band,
        1 if special => {
            rng.init_chunk_seed(x, z);
            return if rng.next_int(3) == 0 {
                MESA_PLATEAU
            } else {
                MESA_PLATEAU_F
            };
        }
        1 if legacy => &WARM_1_1,
        1 => &WARM,
        2 if special => return JUNGLE,
        2 => &MEDIUM,
        3 if special => return MEGA_TAIGA,
        3 => &COOL,
        4 => &ICE,
        _ => return MUSHROOM_ISLAND,
    };
    rng.init_chunk_seed(x, z);
    let idx = if choices.len() == 4 {
        rng.next_int_pow2_mask(3) as usize
    } else {
        rng.next_int(choices.len() as i32) as usize
    };
    choices[idx]
}

fn hill_variant(id: i32, rng: &mut LayerRng) -> i32 {
    match id {
        DESERT => DESERT_HILLS,
        FOREST => FOREST_HILLS,
        BIRCH_FOREST => BIRCH_FOREST_HILLS,
        ROOFED_FOREST => PLAINS,
        TAIGA => TAIGA_HILLS,
        MEGA_TAIGA => MEGA_TAIGA_HILLS,
        COLD_TAIGA => COLD_TAIGA_HILLS,
        PLAINS if rng.next_int(3) == 0 => FOREST_HILLS,
        PLAINS => FOREST,
        ICE_PLAINS => ICE_MOUNTAINS,
        JUNGLE => JUNGLE_HILLS,
        OCEAN => DEEP_OCEAN,
        EXTREME_HILLS => EXTREME_HILLS_PLUS,
        SAVANNA => SAVANNA_PLATEAU,
        _ if same_biome(id, MESA_PLATEAU_F) => MESA,
        DEEP_OCEAN if rng.next_int(3) == 0 => {
            if rng.next_int_pow2_mask(1) == 0 {
                PLAINS
            } else {
                FOREST
            }
        }
        _ => id,
    }
}

#[inline(always)]
pub(super) fn hills_lazy(
    center: i32,
    river: i32,
    sides: impl FnOnce() -> [i32; 4],
    x: i64,
    z: i64,
    rng: &mut LayerRng,
) -> i32 {
    let mutation = (river - 2) % 29;
    if center != 0 && river >= 2 && mutation == 1 && center < 128 {
        return if find_biome(center + 128).is_some() {
            center + 128
        } else {
            center
        };
    }
    rng.init_chunk_seed(x, z);
    // Consume this draw even on a forced mutation to preserve the variant choice.
    if rng.next_int(3) != 0 && mutation != 0 {
        return center;
    }
    let mut variant = hill_variant(center, rng);
    if variant == center {
        return center;
    }
    if mutation == 0 {
        if find_biome(variant + 128).is_none() {
            return center;
        }
        variant += 128;
    }

    let adjacent = sides();
    if adjacent.into_iter().filter(|&other| same_biome(other, center)).count() >= 3 {
        variant
    } else {
        center
    }
}

#[inline(always)]
pub(super) fn river(center: i32, adjacent: [i32; 4]) -> i32 {
    let filter = |v| if v >= 2 { 2 + (v & 1) } else { v };
    let c = filter(center);
    let [north, east, west, south] = adjacent.map(filter);
    // Evaluate all sides without short-circuit branches in the river grid.
    if (north == c) & (east == c) & (west == c) & (south == c) {
        -1
    } else {
        RIVER
    }
}

#[inline(always)]
pub(super) fn mix_river(center: i32, river: i32) -> i32 {
    if river != RIVER {
        return center;
    }
    match center {
        OCEAN | DEEP_OCEAN => center,
        ICE_PLAINS => FROZEN_RIVER,
        MUSHROOM_ISLAND | MUSHROOM_ISLAND_SHORE => MUSHROOM_ISLAND_SHORE,
        _ => RIVER,
    }
}
