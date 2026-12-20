//! Deterministic vanilla 1.8.9 structure bounding-box queries for mob spawning
//! (Ocean Monument, Witch Hut, Nether Fortress).

use valkyria_core::BlockPos;

use crate::worldgen::{WorldGenRng, biomes as wg_biomes};

/// Deterministic Ocean Monument center `[wx, 39, wz]` overlapping `(chunk_x, chunk_z)`, matching
/// `OverworldGenerator::ocean_monument_origin` (`StructureOceanMonument`, grid 32, separation 5,
/// salt `10_387_313`, `41x23x41` footprint strictly in Deep Ocean `24`).
pub fn ocean_monument_origin_for_seed<FBiome>(
    world_seed: i64,
    chunk_x: i32,
    chunk_z: i32,
    get_biome: &mut FBiome,
) -> Option<[i32; 3]>
where
    FBiome: FnMut(i32, i32) -> u8,
{
    const SPACING: i32 = 32;
    const SPAN: i32 = SPACING - 5;
    let base_gx = chunk_x.div_euclid(SPACING);
    let base_gz = chunk_z.div_euclid(SPACING);
    let c_x0 = chunk_x * 16;
    let c_x1 = c_x0 + 15;
    let c_z0 = chunk_z * 16;
    let c_z1 = c_z0 + 15;

    for gx in (base_gx - 1)..=(base_gx + 1) {
        for gz in (base_gz - 1)..=(base_gz + 1) {
            let mut rng = WorldGenRng::new(
                (gx as i64)
                    .wrapping_mul(341_873_128_712)
                    .wrapping_add((gz as i64).wrapping_mul(132_897_987_541))
                    .wrapping_add(world_seed)
                    .wrapping_add(10_387_313),
            );
            let cx = gx * SPACING + (rng.next_int(SPAN) + rng.next_int(SPAN)) / 2;
            let cz = gz * SPACING + (rng.next_int(SPAN) + rng.next_int(SPAN)) / 2;
            let wx = cx * 16 + 8;
            let wz = cz * 16 + 8;
            if wx - 20 <= c_x1 && wx + 20 >= c_x0 && wz - 20 <= c_z1 && wz + 20 >= c_z0 {
                if get_biome(wx, wz) != wg_biomes::DEEP_OCEAN {
                    continue;
                }
                // Vanilla 1.8.9 StructureOceanMonument.java:69-76: center must be Deep Ocean (24),
                // and surrounding radius-29 footprint must be one of the 5 water biomes
                // {OCEAN(0), DEEP_OCEAN(24), RIVER(7), FROZEN_OCEAN(10), FROZEN_RIVER(11)}.
                let mut all_water = true;
                'footprint: for dz in [-29i32, -20, -10, 0, 10, 20, 29] {
                    for dx in [-29i32, -20, -10, 0, 10, 20, 29] {
                        let biome_id = get_biome(wx + dx, wz + dz);
                        if !matches!(
                            biome_id,
                            wg_biomes::OCEAN
                                | wg_biomes::DEEP_OCEAN
                                | wg_biomes::RIVER
                                | wg_biomes::FROZEN_OCEAN
                                | wg_biomes::FROZEN_RIVER
                        ) {
                            all_water = false;
                            break 'footprint;
                        }
                    }
                }
                if all_water {
                    return Some([wx, 39, wz]);
                }
            }
        }
    }
    None
}

/// Returns `true` if `pos` lies inside a deterministic Ocean Monument bounding box
/// (`[ox-20..=ox+20] x [39..=61] x [oz-20..=oz+20]` in Deep Ocean `24`), where Guardians (`68`)
/// replace the normal Overworld monster spawn list (`ChunkProviderGenerate.java:445`).
#[cfg(test)]
pub(super) fn is_in_ocean_monument<FBiome>(
    world_seed: i64,
    pos: BlockPos,
    get_biome: &mut FBiome,
) -> bool
where
    FBiome: FnMut(i32, i32) -> u8,
{
    if !(39..=61).contains(&pos.y) {
        return false;
    }
    let Some([ox, oy, oz]) = ocean_monument_origin_for_seed(
        world_seed,
        pos.x.div_euclid(16),
        pos.z.div_euclid(16),
        get_biome,
    ) else {
        return false;
    };
    (ox - 20..=ox + 20).contains(&pos.x)
        && (oy..=oy + 22).contains(&pos.y)
        && (oz - 20..=oz + 20).contains(&pos.z)
}

