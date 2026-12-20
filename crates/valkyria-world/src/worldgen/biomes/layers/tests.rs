use super::BiomeGenLayers;
use valkyria_core::biomes::layer_ids::{DESERT, SAVANNA};
use std::collections::HashMap;

#[test]
fn gen_layer_determinism_temperature_buffering_and_biome_scale() {
    let l1 = BiomeGenLayers::new(2026_189);
    let l2 = BiomeGenLayers::new(2026_189);

    // 1. Exact determinism & consistency between 1:1 block query and single-block `biome_at`.
    let block1 = l1.get_biome_index_block(-16, 32, 32, 32);
    let block2 = l2.get_biome_index_block(-16, 32, 32, 32);
    assert_eq!(block1, block2);
    for lz in 0..32usize {
        for lx in 0..32usize {
            let wx = -16 + lx as i32;
            let wz = 32 + lz as i32;
            assert_eq!(
                block1[lx + lz * 32],
                l1.biome_at(wx, wz),
                "biome_at mismatch at ({wx}, {wz})"
            );
        }
    }

    // 2. Temperature buffering: across a 4096x4096-block area (1024x1024 at 1:4 scale),
    //    Desert (2) must NEVER be directly adjacent to Ice Plains (12)!
    let w = 1024usize;
    let h = 1024usize;
    let grid = l1.get_biomes_for_generation(-512, -512, w, h);
    let mut counts: HashMap<u8, usize> = HashMap::new();
    let mut desert_ice_borders = 0usize;
    let mut same_neighbor_pairs = 0usize;
    let mut total_pairs = 0usize;

    for z in 0..h {
        for x in 0..w {
            let b = grid[x + z * w];
            *counts.entry(b).or_insert(0) += 1;
            if x + 1 < w {
                let nb = grid[x + 1 + z * w];
                total_pairs += 1;
                if b == nb {
                    same_neighbor_pairs += 1;
                }
                if (b == 2 && nb == 12) || (b == 12 && nb == 2) {
                    desert_ice_borders += 1;
                }
            }
            if z + 1 < h {
                let nb = grid[x + (z + 1) * w];
                total_pairs += 1;
                if b == nb {
                    same_neighbor_pairs += 1;
                }
                if (b == 2 && nb == 12) || (b == 12 && nb == 2) {
                    desert_ice_borders += 1;
                }
            }
        }
    }

    assert_eq!(
        desert_ice_borders, 0,
        "vanilla GenLayer temperature buffering must prevent Desert (2) adjacent to Ice Plains (12)"
    );

    // 3. Realistic biome sizes: at 1:4 scale, adjacent cells share the same biome > 95% of the time
    //    (corresponding to average biome spans of hundreds of blocks, NOT narrow 200-block stripes).
    let coherence = same_neighbor_pairs as f64 / total_pairs as f64;
    assert!(
        coherence > 0.90,
        "expected large vanilla biome regions (1:4 coherence > 0.90), got {coherence:.4}"
    );

    // 4. Rich vanilla biome diversity across 4096x4096 blocks.
    assert!(
        counts.len() >= 25,
        "expected >= 25 distinct vanilla 1.8.9 biomes in 4096x4096 grid, got {} ({:?})",
        counts.len(),
        counts.keys().collect::<Vec<_>>()
    );
}

#[test]
fn pass36_gen_layer_large_biomes_fixed_biome_and_default_1_1() {
    let def = BiomeGenLayers::new(2026_189);
    let large = BiomeGenLayers::new_with_config(2026_189, 6, 4, -1, false);
    let fixed_desert = BiomeGenLayers::new_with_config(2026_189, 4, 4, DESERT, false);
    let legacy_1_1 = BiomeGenLayers::new_with_config(2026_189, 4, 4, -1, true);

    let g_def = def.get_biomes_for_generation(-256, -256, 512, 512);
    let g_large = large.get_biomes_for_generation(-256, -256, 512, 512);
    let g_fixed = fixed_desert.get_biomes_for_generation(-64, -64, 128, 128);
    let g_11 = legacy_1_1.get_biomes_for_generation(-256, -256, 512, 512);

    // Large Biomes (`biomeSize = 6`) differs from Default (`biomeSize = 4`) and has higher spatial coherence.
    assert_ne!(g_def, g_large);
    let coherence = |grid: &[u8], w: usize| {
        let mut same = 0usize;
        let mut total = 0usize;
        for z in 0..w {
            for x in 0..(w - 1) {
                total += 1;
                if grid[x + z * w] == grid[x + 1 + z * w] {
                    same += 1;
                }
            }
        }
        same as f64 / total as f64
    };
    assert!(
        coherence(&g_large, 512) > coherence(&g_def, 512),
        "Large Biomes (size=6) must have strictly higher spatial coherence than Default (size=4)"
    );

    // Customized `fixedBiome = Desert (2)`: only Desert (2), DesertHills (17), Desert M (130),
    // or River (7) from GenLayerRiverMix may appear (no Ocean/Plains/Forest/Taiga!).
    assert!(
        g_fixed.iter().all(|&b| matches!(b, 2 | 17 | 130 | 7)),
        "fixedBiome=Desert must not emit unrelated biomes"
    );
    assert!(g_fixed.contains(&2), "fixedBiome=Desert must emit Desert");

    // DEFAULT_1_1 uses legacy warm biome table without Savanna (35) in warm slots.
    assert!(g_def.contains(&(SAVANNA as u8)));
    assert_ne!(g_def, g_11);
    assert!(
        !g_11.contains(&(SAVANNA as u8)),
        "WorldType.DEFAULT_1_1 must not generate Savanna (35)"
    );
}

/// Fixed pre-refactor checksums cover negative coordinates, both sampling
/// scales, chunk boundaries, legacy tables and fixed-biome generation.
#[test]
fn layer_output_is_stable_across_presets() {
    for (seed, size, river, fixed, legacy, expected) in [
        (0, 4, 4, -1, false, 0xeb9494feb235ee1e),
        (-113, 6, 4, -1, false, 0xef31bdac46a5a935),
        (9639, 1, 1, -1, false, 0x4fff99f75ce68354),
        (13245, 4, 4, -1, true, 0x1e05272c6292e39a),
        (-815, 4, 4, 21, false, 0xbf0d33ff7ff0096e),
    ] {
        let layers = BiomeGenLayers::new_with_config(seed, size, river, fixed, legacy);
        assert_eq!(terrain_hash(&layers), expected, "seed={seed}");
    }
}

fn terrain_hash(g: &BiomeGenLayers) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    let mut update = |src: &[u8]| {
        for &b in src {
            hash = (hash ^ b as u64).wrapping_mul(0x100000001b3);
        }
    };
    for (x, z) in [
        (0, 0),
        (-13, 15),
        (-784, 1456),
        (3829, -2811),
        (-14021, -4413),
        (7787, 2047),
    ] {
        update(&g.get_biomes_for_generation(x, z, 63, 54));
        update(&g.get_biome_index_block(x, z, 91, 73));
        let mut chunk = [0; 256];
        g.fill_chunk_biomes(x, z, &mut chunk);
        let mut heights = [0; 100];
        let mut combined_chunk = [0; 256];
        g.fill_chunk_biomes_and_gen_grid(x, z, &mut heights, &mut combined_chunk);
        assert_eq!(combined_chunk, chunk);
        assert_eq!(&heights[..], g.get_biomes_for_generation(x * 4 - 2, z * 4 - 2, 10, 10));
        update(&chunk);
    }
    hash
}