/// Zero-allocation deterministic Witch Hut (`SwampHut`) XZ origin check matching
/// `MapGenScatteredFeature` (`TEMPLE_GRID_SPACING = 32`, span `24`, salt `14_357_617`) and
/// `OverworldGenerator::witch_hut_origin` (`worldgen.rs:8132-8155`).
///
/// Returns `Some([ox, oz])` (with `7x9` footprint `[ox..=ox+6] x [oz..=oz+8]`) when a Witch Hut
/// overlaps `(chunk_x, chunk_z)` and its anchor biome at `(ox + 8, oz + 8)` is `SWAMPLAND (6)`.
pub fn witch_hut_xz_for_seed<FBiome>(
    world_seed: i64,
    chunk_x: i32,
    chunk_z: i32,
    get_biome: &mut FBiome,
) -> Option<[i32; 2]>
where
    FBiome: FnMut(i32, i32) -> u8,
{
    const SPACING: i32 = 32;
    const SPAN: i32 = 24;
    let base_gx = chunk_x.div_euclid(SPACING);
    let base_gz = chunk_z.div_euclid(SPACING);
    let c_x0 = chunk_x * 16;
    let c_x1 = c_x0 + 15;
    let c_z0 = chunk_z * 16;
    let c_z1 = c_z0 + 15;

    for gx in (base_gx - 1)..=(base_gx + 1) {
        for gz in (base_gz - 1)..=(base_gz + 1) {
            let mut rng = WorldGenRng::new(
                (gx as i64)
                    .wrapping_mul(341_873_128_712)
                    .wrapping_add((gz as i64).wrapping_mul(132_897_987_541))
                    .wrapping_add(world_seed)
                    .wrapping_add(14_357_617),
            );
            let cx = gx * SPACING + rng.next_int(SPAN);
            let cz = gz * SPACING + rng.next_int(SPAN);
            let ox = cx * 16;
            let oz = cz * 16;
            if ox <= c_x1 && ox + 6 >= c_x0 && oz <= c_z1 && oz + 8 >= c_z0 {
                if get_biome(ox + 8, oz + 8) == wg_biomes::SWAMPLAND {
                    return Some([ox, oz]);
                }
            }
        }
    }
    None
}

/// Returns `true` if `pos` lies inside a deterministic Witch Hut (`SwampHut`) bounding box
/// (`[ox..=ox+6] x [64..=78] x [oz..=oz+8]` in `SWAMPLAND`), where `MapGenScatteredFeature`
/// replaces the Overworld monster list exclusively with Witches (`66`, weight 1, pack 1..=1).
pub fn is_in_witch_hut<FBiome>(
    world_seed: i64,
    pos: BlockPos,
    get_biome: &mut FBiome,
) -> bool
where
    FBiome: FnMut(i32, i32) -> u8,
{
    if !(64..=78).contains(&pos.y) {
        return false;
    }
    let Some([ox, oz]) = witch_hut_xz_for_seed(
        world_seed,
        pos.x.div_euclid(16),
        pos.z.div_euclid(16),
        get_biome,
    ) else {
        return false;
    };
    (ox..=ox + 6).contains(&pos.x) && (oz..=oz + 8).contains(&pos.z)
}

/// Zero-allocation deterministic Nether Fortress bounding-box check matching the exact
/// vanilla 1.8.9 `MapGenNetherBridge` 16-chunk region formula (`NetherGenerator::nether_fortress_in_cell`):
/// `rx = cx >> 4`, `rz = cz >> 4`, `seed = ((rx ^ (rz << 4)) as i64) ^ world_seed`, discard
/// `next_i32()`, `next_int(3) == 0`, `fx = (rx << 4) + 4 + next_int(8)`,
/// `fz = (rz << 4) + 4 + next_int(8)`, `oy = 52 + next_int(11)`, `±68` XZ & `y in oy-4..=oy+18`.
#[inline]
pub fn is_in_nether_fortress_for_seed(world_seed: i64, pos: BlockPos) -> bool {
    let cx = pos.x.div_euclid(16);
    let cz = pos.z.div_euclid(16);
    let rx = cx >> 4;
    let rz = cz >> 4;
    let mut rng = WorldGenRng::new(((rx ^ rz.wrapping_shl(4)) as i64) ^ world_seed);
    let _ = rng.next_i32();
    if rng.next_int(3) != 0 {
        return false;
    }
    let fx = (rx << 4) + 4 + rng.next_int(8);
    let fz = (rz << 4) + 4 + rng.next_int(8);
    let oy = 52 + rng.next_int(11);
    let ox = fx * 16 + 8;
    let oz = fz * 16 + 8;
    ((ox - 68)..=(ox + 68)).contains(&pos.x)
        && ((oz - 68)..=(oz + 68)).contains(&pos.z)
        && ((oy - 4)..=(oy + 18)).contains(&pos.y)
}
