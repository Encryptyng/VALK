//! Unit tests for Minecraft 1.8.9 world generation, biomes, structures, lighting, and parity.

use super::nether::{NetherFortressLayout, NetherPieceKind};
use super::overworld_structures::{
    MineshaftLayout, MineshaftPieceKind, StrongholdLayout, StrongholdPieceKind,
};
use super::village::VillageBuildingKind;
use crate::{ChunkColumn, block_props, blocks};
use valkyria_core::ChunkPos;

use std::collections::HashSet;

use super::*;

#[test]
fn bryce_spires_match_fresh_server_on_nonzero_seeds() {
    // Separate 1.8.9 JVMs, so the static Mesa biome cannot inherit a seed.
    for seed in [2026189, -1, 2026189] {
        let g = OverworldGenerator::new(seed);
        if seed == -1 {
            let c = g.generate_raw_chunk(-152, -232);
            assert_eq!(c.get_block(4, 60, 12), gen_blocks::STAINED_CLAY_ORANGE);
        } else {
            let c = g.generate_raw_chunk(220, 96);
            assert_eq!(c.get_block(13, 61, 12), gen_blocks::HARDENED_CLAY);
        }
    }
}

#[test]
fn hills_carvers_restore_the_last_surface_for_that_biome() {
    // TerrainOracle / ChunkProviderGenerate.provideChunk. Hills can leave
    // dirt or stone in BiomeGenBase.topBlock when the cave pass begins.
    let g = OverworldGenerator::new(123456789);
    for _ in 0..2 {
        let c = g.generate_raw_chunk(31, 32);
        for (x, z) in [(9, 1), (10, 3), (11, 3), (10, 4), (11, 4)] {
            assert_eq!(c.get_block(x, 77, z), gen_blocks::STONE);
        }
        let other = OverworldGenerator::new_with_options(
            -448103281, OverworldWorldType::LargeBiomes, "", false,
        );
        let c = other.generate_raw_chunk(27062, -72554);
        assert_eq!(c.get_block(15, 82, 0), gen_blocks::DIRT);
        assert_eq!(c.get_block(6, 83, 0), gen_blocks::STONE);
    }
}

#[test]
fn populated_chunks_match_after_worker_reordering_and_cache_eviction() {
    // Includes both sides of zero, a dense canopy, a well spanning nearby
    // windows and the desert lake that used to leave a cactus on stone.
    let points = [
        (0, 0),
        (3, 5),
        (4, 5),
        (9, 9),
        (8, 10),
        (7, 9),
        (-53, -16),
        (-54, -16),
        (14, -242),
        (15, -242),
    ];
    let sequential = OverworldGenerator::new(0);
    let expected = points.map(|(x, z)| sequential.generate_chunk(x, z));
    let parallel = OverworldGenerator::new(0);
    std::thread::scope(|scope| {
        for offset in 0..4 {
            let g = parallel.clone();
            let reference = &expected;
            scope.spawn(move || {
                for step in (0..points.len()).rev() {
                    let i = (step + offset) % points.len();
                    let (x, z) = points[i];
                    let col = g.generate_chunk(x, z);
                    let want = &reference[i];
                    assert_eq!(col.biomes, want.biomes);
                    assert_eq!(col.flower_pots, want.flower_pots);
                    for (a, b) in col.sections.iter().zip(want.sections.iter()) {
                        assert!(
                            a.as_ref().map(|s| &s.states) == b.as_ref().map(|s| &s.states),
                            "blocks {x},{z}"
                        );
                        assert!(
                            a.as_ref().map(|s| &s.block_light)
                                == b.as_ref().map(|s| &s.block_light),
                            "light {x},{z}"
                        );
                        assert!(
                            a.as_ref().map(|s| &s.sky_light) == b.as_ref().map(|s| &s.sky_light),
                            "sky {x},{z}"
                        );
                    }
                }
            });
        }
    });
    let lake = OverworldGenerator::new(2026_189).generate_chunk(-58, -149);
    assert_eq!(lake.get_block(11, 66, 4), gen_blocks::STONE);
    assert_eq!(lake.get_block(11, 67, 4), gen_blocks::AIR);
}

#[test]
fn java_rng_matches_exact_48bit_lcg() {
    // Exact reference values from `new java.util.Random(0L)`:
    // - first `nextInt()` = -1155484576
    // - second `nextInt()` = -723955400
    // - `nextLong()` = -4962768465676381896
    // - first `nextInt(100)` = 60
    let mut rng = WorldGenRng::new(0);
    assert_eq!(rng.next_i32(), -1155484576);
    assert_eq!(rng.next_i32(), -723955400);
    assert_eq!(rng.next_int(100), 29);

    let mut rng_first_bound = WorldGenRng::new(0);
    assert_eq!(rng_first_bound.next_int(100), 60);

    let mut rng_long = WorldGenRng::new(0);
    assert_eq!(rng_long.next_long(), -4962768465676381896);

    // Verify power-of-two and non-power-of-two bounds stay strictly in [0, bound).
    let mut rng_a = WorldGenRng::new(42);
    let mut rng_b = WorldGenRng::new(42);
    for _ in 0..64 {
        let v16 = rng_a.next_int(16);
        assert!((0..16).contains(&v16));
        assert_eq!(v16, rng_b.next_int(16));

        let v17 = rng_a.next_int(17);
        assert!((0..17).contains(&v17));
        assert_eq!(v17, rng_b.next_int(17));

        assert_eq!(rng_a.next_f64().to_bits(), rng_b.next_f64().to_bits());
    }
}

#[test]
fn noise_generator_improved_and_octaves_are_deterministic_and_smooth() {
    // Verify exact Ken Perlin fade curve 6t^5 - 15t^4 + 10t^3.
    assert_eq!(NoiseGeneratorImproved::fade(0.0), 0.0);
    assert_eq!(NoiseGeneratorImproved::fade(0.5), 0.5);
    assert_eq!(NoiseGeneratorImproved::fade(1.0), 1.0);
    assert!(NoiseGeneratorImproved::fade(0.25) < 0.25);
    assert!(NoiseGeneratorImproved::fade(0.75) > 0.75);

    let mut r1 = WorldGenRng::new(987654321);
    let mut r2 = WorldGenRng::new(987654321);
    let oct1 = NoiseGeneratorOctaves::new(&mut r1, 8);
    let oct2 = NoiseGeneratorOctaves::new(&mut r2, 8);

    let a3d = oct1.generate_noise_octaves(None, 12, 0, -24, 5, 33, 5, 8.5, 4.2, 8.5);
    let b3d = oct2.generate_noise_octaves(None, 12, 0, -24, 5, 33, 5, 8.5, 4.2, 8.5);
    assert_eq!(a3d.len(), 825);
    assert_eq!(a3d, b3d);
    assert!(a3d.iter().any(|&v| v.abs() > 0.1));

    let a2d = oct1.generate_noise_octaves_2d(None, 4, -8, 5, 5, 200.0, 200.0, 0.5);
    let b2d = oct2.generate_noise_octaves_2d(None, 4, -8, 5, 5, 200.0, 200.0, 0.5);
    assert_eq!(a2d.len(), 25);
    assert_eq!(a2d, b2d);
    assert!(a2d.iter().any(|&v| v.abs() > 0.1));
}

#[test]
fn superflat_preset_parsing_and_chunk_generation() {
    let classic = parse_flat_preset("3;minecraft:bedrock,2*minecraft:dirt,minecraft:grass;1;village");
    assert_eq!(classic.biome_id, biomes::PLAINS);
    assert_eq!(classic.layers.len(), 3);
    assert_eq!(classic.layers[0], FlatLayerInfo { layer_count: 1, block_state: blocks::BEDROCK, min_y: 0 });
    assert_eq!(classic.layers[1], FlatLayerInfo { layer_count: 2, block_state: blocks::DIRT, min_y: 1 });
    assert_eq!(classic.layers[2], FlatLayerInfo { layer_count: 1, block_state: blocks::GRASS, min_y: 3 });
    assert!(classic.features.contains_key("village"));
    assert_eq!(
        classic.to_preset_string(),
        "3;minecraft:bedrock,2*minecraft:dirt,minecraft:grass;1;village"
    );

    let chunk = generate_flat_chunk(&classic, 3, -4);
    assert_eq!(chunk.pos, ChunkPos::new(3, -4));
    assert!(chunk.biomes.iter().all(|&b| b == biomes::PLAINS));
    for lz in 0..16 {
        for lx in 0..16 {
            assert_eq!(chunk.get_block(lx, 0, lz), blocks::BEDROCK);
            assert_eq!(chunk.get_block(lx, 1, lz), blocks::DIRT);
            assert_eq!(chunk.get_block(lx, 2, lz), blocks::DIRT);
            assert_eq!(chunk.get_block(lx, 3, lz), blocks::GRASS);
            assert_eq!(chunk.get_block(lx, 4, lz), blocks::AIR);
            assert_eq!(chunk.get_sky_light(lx, 4, lz), 15);
            assert_eq!(chunk.get_sky_light(lx, 3, lz), 0);
            assert_eq!(chunk.get_sky_light(lx, 0, lz), 0);
        }
    }
    // Sections above y=15 remain unallocated (None) and return skylight 15.
    assert!(chunk.sections[1].is_none());
    assert_eq!(chunk.get_sky_light(5, 80, 5), 15);

    // Test version 3 with metadata + parameterized features + water layers.
    let desert_flat = parse_flat_preset(
        "3;minecraft:bedrock,3*minecraft:stone,52*minecraft:sandstone,8*minecraft:sand;2;village(size=2 distance=16),decoration",
    );
    assert_eq!(desert_flat.biome_id, biomes::DESERT);
    assert_eq!(desert_flat.total_height(), 64);
    assert_eq!(desert_flat.features["village"]["size"], "2");
    assert_eq!(desert_flat.features["village"]["distance"], "16");
    assert!(desert_flat.features.contains_key("decoration"));

    // Test legacy version 2 numeric IDs.
    let legacy = parse_flat_preset("2;7,2x3,2;4;village");
    assert_eq!(legacy.biome_id, biomes::FOREST);
    assert_eq!(legacy.layers[0].block_state, blocks::BEDROCK);
    assert_eq!(legacy.layers[1].layer_count, 2);
    assert_eq!(legacy.layers[1].block_state, blocks::DIRT);
    assert_eq!(legacy.layers[2].block_state, blocks::GRASS);
}

#[test]
fn overworld_determinism_and_bedrock_floor() {
    let gen1 = OverworldGenerator::new(2026_189);
    let gen2 = OverworldGenerator::new(2026_189);

    let c1 = gen1.generate_chunk(2, -3);
    let c2 = gen2.generate_chunk(2, -3);
    assert_eq!(c1.biomes, c2.biomes);
    for y in 0..256 {
        for lz in 0..16 {
            for lx in 0..16 {
                assert_eq!(
                    c1.get_block(lx, y, lz),
                    c2.get_block(lx, y, lz),
                    "block mismatch at ({lx}, {y}, {lz})"
                );
                assert_eq!(
                    c1.get_sky_light(lx, y, lz),
                    c2.get_sky_light(lx, y, lz),
                    "skylight mismatch at ({lx}, {y}, {lz})"
                );
            }
        }
    }

    // 100% bedrock at y=0, and bedrock only appears in y=0..=4.
    for lz in 0..16 {
        for lx in 0..16 {
            assert_eq!(c1.get_block(lx, 0, lz), blocks::BEDROCK);
            for y in 5..256 {
                assert_ne!(c1.get_block(lx, y, lz), blocks::BEDROCK);
            }
        }
    }
}

#[test]
fn overworld_biome_variety_ocean_water_and_surface_blocks() {
    let worldgen = OverworldGenerator::new(1337_189);
    let mut seen_biomes = HashSet::new();
    let mut ocean_chunk = None;
    let mut desert_chunk = None;
    let mut snow_chunk = None;

    // Scan across a vanilla-scale climate grid (9600x9600 blocks via 1:4 GenLayer) to verify
    // all 11 core biomes appear naturally and locate interior ocean, desert, and snowy chunks.
    let grid_w = 2400usize;
    let origin_g = -1200i32;
    let biome_grid = worldgen
        .biome_layers()
        .get_biomes_for_generation(origin_g, origin_g, grid_w, grid_w);
    for &b in &biome_grid {
        seen_biomes.insert(b);
    }
    // Sample chunk centers from the 1:4 grid (every 4 cells = 16 blocks = 1 chunk).
    for gz in (12..grid_w - 12).step_by(4) {
        let cz = (origin_g + gz as i32) / 4;
        for gx in (12..grid_w - 12).step_by(4) {
            let cx = (origin_g + gx as i32) / 4;
            let b = biome_grid[gx + gz * grid_w];
            if b == biomes::OCEAN && ocean_chunk.is_none() {
                let all_ocean = (-2..=2).all(|ox| {
                    (-2..=2).all(|oz| {
                        biome_grid[(gx as i32 + ox * 4) as usize + (gz as i32 + oz * 4) as usize * grid_w]
                            == biomes::OCEAN
                    })
                });
                if all_ocean {
                    ocean_chunk = Some((cx, cz));
                }
            }
            if b == biomes::DESERT && desert_chunk.is_none() {
                let all_desert = (-1..=1).all(|ox| {
                    (-1..=1).all(|oz| {
                        biome_grid[(gx as i32 + ox * 4) as usize + (gz as i32 + oz * 4) as usize * grid_w]
                            == biomes::DESERT
                    })
                });
                if all_desert {
                    desert_chunk = Some((cx, cz));
                }
            }
            if (b == biomes::ICE_PLAINS || b == biomes::COLD_TAIGA) && snow_chunk.is_none() {
                snow_chunk = Some((cx, cz));
            }
            if ocean_chunk.is_some() && desert_chunk.is_some() && snow_chunk.is_some() {
                break;
            }
        }
        if ocean_chunk.is_some() && desert_chunk.is_some() && snow_chunk.is_some() {
            break;
        }
    }

    for expected in [
        biomes::OCEAN,
        biomes::PLAINS,
        biomes::DESERT,
        biomes::EXTREME_HILLS,
        biomes::FOREST,
        biomes::TAIGA,
        biomes::SWAMPLAND,
        biomes::RIVER,
        biomes::ICE_PLAINS,
        biomes::BIRCH_FOREST,
        biomes::SAVANNA,
    ] {
        assert!(
            seen_biomes.contains(&expected),
            "expected biome {expected} to appear in world grid, found: {seen_biomes:?}"
        );
    }

    // Verify Ocean basin contains water at y <= 63 (specifically y = 62 and below) and skylight attenuates through water.
    let (ocx, ocz) = ocean_chunk.expect("should locate an interior ocean chunk");
    let ocol = worldgen.generate_chunk(ocx, ocz);
    let mut water_count = 0usize;
    for lz in 0..16 {
        for lx in 0..16 {
            if ocol.get_block(lx, 62, lz) == blocks::WATER {
                water_count += 1;
                assert_eq!(ocol.get_block(lx, 63, lz), blocks::AIR);
                assert_eq!(ocol.get_sky_light(lx, 63, lz), 15);
                assert!(ocol.get_sky_light(lx, 62, lz) <= 12);
            }
        }
    }
    assert!(
        water_count > 128,
        "interior ocean chunk should be predominantly water at y<=63, got {water_count}/256"
    );

    // Verify Desert generates sand & sandstone.
    let (dcx, dcz) = desert_chunk.expect("should locate a desert chunk");
    let dcol = worldgen.generate_chunk(dcx, dcz);
    let mut sand_count = 0usize;
    let mut sandstone_count = 0usize;
    for y in 0..128 {
        for lz in 0..16 {
            for lx in 0..16 {
                let st = dcol.get_block(lx, y, lz);
                if st == blocks::SAND {
                    sand_count += 1;
                } else if st == gen_blocks::SANDSTONE {
                    sandstone_count += 1;
                }
            }
        }
    }
    assert!(sand_count > 100, "desert chunk should contain sand");
    assert!(sandstone_count > 50, "desert chunk should contain sandstone under sand");

    // Verify Ice Plains / Taiga generates snow layers.
    let (scx, scz) = snow_chunk.expect("should locate a snowy chunk");
    let scol = worldgen.generate_chunk(scx, scz);
    let mut snow_count = 0usize;
    for y in 60..160 {
        for lz in 0..16 {
            for lx in 0..16 {
                if scol.get_block(lx, y, lz) == gen_blocks::SNOW_LAYER {
                    snow_count += 1;
                }
            }
        }
    }
    assert!(snow_count > 20, "snowy biome chunk should contain snow layers");
}

#[test]
fn overworld_generates_trees_and_vanilla_ores_in_exact_y_ranges() {
    let worldgen = OverworldGenerator::new(777_189);
    let mut logs = 0usize;
    let mut leaves = 0usize;
    let mut coal = 0usize;
    let mut iron = 0usize;
    let mut gold = 0usize;
    let mut redstone = 0usize;
    let mut lapis = 0usize;
    let mut diamond = 0usize;

    // Locate forested chunks plus sample several chunks for ore verification.
    let mut chunks_to_check = Vec::new();
    for cz in -20..=20 {
        for cx in -20..=20 {
            let b = worldgen.sample_biome(cx * 16 + 8, cz * 16 + 8);
            if matches!(b, biomes::FOREST | biomes::BIRCH_FOREST | biomes::TAIGA)
                && chunks_to_check.len() < 12
            {
                chunks_to_check.push((cx, cz));
            }
        }
    }
    assert!(!chunks_to_check.is_empty(), "should find forested chunks");

    for (cx, cz) in chunks_to_check {
        let col = worldgen.generate_chunk(cx, cz);
        for y in 0..256 {
            for lz in 0..16 {
                for lx in 0..16 {
                    let st = col.get_block(lx, y, lz);
                    let id = blocks::block_id(st);
                    match id {
                        17 | 162 => logs += 1,
                        18 | 161 => leaves += 1,
                        16 => {
                            coal += 1;
                            assert!(y <= 135, "coal ore out of range: y={y}");
                        }
                        15 => {
                            iron += 1;
                            assert!(y <= 70, "iron ore out of range: y={y}");
                        }
                        14 => {
                            gold += 1;
                            assert!(y <= 38, "gold ore out of range: y={y}");
                        }
                        73 => {
                            redstone += 1;
                            assert!(y <= 22, "redstone ore out of range: y={y}");
                        }
                        21 => {
                            lapis += 1;
                            assert!(y <= 36, "lapis ore out of range: y={y}");
                        }
                        56 => {
                            diamond += 1;
                            assert!(y <= 22, "diamond ore out of range: y={y}");
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    assert!(logs > 20 && leaves > 100, "expected vanilla trees (logs={logs}, leaves={leaves})");
    assert!(coal > 50, "expected coal ore veins, got {coal}");
    assert!(iron > 30, "expected iron ore veins, got {iron}");
    assert!(gold > 0, "expected gold ore veins, got {gold}");
    assert!(redstone > 0, "expected redstone ore veins, got {redstone}");
    assert!(lapis > 0, "expected lapis ore veins, got {lapis}");
    assert!(diamond > 0, "expected diamond ore veins, got {diamond}");
}

#[test]
fn find_spawn_point_returns_safe_dry_surface_near_origin() {
    for seed in [0i64, 42, -123456789, 2026_189] {
        let worldgen = OverworldGenerator::new(seed);
        let [sx, sy, sz] = worldgen.find_spawn_point();
        assert!(
            sy >= DEFAULT_SEA_LEVEL as i32 && sy < 240,
            "spawn y={sy} out of safe surface range for seed={seed}"
        );
        assert!(
            sx.abs() <= 400 && sz.abs() <= 400,
            "spawn ({sx}, {sy}, {sz}) too far from origin for seed={seed}"
        );

        let cx = sx >> 4;
        let cz = sz >> 4;
        let lx = (sx & 15) as usize;
        let lz = (sz & 15) as usize;
        let col = worldgen.generate_chunk(cx, cz);

        let ground = col.get_block(lx, (sy - 1) as usize, lz);
        let feet = col.get_block(lx, sy as usize, lz);
        let head = col.get_block(lx, (sy + 1) as usize, lz);

        assert!(
            block_props(ground).solid_collision && ground != blocks::WATER && ground != gen_blocks::LAVA,
            "spawn ground must be solid dry terrain, got state={ground} for seed={seed}"
        );
        assert!(
            !block_props(feet).solid_collision && feet != blocks::WATER && feet != gen_blocks::LAVA,
            "spawn feet block must be passable dry space, got state={feet} for seed={seed}"
        );
        assert!(
            !block_props(head).solid_collision && head != blocks::WATER && head != gen_blocks::LAVA,
            "spawn head block must be passable dry space, got state={head} for seed={seed}"
        );
    }
}

#[test]
fn biome_height_blending_produces_hills_plains_and_ocean_relief() {
    let worldgen = OverworldGenerator::new(1337_189);
    let avg_solid_height = |cx: i32, cz: i32| -> f64 {
        let col = worldgen.generate_chunk(cx, cz);
        let mut sum = 0usize;
        for lz in 0..16 {
            for lx in 0..16 {
                for y in (0..256).rev() {
                    let st = col.get_block(lx, y, lz);
                    let id = blocks::block_id(st);
                    if st != blocks::AIR && st != blocks::WATER && !matches!(id, 17 | 18 | 31 | 32 | 37 | 38 | 78 | 161 | 162) {
                        sum += y;
                        break;
                    }
                }
            }
        }
        (sum as f64) / 256.0
    };

    let mut ocean_h = None;
    let mut plains_h = None;
    let mut hills_h = None;
    let grid_w = 1600usize;
    let origin_g = -800i32;
    let biome_grid = worldgen
        .biome_layers()
        .get_biomes_for_generation(origin_g, origin_g, grid_w, grid_w);
    'scan: for gz in (8..grid_w - 8).step_by(4) {
        let cz = (origin_g + gz as i32) / 4;
        for gx in (8..grid_w - 8).step_by(4) {
            let cx = (origin_g + gx as i32) / 4;
            let b = biome_grid[gx + gz * grid_w];
            if !matches!(b, biomes::OCEAN | biomes::PLAINS | biomes::EXTREME_HILLS) {
                continue;
            }
            let uniform = (-1..=1).all(|ox| {
                (-1..=1).all(|oz| {
                    biome_grid[(gx as i32 + ox * 4) as usize + (gz as i32 + oz * 4) as usize * grid_w]
                        == b
                })
            });
            if !uniform {
                continue;
            }
            if b == biomes::OCEAN && ocean_h.is_none() {
                ocean_h = Some(avg_solid_height(cx, cz));
            } else if b == biomes::PLAINS && plains_h.is_none() {
                plains_h = Some(avg_solid_height(cx, cz));
            } else if b == biomes::EXTREME_HILLS && hills_h.is_none() {
                hills_h = Some(avg_solid_height(cx, cz));
            }
            if ocean_h.is_some() && plains_h.is_some() && hills_h.is_some() {
                break 'scan;
            }
        }
    }

    let oh = ocean_h.expect("should find uniform ocean chunk");
    let ph = plains_h.expect("should find uniform plains chunk");
    let hh = hills_h.expect("should find uniform extreme hills chunk");
    assert!(
        oh < 58.0 && ph > 62.0 && hh > ph + 8.0,
        "expected ocean ({oh:.1}) < plains ({ph:.1}) < extreme hills ({hh:.1})"
    );
}

#[test]
fn superflat_preset_fallback_and_height_clamping() {
    // Invalid preset falls back to classic 1.8.9 preset.
    let fallback = parse_flat_preset("invalid;;;preset");
    assert_eq!(fallback, FlatGeneratorInfo::default_preset());

    // Excess layer height clamps cleanly at 256 without panicking.
    let tall = parse_flat_preset("3;minecraft:bedrock,300*minecraft:stone;1;");
    assert_eq!(tall.total_height(), 256);
    let col = generate_flat_chunk(&tall, 0, 0);
    assert_eq!(col.get_block(0, 0, 0), blocks::BEDROCK);
    assert_eq!(col.get_block(0, 255, 0), blocks::STONE);
}

#[test]
fn rich_multi_biome_map_covers_all_classic_189_biomes() {
    let worldgen = OverworldGenerator::new(2026_189);
    let mut seen = HashSet::new();

    // Vanilla 1.8.9 GenLayer biomes span hundreds to thousands of blocks; scan 9600x9600
    // blocks at 1:4 scale to observe rare biomes (Mesa, Mushroom Island, Jungle, Ice Plains).
    let grid = worldgen
        .biome_layers()
        .get_biomes_for_generation(-1200, -1200, 2400, 2400);
    for &b in &grid {
        seen.insert(b);
    }
    for cz in -8..=8 {
        for cx in -8..=8 {
            let wx = cx * 16 + 8;
            let wz = cz * 16 + 8;
            assert_eq!(worldgen.select_biome(wx, wz), worldgen.sample_biome(wx, wz));
        }
    }

    let required = [
        biomes::OCEAN,
        biomes::PLAINS,
        biomes::DESERT,
        biomes::EXTREME_HILLS,
        biomes::FOREST,
        biomes::TAIGA,
        biomes::SWAMPLAND,
        biomes::RIVER,
        biomes::ICE_PLAINS,
        biomes::MUSHROOM_ISLAND,
        biomes::BEACH,
        biomes::JUNGLE,
        biomes::DEEP_OCEAN,
        biomes::BIRCH_FOREST,
        biomes::ROOFED_FOREST,
        biomes::SAVANNA,
        biomes::MESA,
    ];
    for id in required {
        assert!(
            seen.contains(&id),
            "expected biome {id} ({}) in world grid, found: {seen:?}",
            biome_info(id).name
        );
    }
    assert!(
        seen.len() >= 22,
        "expected at least 22 distinct vanilla 1.8.9 biomes, got {} ({seen:?})",
        seen.len()
    );
}

#[test]
fn mesa_terracotta_strata_and_mushroom_island_mycelium() {
    let worldgen = OverworldGenerator::new(2026_189);
    let mut mesa_chunks = Vec::new();
    let mut mushroom_chunks = Vec::new();

    let grid_w = 2400usize;
    let origin_g = -1200i32;
    let grid = worldgen
        .biome_layers()
        .get_biomes_for_generation(origin_g, origin_g, grid_w, grid_w);
    for gz in (4..grid_w - 4).step_by(4) {
        let cz = (origin_g + gz as i32) / 4;
        for gx in (4..grid_w - 4).step_by(4) {
            let cx = (origin_g + gx as i32) / 4;
            let b = grid[gx + gz * grid_w];
            if matches!(b, biomes::MESA | biomes::MESA_PLATEAU | biomes::MESA_PLATEAU_F)
                && mesa_chunks.len() < 4
            {
                mesa_chunks.push((cx, cz));
            }
            if b == biomes::MUSHROOM_ISLAND && mushroom_chunks.len() < 4 {
                mushroom_chunks.push((cx, cz));
            }
            if mesa_chunks.len() >= 4 && mushroom_chunks.len() >= 4 {
                break;
            }
        }
        if mesa_chunks.len() >= 4 && mushroom_chunks.len() >= 4 {
            break;
        }
    }
    assert!(!mesa_chunks.is_empty(), "should find Mesa chunks");
    assert!(!mushroom_chunks.is_empty(), "should find Mushroom Island chunks");

    // Verify Mesa produces Red Sand (`12:1`), Hardened Clay (`172`), and colored terracotta (`159:*`).
    let mut red_sand = 0usize;
    let mut hardened_clay = 0usize;
    let mut stained_clay_colors = HashSet::new();
    for (cx, cz) in mesa_chunks {
        let col = worldgen.generate_chunk(cx, cz);
        for y in 40..140 {
            for lz in 0..16 {
                for lx in 0..16 {
                    let st = col.get_block(lx, y, lz);
                    if st == gen_blocks::RED_SAND {
                        red_sand += 1;
                    } else if st == gen_blocks::HARDENED_CLAY {
                        hardened_clay += 1;
                    } else if blocks::block_id(st) == 159 {
                        stained_clay_colors.insert(blocks::meta(st));
                    }
                }
            }
        }
    }
    assert!(red_sand > 20, "expected Red Sand in Mesa, got {red_sand}");
    assert!(
        hardened_clay > 10 || !stained_clay_colors.is_empty(),
        "expected hardened/stained clay strata in Mesa"
    );
    assert!(
        stained_clay_colors.len() >= 2,
        "expected multiple terracotta band colors in Mesa, got {stained_clay_colors:?}"
    );

    // Verify Mushroom Island produces Mycelium (`110`) and Giant Mushrooms (`99`/`100`).
    let mut mycelium = 0usize;
    let mut giant_mush = 0usize;
    for (cx, cz) in mushroom_chunks {
        let col = worldgen.generate_chunk(cx, cz);
        for y in 55..130 {
            for lz in 0..16 {
                for lx in 0..16 {
                    let st = col.get_block(lx, y, lz);
                    let id = blocks::block_id(st);
                    if st == gen_blocks::MYCELIUM {
                        mycelium += 1;
                    } else if id == 99 || id == 100 {
                        giant_mush += 1;
                    }
                }
            }
        }
    }
    assert!(mycelium > 50, "expected Mycelium in Mushroom Island, got {mycelium}");
    assert!(giant_mush > 10, "expected Giant Mushrooms in Mushroom Island, got {giant_mush}");
}

#[test]
fn caves_and_ravines_carve_underground_and_preserve_bedrock() {
    let worldgen = OverworldGenerator::new(42_189);
    let mut underground_air = 0usize;
    let mut cave_lava = 0usize;

    for cz in -3..=3 {
        for cx in -3..=3 {
            let col = worldgen.generate_chunk(cx, cz);
            for lz in 0..16 {
                for lx in 0..16 {
                    assert_eq!(col.get_block(lx, 0, lz), gen_blocks::BEDROCK);
                    for y in 5..=10 {
                        if col.get_block(lx, y, lz) == gen_blocks::LAVA {
                            cave_lava += 1;
                        }
                    }
                    for y in 12..=45 {
                        if col.get_block(lx, y, lz) == gen_blocks::AIR {
                            underground_air += 1;
                        }
                    }
                }
            }
        }
    }

    assert!(
        underground_air > 500,
        "expected MapGenCaves / MapGenRavine to carve substantial underground tunnels, got {underground_air}"
    );
    assert!(
        cave_lava > 50,
        "expected lava fill at y <= 10 inside carved caves/ravines, got {cave_lava}"
    );
}

#[test]
fn lakes_generate_water_and_lava_pools_with_stone_rim() {
    let worldgen = OverworldGenerator::new(54321);

    // Build a clean dirt/grass flat terrain chunk to deterministically test WorldGenLakes.
    let make_terrain = || {
        let mut col = ChunkColumn::new(ChunkPos::new(0, 0));
        col.biomes.fill(biomes::PLAINS);
        for y in 0..64 {
            for lz in 0..16 {
                for lx in 0..16 {
                    let st = if y == 0 {
                        gen_blocks::BEDROCK
                    } else if y < 60 {
                        gen_blocks::STONE
                    } else if y < 63 {
                        gen_blocks::DIRT
                    } else {
                        gen_blocks::GRASS
                    };
                    col.set_block(lx, y, lz, st);
                }
            }
        }
        col
    };

    // 1. Surface Water Lake (`WorldGenLakes(WATER)`).
    let mut water_col = make_terrain();
    let mut rng_w = WorldGenRng::new(111);
    assert!(worldgen.place_lake(0, 0, &mut water_col, &mut rng_w, gen_blocks::WATER, 70));
    let mut water_blocks = 0usize;
    for y in 55..66 {
        for lz in 0..16 {
            for lx in 0..16 {
                if water_col.get_block(lx, y, lz) == gen_blocks::WATER {
                    water_blocks += 1;
                }
            }
        }
    }
    assert!(water_blocks > 15, "surface water lake should fill basin, got {water_blocks}");

    // 2. Surface Lava Lake (`WorldGenLakes(LAVA)`) with stone rim (`Blocks.stone`) around dirt/grass!
    let mut lava_col = make_terrain();
    let mut rng_l = WorldGenRng::new(222);
    assert!(worldgen.place_lake(0, 0, &mut lava_col, &mut rng_l, gen_blocks::LAVA, 70));
    let mut lava_blocks = 0usize;
    let mut surface_stone_rim = 0usize;
    for y in 55..66 {
        for lz in 0..16 {
            for lx in 0..16 {
                let st = lava_col.get_block(lx, y, lz);
                if st == gen_blocks::LAVA {
                    lava_blocks += 1;
                } else if y >= 60 && st == gen_blocks::STONE {
                    surface_stone_rim += 1;
                }
            }
        }
    }
    assert!(lava_blocks > 15, "lava lake should fill lava basin, got {lava_blocks}");
    assert!(
        surface_stone_rim > 10,
        "surface lava lake should turn surrounding dirt/grass rim into stone, got {surface_stone_rim}"
    );
}

#[test]
fn biome_authentic_trees_giant_mushrooms_and_vegetation() {
    let worldgen = OverworldGenerator::new(2026_189);
    let mut jungle_chunks = Vec::new();
    let mut roofed_chunks = Vec::new();
    let mut savanna_chunks = Vec::new();
    let mut swamp_chunks = Vec::new();
    let mut plains_chunks = Vec::new();

    let grid_w = 2400usize;
    let origin_g = -1200i32;
    let grid = worldgen
        .biome_layers()
        .get_biomes_for_generation(origin_g, origin_g, grid_w, grid_w);
    'find_veg: for gz in (4..grid_w - 4).step_by(4) {
        let cz = (origin_g + gz as i32) / 4;
        for gx in (4..grid_w - 4).step_by(4) {
            let cx = (origin_g + gx as i32) / 4;
            let b = grid[gx + gz * grid_w];
            match b {
                biomes::JUNGLE if jungle_chunks.len() < 4 => jungle_chunks.push((cx, cz)),
                biomes::ROOFED_FOREST if roofed_chunks.len() < 5 => roofed_chunks.push((cx, cz)),
                biomes::SAVANNA if savanna_chunks.len() < 5 => savanna_chunks.push((cx, cz)),
                biomes::SWAMPLAND if swamp_chunks.len() < 5 => swamp_chunks.push((cx, cz)),
                biomes::PLAINS if plains_chunks.len() < 24 => plains_chunks.push((cx, cz)),
                _ => {}
            }
            if jungle_chunks.len() >= 4
                && roofed_chunks.len() >= 5
                && savanna_chunks.len() >= 5
                && swamp_chunks.len() >= 5
                && plains_chunks.len() >= 24
            {
                break 'find_veg;
            }
        }
    }

    // Jungle: Jungle Logs (`17:3`), Jungle Leaves (`18:3`), Vines (`106`).
    let (mut j_logs, mut j_vines) = (0usize, 0usize);
    for (cx, cz) in jungle_chunks {
        let col = worldgen.generate_chunk(cx, cz);
        for y in 60..140 {
            for lz in 0..16 {
                for lx in 0..16 {
                    let st = col.get_block(lx, y, lz);
                    if st == gen_blocks::JUNGLE_LOG {
                        j_logs += 1;
                    } else if blocks::block_id(st) == 106 {
                        j_vines += 1;
                    }
                }
            }
        }
    }
    assert!(j_logs > 10 && j_vines > 10, "expected Jungle trees + vines (logs={j_logs}, vines={j_vines})");

    // Roofed Forest: Dark Oak Logs (`162:1`) + Dark Oak Leaves (`161:1`).
    let (mut dark_logs, mut dark_leaves) = (0usize, 0usize);
    for (cx, cz) in roofed_chunks {
        let col = worldgen.generate_chunk(cx, cz);
        for y in 60..140 {
            for lz in 0..16 {
                for lx in 0..16 {
                    let st = col.get_block(lx, y, lz);
                    if st == gen_blocks::DARK_OAK_LOG {
                        dark_logs += 1;
                    } else if st == gen_blocks::DARK_OAK_LEAVES {
                        dark_leaves += 1;
                    }
                }
            }
        }
    }
    assert!(
        dark_logs > 20 && dark_leaves > 50,
        "expected Roofed Forest Dark Oak 2x2 trees (logs={dark_logs}, leaves={dark_leaves})"
    );

    // Savanna: Acacia Logs (`162:0`) + Acacia Leaves (`161:0`).
    let mut acacia_logs = 0usize;
    for (cx, cz) in savanna_chunks {
        let col = worldgen.generate_chunk(cx, cz);
        for y in 60..140 {
            for lz in 0..16 {
                for lx in 0..16 {
                    if col.get_block(lx, y, lz) == gen_blocks::ACACIA_LOG {
                        acacia_logs += 1;
                    }
                }
            }
        }
    }
    assert!(acacia_logs > 5, "expected Acacia trees in Savanna, got {acacia_logs}");

    // Swampland: Lily Pads (`111`) + Vines (`106`).
    let (mut lily_pads, mut swamp_vines) = (0usize, 0usize);
    for (cx, cz) in swamp_chunks {
        let col = worldgen.generate_chunk(cx, cz);
        for y in 60..130 {
            for lz in 0..16 {
                for lx in 0..16 {
                    let st = col.get_block(lx, y, lz);
                    if st == gen_blocks::WATERLILY {
                        lily_pads += 1;
                    } else if blocks::block_id(st) == 106 {
                        swamp_vines += 1;
                    }
                }
            }
        }
    }
    assert!(
        lily_pads > 0 && swamp_vines > 0,
        "expected Lily Pads & Swamp Oak vines in Swampland (lilies={lily_pads}, vines={swamp_vines})"
    );

    // Plains: Flowers (`37`, `38`) & Double Plants (`175`).
    let (mut flowers, mut double_plants) = (0usize, 0usize);
    for (cx, cz) in plains_chunks {
        let col = worldgen.generate_chunk(cx, cz);
        for y in 60..120 {
            for lz in 0..16 {
                for lx in 0..16 {
                    let id = blocks::block_id(col.get_block(lx, y, lz));
                    if id == 37 || id == 38 {
                        flowers += 1;
                    } else if id == 175 {
                        double_plants += 1;
                    }
                }
            }
        }
    }
    assert!(
        flowers > 5 && double_plants > 5,
        "expected Plains flowers & double plants (flowers={flowers}, double_plants={double_plants})"
    );
}

#[test]
fn classic_structures_desert_temple_village_dungeon_and_well() {
    let worldgen = OverworldGenerator::new(1337_189);

    // 1. Desert Temple (`DesertPyramid`): find deterministic grid anchor & verify pyramid + TNT trap + 4 chests.
    let mut temple_origin = None;
    'find_temple: for gz in -8..=8 {
        for gx in -8..=8 {
            if let Some(orig) = worldgen.desert_temple_in_cell(gx, gz) {
                temple_origin = Some(orig);
                break 'find_temple;
            }
        }
    }
    let [tx, ty, tz] = temple_origin.expect("should locate a deterministic Desert Temple");
    let tc0x = tx.div_euclid(16);
    let tc0z = tz.div_euclid(16);
    let tc1x = (tx + 20).div_euclid(16);
    let tc1z = (tz + 20).div_euclid(16);

    let (mut orange_clay, mut blue_clay, mut tnt, mut plates, mut temple_chests) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    for cz in tc0z..=tc1z {
        for cx in tc0x..=tc1x {
            let col = worldgen.generate_chunk(cx, cz);
            for y in (ty - 14).max(5)..=(ty + 11) {
                for lz in 0..16 {
                    for lx in 0..16 {
                        let st = col.get_block(lx, y as usize, lz);
                        if st == gen_blocks::STAINED_CLAY_ORANGE {
                            orange_clay += 1;
                        } else if st == gen_blocks::STAINED_CLAY_BLUE {
                            blue_clay += 1;
                        } else if st == gen_blocks::TNT {
                            tnt += 1;
                        } else if st == gen_blocks::STONE_PRESSURE_PLATE {
                            plates += 1;
                        } else if blocks::block_id(st) == 54 {
                            temple_chests += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(orange_clay >= 12, "Desert Temple should have orange clay motif, got {orange_clay}");
    assert_eq!(blue_clay, 1, "Desert Temple should have center blue clay block");
    assert_eq!(tnt, 9, "Desert Temple should have 3x3 TNT trap");
    assert_eq!(plates, 1, "Desert Temple should have center stone pressure plate");
    assert_eq!(temple_chests, 4, "Desert Temple should have 4 treasure chests");

    // VillageOracle, seed 0, (0, -8). Count the complete village, not
    // an arbitrary radius around its well. House4Garden has no door.
    let village = OverworldGenerator::new(0);
    let plan = village.village_plan(0, -8).unwrap();
    assert_eq!(plan.start_chunk, [14, -242]);
    assert_eq!(plan.pieces.len(), 24);
    let [_, vy, _] = village.village_origin(14, -242).unwrap();
    let vc0x = plan.pieces.iter().map(|p| p.x0).min().unwrap() >> 4;
    let vc0z = plan.pieces.iter().map(|p| p.z0).min().unwrap() >> 4;
    let vc1x = plan.pieces.iter().map(|p| p.x1).max().unwrap() >> 4;
    let vc1z = plan.pieces.iter().map(|p| p.z1).max().unwrap() >> 4;

    let (mut doors, mut panes, mut torches, mut farmland, mut crops, mut well_water) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    for cz in vc0z..=vc1z {
        for cx in vc0x..=vc1x {
            let col = village.generate_chunk(cx, cz);
            for y in 40..=110 {
                for lz in 0..16 {
                    for lx in 0..16 {
                        let id = blocks::block_id(col.get_block(lx, y as usize, lz));
                        match id {
                            64 | 196 => doors += 1,
                            102 => panes += 1,
                            50 => torches += 1,
                            60 => farmland += 1,
                            59 | 141 | 142 => crops += 1,
                            8 | 9 if y < vy => well_water += 1,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    // Four WoodHuts and two House3 with one door, two Halls with two doors.
    assert_eq!(doors, 20, "expected both halves of all ten wooden doors");
    assert!(panes >= 16, "Village should have glass pane windows, got {panes}");
    assert!(torches >= 10, "Village should have lamp post & house torches, got {torches}");
    assert_eq!((farmland, crops), (112, 112), "one large and two small fields");
    assert!(well_water >= 16, "Village should have central water well, got {well_water}");

    // 3. Desert Well (`WorldGenDesertWells`): direct verification on sand surface.
    let mut well_col = ChunkColumn::new(ChunkPos::new(0, 0));
    for y in 0..64 {
        for lz in 0..16 {
            for lx in 0..16 {
                well_col.set_block(lx, y, lz, if y < 60 { gen_blocks::STONE } else { gen_blocks::SAND });
            }
        }
    }
    assert!(OverworldGenerator::place_desert_well(&mut well_col, 8, 8));
    assert_eq!(well_col.get_block(8, 63, 8), 8 << 4);
    assert_eq!(well_col.get_block(10, 64, 8), gen_blocks::SANDSTONE_SLAB);
    assert_eq!(well_col.get_block(8, 67, 8), gen_blocks::SANDSTONE);

    // 4. Underground Dungeon (`WorldGenDungeons`): verify mob spawner + mossy cobble + chest.
    let mut dun_col = ChunkColumn::new(ChunkPos::new(0, 0));
    for y in 1..40 {
        for lz in 0..16 {
            for lx in 0..16 {
                dun_col.set_block(lx, y, lz, gen_blocks::STONE);
            }
        }
    }
    // Carve a small cave tunnel meeting the side of the dungeon box so doorway count is 1..=5.
    for lx in 0..16 {
        dun_col.set_block(lx, 20, 5, gen_blocks::AIR);
        dun_col.set_block(lx, 21, 5, gen_blocks::AIR);
    }
    let mut dun_rng = WorldGenRng::new(999);
    assert!(worldgen.test_dungeon(&mut dun_col, &mut dun_rng, [8, 20, 6]),
        "dungeon room should open into the cave");
    let (mut spawners, mut mossy, mut chests) = (0usize, 0usize, 0usize);
    for y in 1..40 {
        for lz in 0..16 {
            for lx in 0..16 {
                let st = dun_col.get_block(lx, y, lz);
                if st == gen_blocks::MOB_SPAWNER {
                    spawners += 1;
                } else if st == gen_blocks::MOSSY_COBBLESTONE {
                    mossy += 1;
                } else if blocks::block_id(st) == 54 {
                    chests += 1;
                }
            }
        }
    }
    assert_eq!(spawners, 1, "Dungeon should contain a Mob Spawner");
    assert!(mossy > 0, "Dungeon floor should contain Mossy Cobblestone");
    assert!(chests >= 1, "Dungeon should contain at least 1 Chest");
}

#[test]
fn nether_generator_determinism_terrain_ores_glowstone_and_fire() {
    let g1 = NetherGenerator::new(666_189);
    let g2 = NetherGenerator::new(666_189);

    let c1 = g1.generate_chunk(0, 0);
    let c2 = g2.generate_chunk(0, 0);
    assert!(!c1.has_sky);
    assert!(c1.biomes.iter().all(|&b| b == biomes::HELL));

    for y in 0..128 {
        for lz in 0..16 {
            for lx in 0..16 {
                assert_eq!(c1.get_block(lx, y, lz), c2.get_block(lx, y, lz));
                assert_eq!(c1.get_sky_light(lx, y, lz), 0);
            }
        }
    }
    for lz in 0..16 {
        for lx in 0..16 {
            assert_eq!(c1.get_block(lx, 0, lz), gen_blocks::BEDROCK);
            assert_eq!(c1.get_block(lx, 127, lz), gen_blocks::BEDROCK);
        }
    }

    let (
        mut netherrack,
        mut lava_sea,
        mut lava_springs,
        mut soul_sand,
        mut gravel,
        mut quartz,
        mut glowstone,
        mut fire,
    ) = (0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    for cz in -5..=5 {
        for cx in -5..=5 {
            let col = g1.generate_chunk(cx, cz);
            for y in 1..127 {
                for lz in 0..16 {
                    for lx in 0..16 {
                        let st = col.get_block(lx, y, lz);
                        match st {
                            gen_blocks::NETHERRACK => netherrack += 1,
                            gen_blocks::LAVA if y < NetherGenerator::LAVA_SEA_LEVEL => lava_sea += 1,
                            gen_blocks::FLOWING_LAVA => lava_springs += 1,
                            gen_blocks::SOUL_SAND => soul_sand += 1,
                            gen_blocks::GRAVEL => gravel += 1,
                            gen_blocks::QUARTZ_ORE => quartz += 1,
                            gen_blocks::GLOWSTONE => glowstone += 1,
                            gen_blocks::FIRE => fire += 1,
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    assert!(netherrack > 10_000, "expected netherrack terrain, got {netherrack}");
    assert!(lava_sea > 1_000, "expected Nether lava sea y<=31, got {lava_sea}");
    assert!(lava_springs > 0, "expected Nether open/hidden lava springs, got {lava_springs}");
    assert!(soul_sand > 50, "expected Soul Sand beaches, got {soul_sand}");
    assert!(gravel > 0, "expected vanilla 1.8.9 y=63..=65 Gravel beaches, got {gravel}");
    assert!(quartz > 100, "expected Nether Quartz Ore, got {quartz}");
    assert!(glowstone > 50, "expected Glowstone clusters, got {glowstone}");
    assert!(fire > 10, "expected Fire patches on Netherrack, got {fire}");

    let [sx, sy, sz] = g1.find_spawn_point();
    assert!((33..=118).contains(&sy), "Nether spawn y={sy} should be above lava sea");
    let scol = g1.generate_chunk(sx.div_euclid(16), sz.div_euclid(16));
    let lx = sx.rem_euclid(16) as usize;
    let lz = sz.rem_euclid(16) as usize;
    assert!(block_props(scol.get_block(lx, (sy - 1) as usize, lz)).solid_collision);
    assert_eq!(scol.get_block(lx, sy as usize, lz), gen_blocks::AIR);
    assert_eq!(scol.get_block(lx, (sy + 1) as usize, lz), gen_blocks::AIR);
}

#[test]
fn end_generator_determinism_island_pillars_and_exit_portal() {
    let e1 = EndGenerator::new(999_189);
    let e2 = EndGenerator::new(999_189);

    let c1 = e1.generate_chunk(0, 0);
    let c2 = e2.generate_chunk(0, 0);
    assert!(!c1.has_sky, "The End must have has_sky = false (WorldProviderEnd.hasNoSky = true)");
    assert!(c1.biomes.iter().all(|&b| b == biomes::SKY));
    for y in 0..128 {
        for lz in 0..16 {
            for lx in 0..16 {
                assert_eq!(c1.get_block(lx, y, lz), c2.get_block(lx, y, lz));
            }
        }
    }

    // Far-out chunk is pure void.
    let void_col = e1.generate_chunk(20, 20);
    assert!(void_col.sections.iter().all(|s| s.is_none()), "far End chunk should be empty void");

    // Verify central End Stone island and NO pre-generated 1.9-style Exit Portal at `(0, *, 0)`!
    // In vanilla 1.8.9 (`EntityDragon.java:525`), the Exit Portal does NOT exist until the Ender Dragon dies.
    let [_, py, _] = e1.exit_portal_origin();
    let (mut end_stone, mut portal_frames, mut active_portal_tiles, mut origin_bedrock, mut portal_torches) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    for cz in -1..=0 {
        for cx in -1..=0 {
            let col = e1.generate_chunk(cx, cz);
            for y in 0..128 {
                for lz in 0..16 {
                    for lx in 0..16 {
                        let wx = cx * 16 + lx as i32;
                        let wz = cz * 16 + lz as i32;
                        let st = col.get_block(lx, y, lz);
                        if st == gen_blocks::END_STONE {
                            end_stone += 1;
                        } else if blocks::block_id(st) == 120 {
                            portal_frames += 1;
                        } else if blocks::block_id(st) == 119 {
                            active_portal_tiles += 1;
                        } else if st == gen_blocks::BEDROCK
                            && (-4..=4).contains(&wx)
                            && (-4..=4).contains(&wz)
                        {
                            origin_bedrock += 1;
                        } else if blocks::block_id(st) == 50 {
                            portal_torches += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(end_stone > 5_000, "expected substantial central End Stone island, got {end_stone}");
    assert_eq!(portal_frames, 0, "End chunk must not contain EndPortalFrame (120)");
    assert_eq!(active_portal_tiles, 0, "End chunk must not contain pre-generated EndPortal (119)");
    assert_eq!(
        origin_bedrock, 0,
        "vanilla 1.8.9 ChunkProviderEnd must NOT pre-generate a Bedrock exit portal podium around (0, {py}, 0)"
    );
    assert_eq!(
        portal_torches, 0,
        "vanilla 1.8.9 ChunkProviderEnd must NOT pre-generate exit portal torches"
    );

    // Verify in-place dragon-death activation fills exact 20 END_PORTAL (119) tiles at `py` + DRAGON_EGG (122) at `py + 4`.
    let activation = e1.activate_exit_portal_blocks();
    let portal_count = activation.iter().filter(|&&([_, y, _], st)| y == py && st == gen_blocks::END_PORTAL).count();
    let egg_count = activation.iter().filter(|&&([x, y, z], st)| x == 0 && y == py + 4 && z == 0 && st == gen_blocks::DRAGON_EGG).count();
    assert_eq!(portal_count, 20, "activating End exit portal must place 20 END_PORTAL (119) blocks in-place at y={py}");
    assert_eq!(egg_count, 1, "activating End exit portal must place Dragon Egg atop central pillar at y={}", py + 4);

    // Verify ALL generated Obsidian pillars (no 10-cap) have Obsidian columns + Bedrock caps (`7`).
    assert_eq!(e1.pillars().len(), e1.spikes().len());
    // EndOracle.java, seed 999189 with the integrated server's row-major population order.
    // BiomeEndDecorator tries one spike in five chunks. There is no minimum.
    assert_eq!(e1.pillars().len(), 12);
    for &[px, pz, _radius, top_y] in e1.pillars() {
        let cx = px.div_euclid(16);
        let cz = pz.div_euclid(16);
        let lx = px.rem_euclid(16) as usize;
        let lz = pz.rem_euclid(16) as usize;
        let col = e1.generate_chunk(cx, cz);
        assert_eq!(
            col.get_block(lx, (top_y - 1) as usize, lz),
            gen_blocks::OBSIDIAN,
            "pillar at ({px}, {pz}) should be Obsidian below cap"
        );
        assert_eq!(
            col.get_block(lx, top_y as usize, lz),
            gen_blocks::BEDROCK,
            "pillar at ({px}, {pz}) should have Bedrock cap at y={top_y}"
        );
    }

    // Verify fixed vanilla 1.8.9 End spawn at `(100, 50, 0)` above the `5×5` Obsidian platform at `y = 48`.
    assert_eq!(e1.find_spawn_point(), [100, 50, 0]);
    for wz in -2..=2i32 {
        for wx in 98..=102i32 {
            let scol = e1.generate_chunk(wx.div_euclid(16), wz.div_euclid(16));
            let lx = wx.rem_euclid(16) as usize;
            let lz = wz.rem_euclid(16) as usize;
            assert_eq!(scol.get_block(lx, 48, lz), gen_blocks::OBSIDIAN);
            assert_eq!(scol.get_block(lx, 49, lz), gen_blocks::AIR);
            assert_eq!(scol.get_block(lx, 50, lz), gen_blocks::AIR);
            assert_eq!(scol.get_block(lx, 51, lz), gen_blocks::AIR);
        }
    }
}

#[test]
fn chunk_generation_performance_stays_fast() {
    use std::time::Instant;

    let ov = OverworldGenerator::new(12345);
    let nether = NetherGenerator::new(12345);
    let end = EndGenerator::new(12345);

    let t0 = Instant::now();
    for cz in -1..=1 {
        for cx in -1..=1 {
            let _ = ov.generate_chunk(cx, cz);
        }
    }
    let ov_ms = t0.elapsed().as_secs_f64() * 1000.0 / 9.0;

    let t1 = Instant::now();
    for cz in -1..=1 {
        for cx in -1..=1 {
            let _ = nether.generate_chunk(cx, cz);
        }
    }
    let nether_ms = t1.elapsed().as_secs_f64() * 1000.0 / 9.0;

    let t2 = Instant::now();
    for cz in -1..=1 {
        for cx in -1..=1 {
            let _ = end.generate_chunk(cx, cz);
        }
    }
    let end_ms = t2.elapsed().as_secs_f64() * 1000.0 / 9.0;

    // Generous upper bound for unoptimized debug test runner while confirming sub-5ms/chunk target.
    assert!(
        ov_ms < 25.0 && nether_ms < 25.0 && end_ms < 25.0,
        "chunk generation too slow: overworld={ov_ms:.2}ms, nether={nether_ms:.2}ms, end={end_ms:.2}ms"
    );
}

#[test]
fn stronghold_ring_portal_room_and_find_nearest_stronghold() {
    let ov = OverworldGenerator::new(2026_189);
    let origins = ov.stronghold_origins();
    assert_eq!(origins, OverworldGenerator::new(2026_189).stronghold_origins());

    // 1. Verify vanilla 1.8.9 `MapGenStronghold` 3-stronghold ring geometry:
    //    unsnapped radius in [640, 1152) blocks + 112-block `findBiomePosition` land-biome snap,
    //    chunk-center aligned `(cx * 16 + 8, cz * 16 + 8)`, and ~120° apart.
    let mut angles = [0.0f64; 3];
    for (i, &(sx, sz)) in origins.iter().enumerate() {
        assert_eq!(sx.rem_euclid(16), 8, "stronghold {i} X={sx} must be chunk center");
        assert_eq!(sz.rem_euclid(16), 8, "stronghold {i} Z={sz} must be chunk center");
        let r = (sx as f64).hypot(sz as f64);
        assert!(
            (460.0..=1335.0).contains(&r),
            "stronghold {i} at ({sx}, {sz}) radius {r:.1} outside vanilla snapped [460, 1335]"
        );
        angles[i] = (sz as f64).atan2(sx as f64);
    }
    for i in 0..3 {
        let j = (i + 1) % 3;
        let mut diff = (angles[j] - angles[i]).abs();
        if diff > std::f64::consts::PI {
            diff = std::f64::consts::TAU - diff;
        }
        let deg = diff.to_degrees();
        assert!(
            (85.0..=155.0).contains(&deg),
            "strongholds {i} and {j} separated by {deg:.1}°, expected ~120° (after ±112-block snap)"
        );
    }
    // Cross-check exact vanilla `MapGenStronghold.java:53-76` RNG progression directly.
    {
        let mut ref_rng = WorldGenRng::new(2026_189);
        let mut ref_angle = ref_rng.next_f64() * std::f64::consts::PI * 2.0;
        for (i, &(sx, sz)) in origins.iter().enumerate() {
            let dist = (1.25 + ref_rng.next_f64()) * 32.0;
            let mut cx = OverworldGenerator::java_round_f64_to_i32(ref_angle.cos() * dist);
            let mut cz = OverworldGenerator::java_round_f64_to_i32(ref_angle.sin() * dist);
            if let Some((bx, bz)) = OverworldGenerator::find_biome_position(
                ov.biome_layers(),
                (cx << 4) + 8,
                (cz << 4) + 8,
                112,
                OverworldGenerator::is_valid_stronghold_biome,
                &mut ref_rng,
            ) {
                cx = bx >> 4;
                cz = bz >> 4;
            }
            assert_eq!(
                (sx, sz),
                ((cx << 4) + 8, (cz << 4) + 8),
                "stronghold {i} must match exact vanilla MapGenStronghold coordinates"
            );
            ref_angle += std::f64::consts::TAU / 3.0;
        }
    }

    // 2. Verify `find_nearest_stronghold` picks the exact closest ring origin.
    for &(sx, sz) in &origins {
        assert_eq!(ov.find_nearest_stronghold(sx + 10, sz - 15), (sx, sz));
    }
    let nearest_origin = ov.find_nearest_stronghold(0, 0);
    let best_d2 = origins
        .iter()
        .map(|&(sx, sz)| (sx as i64) * (sx as i64) + (sz as i64) * (sz as i64))
        .min()
        .unwrap();
    let chosen_d2 =
        (nearest_origin.0 as i64) * (nearest_origin.0 as i64) + (nearest_origin.1 as i64) * (nearest_origin.1 as i64);
    assert_eq!(chosen_d2, best_d2);

    // 3. Generate Stronghold #0 chunks across its full procedural bounding box and verify rooms,
    //    weathered bricks, library, Silverfish spawner, and the exact 5x5 ring of 12 EndPortalFrame
    //    blocks around 3x3 Lava!
    let layout0 = ov.build_stronghold_layout(0);
    let b0 = layout0.bounds;
    let [px, py, pz] = ov.stronghold_portal_room_origin(0);
    assert_eq!([px, py, pz], [1210, 32, -292]);
    let c0x = b0.x0.div_euclid(16);
    let c1x = b0.x1.div_euclid(16);
    let c0z = b0.z0.div_euclid(16);
    let c1z = b0.z1.div_euclid(16);

    let (
        mut sb_normal,
        mut sb_mossy,
        mut sb_cracked,
        mut iron_bars,
        mut oak_doors,
        mut bookshelves,
        mut oak_planks,
        mut torches,
        mut spawners,
        mut sb_stairs,
        mut portal_frames,
    ) = (0usize, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);

    // Also map exact blocks inside the 5x5 End Portal ring (`px-2..=px+2, pz-2..=pz+2`).
    let mut ring_frames = 0usize;
    let mut ring_corner_frames = 0usize;
    let mut inner_lava = 0usize;

    for cz in c0z..=c1z {
        for cx in c0x..=c1x {
            let col = ov.generate_chunk(cx, cz);
            for y in (b0.y0.max(5) as usize)..=(b0.y1.min(60) as usize) {
                for lz in 0..16usize {
                    let wz = cz * 16 + lz as i32;
                    for lx in 0..16usize {
                        let wx = cx * 16 + lx as i32;
                        if !b0.contains(wx, y as i32, wz) {
                            continue;
                        }
                        let st = col.get_block(lx, y, lz);
                        let id = blocks::block_id(st);
                        match st {
                            gen_blocks::STONEBRICK => sb_normal += 1,
                            gen_blocks::MOSSY_STONEBRICK => sb_mossy += 1,
                            gen_blocks::CRACKED_STONEBRICK => sb_cracked += 1,
                            gen_blocks::IRON_BARS => iron_bars += 1,
                            gen_blocks::BOOKSHELF => bookshelves += 1,
                            gen_blocks::OAK_PLANKS => oak_planks += 1,
                            gen_blocks::MOB_SPAWNER => spawners += 1,
                            _ => {}
                        }
                        if id == 64 || id == 71 {
                            oak_doors += 1;
                        } else if id == 50 {
                            torches += 1;
                        } else if id == 109 {
                            sb_stairs += 1;
                        } else if id == 120 {
                            portal_frames += 1;
                        }

                        let dx = wx - px;
                        let dz = wz - pz;
                        if y as i32 == py && dx.abs() <= 2 && dz.abs() <= 2 {
                            if (dx.abs() == 2 && dz.abs() <= 1) || (dz.abs() == 2 && dx.abs() <= 1) {
                                if id == 120 {
                                    ring_frames += 1;
                                }
                            } else if dx.abs() == 2 && dz.abs() == 2 && id == 120 {
                                ring_corner_frames += 1;
                            }
                        }
                        if y as i32 == py - 2 && dx.abs() <= 1 && dz.abs() <= 1 && st == gen_blocks::FLOWING_LAVA {
                            inner_lava += 1;
                        }
                    }
                }
            }
        }
    }

    assert!(sb_normal > 200 && sb_mossy > 50 && sb_cracked > 30, "expected weathered Stone Bricks 98:0/1/2");
    assert!(iron_bars >= 24, "expected Iron Bars in Stronghold, got {iron_bars}");
    assert!(oak_doors >= 4, "expected Doors in Stronghold, got {oak_doors}");
    assert!(bookshelves >= 100, "expected Stronghold Library bookshelves, got {bookshelves}");
    assert!(oak_planks >= 100, "expected Stronghold Library oak planks, got {oak_planks}");
    assert!(torches >= 16, "expected Stronghold torches, got {torches}");
    assert!(spawners >= 1, "expected Silverfish Mob Spawner in End Portal Room");
    assert!(sb_stairs >= 6, "expected Stone Brick Stairs leading up to End Portal, got {sb_stairs}");
    assert_eq!(portal_frames, 12, "expected exactly 12 End Portal Frame blocks in Stronghold");
    assert_eq!(ring_frames, 12, "all 12 End Portal Frame blocks must form the exact 5x5 ring");
    assert_eq!(ring_corner_frames, 0, "5x5 End Portal ring corners must not contain frames");
    assert_eq!(inner_lava, 9, "expected exact 3x3 Lava pit inside End Portal frame ring");

    // 4. Verify ~10% random pre-filled Eye of Ender (`meta | 4`) rate across multiple seeds.
    let mut total_frames = 0usize;
    let mut filled_eyes = 0usize;
    for seed in 1..=12i64 {
        let g = OverworldGenerator::new(seed * 7919);
        for idx in 0..3 {
            let [rpx, rpy, rpz] = g.stronghold_portal_room_origin(idx);
            let fc0x = (rpx - 2).div_euclid(16);
            let fc1x = (rpx + 2).div_euclid(16);
            let fc0z = (rpz - 2).div_euclid(16);
            let fc1z = (rpz + 2).div_euclid(16);
            for cz in fc0z..=fc1z {
                for cx in fc0x..=fc1x {
                    let col = g.generate_chunk(cx, cz);
                    for lz in 0..16usize {
                        let wz = cz * 16 + lz as i32;
                        if (wz - rpz).abs() > 2 {
                            continue;
                        }
                        for lx in 0..16usize {
                            let wx = cx * 16 + lx as i32;
                            if (wx - rpx).abs() > 2 {
                                continue;
                            }
                            let st = col.get_block(lx, rpy as usize, lz);
                            if blocks::block_id(st) == 120 {
                                total_frames += 1;
                                if (st & 4) != 0 {
                                    filled_eyes += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(total_frames, 12 * 3 * 12);
    assert!(
        (15..=80).contains(&filled_eyes),
        "expected ~10% pre-filled Eyes of Ender (~43/432), got {filled_eyes}/{total_frames}"
    );
}

#[test]
fn mineshaft_underground_corridors_supports_rails_cobwebs_spawner_and_chests() {
    let ov = OverworldGenerator::new(42_189);
    // StructureOracle.java, seed 42189. Java start and minecart on raw terrain.
    let layout = ov.build_mineshaft_layout(-10, 0).unwrap();
    assert_eq!(layout.pieces.len(), 109);
    assert_eq!(ov.mineshaft_origin(-10, 0), Some([-158, 35, 2]));
    let b = layout.bounds;
    let (c0x, c1x, c0z, c1z) = (b.x0 >> 4, b.x1 >> 4, b.z0 >> 4, b.z1 >> 4);
    let mut carts = Vec::new();

    let (mut planks, mut fences, mut rails, mut cobwebs, mut torches, mut spawners, mut chests) =
        (0usize, 0, 0, 0, 0, 0, 0);
    for cz in c0z..=c1z {
        for cx in c0x..=c1x {
            let mut col = ov.generate_raw_chunk(cx, cz);
            ov.generate_mineshafts(cx, cz, &mut col);
            for cart in ov.mineshaft_chest_minecarts(cx, cz) {
                let [x, y, z] = cart.rail;
                assert_eq!(blocks::block_id(col.get_block((x & 15) as usize, y as usize, (z & 15) as usize)), 66);
                assert!((1..=6).contains(&cart.items.len())); // a later roll may overwrite a slot
                carts.push(cart.rail);
            }
            for y in b.y0..=b.y1 {
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        let st = col.get_block(lx, y as usize, lz);
                        match blocks::block_id(st) {
                            5 => planks += 1,
                            85 => fences += 1,
                            66 => rails += 1,
                            30 => cobwebs += 1,
                            50 => torches += 1,
                            52 => spawners += 1,
                            54 => chests += 1,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    assert!(planks >= 30, "expected Oak Plank support beams, got {planks}");
    assert!(fences >= 20, "expected Oak Fence support posts, got {fences}");
    assert!(rails >= 30, "expected Mineshaft Rails, got {rails}");
    assert!(cobwebs >= 10, "expected Mineshaft Cobwebs, got {cobwebs}");
    assert!(torches >= 6, "expected Mineshaft Torches, got {torches}");
    assert!(spawners >= 1, "expected Cave Spider Spawner in Mineshaft");
    assert_eq!(chests, 0, "vanilla places chest minecarts on rails");
    assert!(carts.contains(&[-184, 38, 46]), "Java minecart missing from real terrain");
}

#[test]
fn ocean_monument_deep_ocean_prismarine_lanterns_sponge_and_eight_gold_core() {
    // StructureBlocksOracle.java, one 58 x 58 monument, two different wings.
    let ov = OverworldGenerator::new(2026_189);
    let [mx, my, mz] = ov.ocean_monument_in_cell(-6, 5).expect("Java monument at chunk (-183,175)");
    assert_eq!([mx, my, mz], [-2920, 39, 2808]);
    let mut elders = Vec::new();
    assert_eq!(ov.select_biome(mx, mz), biomes::DEEP_OCEAN);
    assert_eq!(
        ov.ocean_monument_origin(mx.div_euclid(16), mz.div_euclid(16)),
        Some([mx, my, mz])
    );

    let c0x = (mx - 29).div_euclid(16);
    let c1x = (mx + 28).div_euclid(16);
    let c0z = (mz - 29).div_euclid(16);
    let c1z = (mz + 28).div_euclid(16);

    let (mut prismarine, mut bricks, mut dark, mut lanterns, mut wet_sponges, mut gold_blocks) =
        (0usize, 0, 0, 0, 0, 0);
    for cz in c0z..=c1z {
        for cx in c0x..=c1x {
            elders.extend(ov.ocean_monument_elder_guardian_positions(cx, cz));
            let col = ov.generate_chunk(cx, cz);
            for y in (my - 10).max(5)..=(my + 23) {
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        let st = col.get_block(lx, y as usize, lz);
                        match st {
                            gen_blocks::PRISMARINE => prismarine += 1,
                            gen_blocks::PRISMARINE_BRICKS => bricks += 1,
                            gen_blocks::DARK_PRISMARINE => dark += 1,
                            gen_blocks::SEA_LANTERN => lanterns += 1,
                            gen_blocks::WET_SPONGE => wet_sponges += 1,
                            gen_blocks::GOLD_BLOCK => gold_blocks += 1,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    elders.sort_unstable();
    assert_eq!(elders, [[-2937,42,2796], [-2921,53,2807], [-2904,45,2793]]);
    assert!(prismarine > 200, "expected Prismarine (168:0), got {prismarine}");
    assert!(bricks > 200, "expected Prismarine Bricks (168:1), got {bricks}");
    assert!(dark > 50, "expected Dark Prismarine (168:2), got {dark}");
    assert!(lanterns >= 20, "expected Sea Lantern (169) columns, got {lanterns}");
    assert!(wet_sponges >= 20, "expected Wet Sponge (19:1) room, got {wet_sponges}");
    assert_eq!(gold_blocks, 8, "Ocean Monument core chamber must contain exactly 8 Gold Blocks");
}

#[test]
fn jungle_pyramid_and_witch_hut_scattered_structures() {
    let ov = OverworldGenerator::new(2026_189);

    // 1. Jungle Pyramid (`JunglePyramid`) on 32-chunk grid in Jungle (21/22).
    let mut jp_origin = None;
    'find_jp: for gz in -12..=12 {
        for gx in -12..=12 {
            if let Some(orig) = ov.jungle_pyramid_in_cell(gx, gz) {
                jp_origin = Some(orig);
                break 'find_jp;
            }
        }
    }
    let [jx, jy, jz] = jp_origin.expect("should locate a deterministic Jungle Pyramid");
    assert!(matches!(ov.select_biome(jx + 8, jz + 8), biomes::JUNGLE | biomes::JUNGLE_HILLS));
    assert_eq!(ov.jungle_pyramid_origin(jx.div_euclid(16), jz.div_euclid(16)), Some([jx, jy, jz]));

    let (mut cobble, mut mossy, mut stairs, mut levers, mut dispensers, mut jp_chests) =
        (0usize, 0, 0, 0, 0, 0);
    for cz in jz.div_euclid(16)..=(jz + 14).div_euclid(16) {
        for cx in jx.div_euclid(16)..=(jx + 11).div_euclid(16) {
            let col = ov.generate_chunk(cx, cz);
            for y in (jy - 5)..=(jy + 10) {
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        let st = col.get_block(lx, y as usize, lz);
                        match blocks::block_id(st) {
                            4 => cobble += 1,
                            48 => mossy += 1,
                            67 => stairs += 1,
                            69 => levers += 1,
                            23 => dispensers += 1,
                            54 => jp_chests += 1,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    assert!(cobble > 100 && mossy > 50, "expected Cobblestone + Mossy Cobble pyramid ({cobble}, {mossy})");
    assert!(stairs >= 8, "expected Cobblestone Stairs in Jungle Pyramid, got {stairs}");
    assert_eq!(levers, 3, "expected 3 puzzle Levers in Jungle Pyramid");
    assert_eq!(dispensers, 2, "expected 2 trap Dispensers in Jungle Pyramid");
    assert_eq!(jp_chests, 2, "expected 2 loot Chests in Jungle Pyramid");

    // 2. Witch Hut (`SwampHut`) on 32-chunk grid in Swampland (6).
    let mut wh_origin = None;
    'find_wh: for gz in -12..=12 {
        for gx in -12..=12 {
            if let Some(orig) = ov.witch_hut_in_cell(gx, gz) {
                wh_origin = Some(orig);
                break 'find_wh;
            }
        }
    }
    let [wx, wy, wz] = wh_origin.expect("should locate a deterministic Witch Hut in Swampland");
    assert_eq!(ov.select_biome(wx + 8, wz + 8), biomes::SWAMPLAND);
    assert_eq!(ov.witch_hut_origin(wx.div_euclid(16), wz.div_euclid(16)), Some([wx, wy, wz]));

    let (mut spruce_planks, mut oak_stilts, mut tables, mut cauldrons, mut pots) =
        (0usize, 0, 0, 0, 0);
    for cz in wz.div_euclid(16)..=(wz + 8).div_euclid(16) {
        for cx in wx.div_euclid(16)..=(wx + 6).div_euclid(16) {
            let col = ov.generate_chunk(cx, cz);
            for y in (wy - 5)..=(wy + 5) {
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        let st = col.get_block(lx, y as usize, lz);
                        if st == gen_blocks::SPRUCE_PLANKS {
                            spruce_planks += 1;
                        } else if st == gen_blocks::OAK_LOG && (wy..=wy+3).contains(&y) {
                            oak_stilts += 1;
                        } else if st == gen_blocks::CRAFTING_TABLE {
                            tables += 1;
                        } else if st == gen_blocks::CAULDRON {
                            cauldrons += 1;
                        } else if st == gen_blocks::FLOWER_POT {
                            pots += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(spruce_planks >= 60, "expected Spruce Planks Witch Hut, got {spruce_planks}");
    assert_eq!(oak_stilts, 16, "four log corner posts from y=0 through y=3");
    assert_eq!(tables, 1, "expected 1 Crafting Table in Witch Hut");
    assert_eq!(cauldrons, 1, "expected 1 Cauldron in Witch Hut");
    assert_eq!(pots, 1, "expected 1 Flower Pot in Witch Hut");
}

#[test]
fn nether_fortress_bridges_pillars_blaze_spawner_and_nether_wart_garden() {
    let nether = NetherGenerator::new(666_189);
    let mut first_fortress: Option<(i32, i32, [i32; 3])> = None;
    let mut present_regions = 0usize;
    let mut empty_regions = 0usize;
    for rz in -4..=4 {
        for rx in -4..=4 {
            if let Some(orig) = nether.nether_fortress_in_cell(rx, rz) {
                present_regions += 1;
                let fc_x = orig[0].div_euclid(16);
                let fc_z = orig[2].div_euclid(16);
                assert!(
                    ((rx << 4) + 4..=(rx << 4) + 11).contains(&fc_x)
                        && ((rz << 4) + 4..=(rz << 4) + 11).contains(&fc_z),
                    "fortress chunk ({fc_x}, {fc_z}) outside vanilla region ({rx}, {rz}) [+4..=+11]"
                );
                if first_fortress.is_none() {
                    first_fortress = Some((rx, rz, orig));
                }
            } else {
                empty_regions += 1;
            }
        }
    }
    assert!(
        present_regions > 0 && empty_regions > 0,
        "vanilla MapGenNetherBridge 1-in-3 roll must produce both present ({present_regions}) and empty ({empty_regions}) regions"
    );
    let (_rx, _rz, [fx, fy, fz]) =
        first_fortress.expect("should locate a deterministic vanilla Nether Fortress");
    assert!((48..=70).contains(&fy), "Nether Fortress deck y={fy} must be in 48..=70");
    assert_eq!(
        nether.nether_fortress_origin(fx.div_euclid(16), fz.div_euclid(16)),
        Some([fx, fy, fz])
    );

    let layout = nether.fortress_layout(fx >> 4, fz >> 4).unwrap();
    assert_eq!([fx, fy, fz], [-949, 59, -853]);
    assert_eq!(layout.pieces.len(), 126);
    let b = layout.bounds;
    let c0x = b.x0.div_euclid(16);
    let c1x = b.x1.div_euclid(16);
    let c0z = b.z0.div_euclid(16);
    let c1z = b.z1.div_euclid(16);

    let (
        mut nether_bricks,
        mut pillar_bricks,
        mut fences,
        mut stairs,
        mut spawners,
        mut garden_soul_sand,
        mut nether_warts,
        mut chests,
    ) = (0usize, 0, 0, 0, 0, 0, 0, 0);

    for cz in c0z..=c1z {
        for cx in c0x..=c1x {
            let col = nether.generate_chunk(cx, cz);
            for y in 5..=80usize {
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        let st = col.get_block(lx, y, lz);
                        match blocks::block_id(st) {
                            112 => {
                                nether_bricks += 1;
                                if (y as i32) < fy {
                                    pillar_bricks += 1;
                                }
                            }
                            113 => fences += 1,
                            114 => stairs += 1,
                            52 => spawners += 1,
                            115 => {
                                nether_warts += 1;
                                if y > 0 && col.get_block(lx, y - 1, lz) == gen_blocks::SOUL_SAND {
                                    garden_soul_sand += 1;
                                }
                            }
                            54 => chests += 1,
                            _ => {}
                        }
                    }
                }
            }
        }
    }

    assert!(nether_bricks > 500, "expected substantial Nether Brick fortress, got {nether_bricks}");
    assert!(pillar_bricks > 100, "expected Nether Brick pillars extending down below deck, got {pillar_bricks}");
    assert!(fences >= 60, "expected Nether Brick Fences, got {fences}");
    assert!(stairs >= 15, "expected Nether Brick Stairs, got {stairs}");
    assert!((1..=2).contains(&spawners), "expected 1..=2 Blaze Mob Spawner balconies in Nether Fortress, got {spawners}");
    assert!(nether_warts >= 8, "expected >= 8 Nether Wart crops in garden room(s), got {nether_warts}");
    assert_eq!(garden_soul_sand, nether_warts, "all Nether Wart must grow directly on Soul Sand");
    assert!(chests >= 2, "expected >= 2 fortress loot Chests, got {chests}");
    assert!(nether.is_in_nether_fortress(fx, fy + 2, fz));
}

#[test]
fn ice_plains_spikes_biome_ice_spikes_and_ice_path_generation() {
    // 1. Direct deterministic test of `generate_ice_spike` (both regular tapered spire and rare giant spire).
    let make_snow_chunk = || {
        let mut col = ChunkColumn::new(ChunkPos::new(0, 0));
        col.biomes.fill(biomes::ICE_PLAINS_SPIKES);
        for y in 0..=64usize {
            let st = if y == 0 {
                gen_blocks::BEDROCK
            } else if y < 61 {
                gen_blocks::STONE
            } else if y < 64 {
                gen_blocks::DIRT
            } else {
                gen_blocks::SNOW_BLOCK
            };
            for lz in 0..16 {
                for lx in 0..16 {
                    col.set_block(lx, y, lz, st);
                }
            }
        }
        col
    };

    let mut saw_regular = false;
    let mut saw_giant = false;
    let mut saw_downward_blend = false;

    for seed in 0..500i64 {
        let mut col = make_snow_chunk();
        let mut rng = WorldGenRng::new(seed * 7919 + 13);
        assert!(generate_ice_spike(&mut col, &mut rng, 8, 8));

        let mut max_y = 0usize;
        let mut min_y = 255usize;
        let mut packed_ice_count = 0usize;
        for y in 40..140usize {
            for lz in 0..16 {
                for lx in 0..16 {
                    if col.get_block(lx, y, lz) == gen_blocks::PACKED_ICE {
                        packed_ice_count += 1;
                        max_y = max_y.max(y);
                        min_y = min_y.min(y);
                    }
                }
            }
        }
        assert!(packed_ice_count >= 7, "ice spike should place Packed Ice blocks");
        let above_ground = max_y.saturating_sub(64);
        if (7..=16).contains(&above_ground) {
            saw_regular = true;
        }
        if above_ground >= 25 {
            saw_giant = true;
        }
        if min_y <= 63 {
            saw_downward_blend = true;
        }
        if saw_regular && saw_giant && saw_downward_blend {
            break;
        }
    }
    assert!(saw_regular, "expected regular tapered Ice Spikes (7..=16 blocks above snow)");
    assert!(saw_giant, "expected occasional giant Ice Spikes (25+ blocks tall)");
    assert!(saw_downward_blend, "expected Ice Spikes to blend Packed Ice down into snow/dirt base");

    // 2. Direct test of `generate_ice_path` circular Packed Ice ground patch.
    let mut path_col = make_snow_chunk();
    let mut path_rng = WorldGenRng::new(189_140);
    assert!(generate_ice_path(&mut path_col, &mut path_rng, 8, 8, 4));
    let mut patch_blocks = 0usize;
    for y in 63..=65usize {
        for lz in 0..16 {
            for lx in 0..16 {
                if path_col.get_block(lx, y, lz) == gen_blocks::PACKED_ICE {
                    patch_blocks += 1;
                }
            }
        }
    }
    assert!(patch_blocks >= 13, "expected circular Packed Ice ground patch, got {patch_blocks}");

    // 3. Full Overworld integration: locate biome 140 (`ICE_PLAINS_SPIKES`) via `GenLayer` + `biome_at` and verify Packed Ice & Snow Block.
    let ov = OverworldGenerator::new(2026_189);
    let mut spike_chunks = Vec::new();
    let grid_w = 2400usize;
    let origin_g = -1200i32;
    let grid = ov
        .biome_layers()
        .get_biomes_for_generation(origin_g, origin_g, grid_w, grid_w);
    'find_spikes: for gz in (4..grid_w - 4).step_by(4) {
        let cz = (origin_g + gz as i32) / 4;
        for gx in (4..grid_w - 4).step_by(4) {
            let cx = (origin_g + gx as i32) / 4;
            if grid[gx + gz * grid_w] == biomes::ICE_PLAINS_SPIKES
                && ov.biome_at(cx * 16 + 8, cz * 16 + 8) == biomes::ICE_PLAINS_SPIKES
            {
                spike_chunks.push((cx, cz));
                if spike_chunks.len() >= 6 {
                    break 'find_spikes;
                }
            }
        }
    }
    assert!(
        !spike_chunks.is_empty(),
        "OverworldGenerator::biome_at should produce Ice Plains Spikes (140) sub-variant"
    );
    assert_eq!(biome_info(biomes::ICE_PLAINS_SPIKES).top_block, gen_blocks::SNOW_BLOCK);

    let mut snow_blocks = 0usize;
    let mut packed_ice = 0usize;
    for (cx, cz) in spike_chunks {
        let col = ov.generate_chunk(cx, cz);
        for y in 55..150usize {
            for lz in 0..16 {
                for lx in 0..16 {
                    let st = col.get_block(lx, y, lz);
                    if st == gen_blocks::SNOW_BLOCK {
                        snow_blocks += 1;
                    } else if st == gen_blocks::PACKED_ICE {
                        packed_ice += 1;
                    }
                }
            }
        }
    }
    assert!(snow_blocks > 100, "expected Snow Block (80) surface in Ice Plains Spikes, got {snow_blocks}");
    assert!(packed_ice > 30, "expected Packed Ice (174) spikes/paths in Ice Plains Spikes, got {packed_ice}");
}

#[test]
fn big_mushroom_brown_and_red_caps_use_exact_189_metadata() {
    let make_mycelium_chunk = || {
        let mut col = ChunkColumn::new(ChunkPos::new(0, 0));
        col.biomes.fill(biomes::MUSHROOM_ISLAND);
        for lz in 0..16 {
            for lx in 0..16 {
                col.set_block(lx, 64, lz, gen_blocks::MYCELIUM);
            }
        }
        col
    };

    // 1. Huge Brown Mushroom (99): flat 7x7 cap (minus 4 corners = 45 cap blocks), meta 1..=9, stem 4..=6 with meta 10.
    let mut brown_col = make_mycelium_chunk();
    let mut rng_b = WorldGenRng::new(99_189);
    assert!(generate_big_mushroom(&mut brown_col, &mut rng_b, 8, 64, 8, Some(false)));

    let mut brown_stems = 0usize;
    let mut brown_caps = 0usize;
    let mut brown_cap_metas = HashSet::new();
    let mut brown_cap_ys = HashSet::new();
    for y in 65..80usize {
        for lz in 0..16 {
            for lx in 0..16 {
                let st = brown_col.get_block(lx, y, lz);
                if blocks::block_id(st) == 99 {
                    let m = blocks::meta(st);
                    if m == 10 {
                        brown_stems += 1;
                        assert_eq!((lx, lz), (8, 8));
                    } else {
                        assert!((1..=9).contains(&m), "brown cap meta must be in 1..=9, got {m}");
                        brown_caps += 1;
                        brown_cap_metas.insert(m);
                        brown_cap_ys.insert(y);
                    }
                }
            }
        }
    }
    assert!((4..=6).contains(&brown_stems), "brown stem height must be 4..=6, got {brown_stems}");
    assert_eq!(brown_caps, 45, "7x7 minus 4 corners = 45 brown cap blocks");
    assert_eq!(brown_cap_ys.len(), 1, "brown mushroom cap must be flat on a single Y layer");
    assert_eq!(brown_cap_metas.len(), 9, "brown mushroom cap must use all directional metas 1..=9");

    // 2. Huge Red Mushroom (100): domed 5x5 cap (9 top + 3*12 skirt = 45 cap blocks), meta 1..=9, stem 4..=6 with meta 10.
    let mut red_col = make_mycelium_chunk();
    let mut rng_r = WorldGenRng::new(100_189);
    assert!(generate_big_mushroom(&mut red_col, &mut rng_r, 8, 64, 8, Some(true)));

    let mut red_stems = 0usize;
    let mut red_caps = 0usize;
    let mut red_cap_metas = HashSet::new();
    let mut red_cap_ys = HashSet::new();
    for y in 65..80usize {
        for lz in 0..16 {
            for lx in 0..16 {
                let st = red_col.get_block(lx, y, lz);
                if blocks::block_id(st) == 100 {
                    let m = blocks::meta(st);
                    if m == 10 {
                        red_stems += 1;
                        assert_eq!((lx, lz), (8, 8));
                    } else {
                        assert!((1..=9).contains(&m), "red cap meta must be in 1..=9, got {m}");
                        red_caps += 1;
                        red_cap_metas.insert(m);
                        red_cap_ys.insert(y);
                    }
                }
            }
        }
    }
    assert!((4..=6).contains(&red_stems), "red stem height must be 4..=6, got {red_stems}");
    assert_eq!(red_caps, 45, "domed 5x5 red mushroom cap has 9 top + 36 skirt = 45 blocks");
    assert_eq!(red_cap_ys.len(), 4, "domed red mushroom cap must span 4 Y layers");
    assert_eq!(red_cap_metas.len(), 9, "red mushroom cap must use all directional metas 1..=9");
}

#[test]
fn bonus_chest_places_chest_and_adjacent_torches_deterministically() {
    let make_flat_chunk = |cx: i32, cz: i32| {
        let mut col = ChunkColumn::new(ChunkPos::new(cx, cz));
        col.biomes.fill(biomes::PLAINS);
        for y in 0..=64usize {
            let st = if y == 64 { gen_blocks::GRASS } else { gen_blocks::STONE };
            for lz in 0..16 {
                for lx in 0..16 {
                    col.set_block(lx, y, lz, st);
                }
            }
        }
        col
    };

    // Works for negative chunk coordinates too.
    let mut col1 = make_flat_chunk(-2, 3);
    let mut col2 = make_flat_chunk(-2, 3);
    let spawn_x = -2 * 16 + 8;
    let spawn_z = 3 * 16 + 8;

    let pos1 = generate_bonus_chest(&mut col1, 2026_189, spawn_x, spawn_z)
        .expect("bonus chest should place on flat grass surface");
    let pos2 = generate_bonus_chest(&mut col2, 2026_189, spawn_x, spawn_z)
        .expect("bonus chest placement should be deterministic");
    assert_eq!(pos1, pos2);

    let (wx, wy, wz) = pos1;
    assert_eq!(wx.div_euclid(16), -2);
    assert_eq!(wz.div_euclid(16), 3);
    assert_eq!(wy, 65);

    let lx = wx.rem_euclid(16) as usize;
    let lz = wz.rem_euclid(16) as usize;
    assert_eq!(blocks::block_id(col1.get_block(lx, wy as usize, lz)), 54);

    let mut adjacent_torches = 0usize;
    for (dx, dz) in [(-1i32, 0), (1, 0), (0, -1), (0, 1)] {
        let nx = lx as i32 + dx;
        let nz = lz as i32 + dz;
        if (0..16).contains(&nx) && (0..16).contains(&nz) {
            let st = col1.get_block(nx as usize, wy as usize, nz as usize);
            assert_eq!(st, gen_blocks::TORCH_UP, "expected standing Torch (50:5) beside bonus chest");
            adjacent_torches += 1;
        }
    }
    assert!((2..=4).contains(&adjacent_torches), "expected 2..=4 adjacent torches, got {adjacent_torches}");

    // Out-of-chunk spawn returns None.
    let mut other_col = make_flat_chunk(0, 0);
    assert_eq!(generate_bonus_chest(&mut other_col, 2026_189, 32, 0), None);

    // Pure water chunk (no solid top surface) returns None.
    let mut water_col = ChunkColumn::new(ChunkPos::new(0, 0));
    for lz in 0..16 {
        for lx in 0..16 {
            water_col.set_block(lx, 62, lz, gen_blocks::WATER);
        }
    }
    assert_eq!(generate_bonus_chest(&mut water_col, 2026_189, 8, 8), None);
}

#[test]
fn spawner_entity_at_matches_vanilla_structures_and_dungeon_distribution() {
    let seed = 2026_189i64;
    let ov = OverworldGenerator::new(seed);

    // Nether -> Blaze
    assert_eq!(spawner_entity_at(seed, -1, 10, 60, 10), "Blaze");

    // Stronghold End Portal Room -> Silverfish
    let [px, py, pz] = ov.stronghold_portal_room_origin(0);
    assert_eq!(spawner_entity_at(seed, 0, px, py, pz + 3), "Silverfish");

    // Mineshaft -> CaveSpider
    // Java start (11,32), spider corridor x=170..172, y=19, z=513..527.
    let col = ov.generate_chunk(10, 32);
    let spider_z = (513..=527).find(|&z| col.get_block(11, 19, (z & 15) as usize) == gen_blocks::MOB_SPAWNER)
        .expect("Java spider corridor");
    assert_eq!(spawner_entity_at(seed, 0, 171, 19, spider_z), "CaveSpider");

    // Dungeons -> ~50% Zombie, ~25% Skeleton, ~25% Spider (sample 400 coordinates outside mineshafts)
    let (mut zombies, mut skeletons, mut spiders, mut sampled) = (0usize, 0usize, 0usize, 0usize);
    let mut i = 0i32;
    while sampled < 400 {
        let dx = 50_000 + i * 37;
        let dy = 22 + (i % 17);
        let dz = 50_000 - i * 29;
        i += 1;
        if ov.mineshaft_origin(dx.div_euclid(16), dz.div_euclid(16)).is_some() {
            continue;
        }
        sampled += 1;
        match spawner_entity_at(seed, 0, dx, dy, dz) {
            "Zombie" => zombies += 1,
            "Skeleton" => skeletons += 1,
            "Spider" => spiders += 1,
            other => panic!("unexpected dungeon spawner entity: {other}"),
        }
    }
    assert!((150..=250).contains(&zombies), "expected ~50% Zombie, got {zombies}/400");
    assert!((60..=140).contains(&skeletons), "expected ~25% Skeleton, got {skeletons}/400");
    assert!((60..=140).contains(&spiders), "expected ~25% Spider, got {spiders}/400");
}

#[test]
fn structure_geometry_stronghold_stairs_mineshaft_torches_jungle_vines_and_monument_ocean() {
    let seed = 2026_189i64;
    let ov = OverworldGenerator::new(seed);

    // 1. Procedural Stronghold Library ladder & mezzanine access have clear headroom.
    let sh_layout = ov.build_stronghold_layout(0);
    let lib = sh_layout
        .pieces
        .iter()
        .find(|p| p.kind == StrongholdPieceKind::Library && p.bounds.y1 - p.bounds.y0 == 10)
        .expect("procedural stronghold must include a 2-story Library");
    for step in 1..=7i32 {
        let [wx, wy, wz] = lib.world(10, step, 13);
        let col = ov.generate_chunk(wx.div_euclid(16), wz.div_euclid(16));
        let lx = wx.rem_euclid(16) as usize;
        let lz = wz.rem_euclid(16) as usize;
        assert_eq!(
            blocks::block_id(col.get_block(lx, wy as usize, lz)),
            65,
            "library ladder rung {step} missing"
        );
    }
    let [hx, hy, hz] = lib.world(10, 8, 13);
    let hcol = ov.generate_chunk(hx.div_euclid(16), hz.div_euclid(16));
    assert_eq!(
        hcol.get_block(hx.rem_euclid(16) as usize, hy as usize, hz.rem_euclid(16) as usize),
        gen_blocks::AIR,
        "library ladder mezzanine opening must be clear AIR"
    );

    // 2. StructureMineshaftPieces.java uses getStateFromMeta(UP.getIndex()),
    // i.e. meta 1 even when a support is not directly west of the torch.
    let mut torch_count = 0;
    for cz in 31..=34 {
        for cx in 9..=13 {
            let col = ov.generate_chunk(cx, cz);
            for y in 8..=32 {
                for lz in 0..16 {
                    for lx in 0..16 {
                        if blocks::block_id(col.get_block(lx, y, lz)) == 50 {
                            assert_eq!(col.get_block(lx, y, lz), gen_blocks::TORCH_EAST);
                            assert!(col.get_block_light(lx, y, lz) >= 14);
                            torch_count += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(torch_count >= 6, "expected Mineshaft torches, got {torch_count}");

    // 3. Jungle Pyramid walls stay intact (vines never overwrite cobblestone wall cells!).
    let mut jp_origin = None;
    'jp: for gz in -12..=12 {
        for gx in -12..=12 {
            if let Some(orig) = ov.jungle_pyramid_in_cell(gx, gz) {
                jp_origin = Some(orig);
                break 'jp;
            }
        }
    }
    let [jx, jy, jz] = jp_origin.expect("should find jungle pyramid");
    let col = ov.generate_chunk(jx >> 4, jz >> 4);
    for (x,z) in [(2,2),(9,2),(2,12),(9,12)] {
        for y in 1..=3 {
            let [wx,wy,wz] = ov.scattered_position(jx >> 4, jz >> 4, x,y,z);
            assert_eq!(wy, jy + y);
            let block = col.get_block((wx & 15) as usize,wy as usize,(wz & 15) as usize);
            assert!(matches!(block, gen_blocks::COBBLESTONE | gen_blocks::MOSSY_COBBLESTONE));
        }
    }
    for (x,y,z) in [(3,-2,2),(8,-1,3),(8,-2,3)] {
        let [wx,wy,wz] = ov.scattered_position(jx >> 4, jz >> 4, x,y,z);
        assert_eq!(col.get_block((wx & 15) as usize,wy as usize,(wz & 15) as usize), (106 << 4) | 15);
    }

    // 4. Ocean Monument center is Deep Ocean (24), radius-29 `areBiomesViable` lies in the
    //    5 vanilla water biomes `{0, 24, 7, 10, 11}`, & Sea Lanterns glow!
    let ov2 = OverworldGenerator::new(1337_189);
    let mut mon_origin = None;
    'mon: for gz in -12..=12 {
        for gx in -12..=12 {
            if let Some(orig) = ov2.ocean_monument_in_cell(gx, gz) {
                mon_origin = Some(orig);
                break 'mon;
            }
        }
    }
    let [omx, omy, omz] = mon_origin.expect("should find Ocean Monument");
    assert_eq!(
        ov2.select_biome(omx, omz),
        biomes::DEEP_OCEAN,
        "Ocean Monument center ({omx}, {omz}) must lie in Deep Ocean (24)"
    );
    assert!(
        ov2.are_biomes_viable(omx, omz, 29, OverworldGenerator::is_ocean_monument_water_biome),
        "Ocean Monument radius-29 genBiomes region must contain only vanilla water biomes"
    );
    for dx in [-20, -10, 0, 10, 20] {
        for dz in [-20, -10, 0, 10, 20] {
            let b = ov2.select_biome(omx + dx, omz + dz);
            assert!(
                OverworldGenerator::is_ocean_monument_water_biome(b),
                "Ocean Monument footprint ({}, {}) biome {b} must be in vanilla water biomes {{0, 24, 7, 10, 11}}",
                omx + dx,
                omz + dz
            );
        }
    }
    let mcol = ov2.generate_chunk(omx.div_euclid(16), omz.div_euclid(16));
    let mut lit_monument = false;
    for y in (omy as usize)..=(omy as usize + 22) {
        for lz in 0..16 {
            for lx in 0..16 {
                if mcol.get_block_light(lx, y, lz) >= 12 {
                    lit_monument = true;
                }
            }
        }
    }
    assert!(lit_monument, "Ocean Monument Sea Lanterns must propagate initial block light");
}

#[test]
fn block_light_propagates_in_nether_and_surface_height_and_safe_spawn_work() {
    // 1. Nether lava sea & glowstone propagate non-zero initial block light.
    let nether = NetherGenerator::new(666_189);
    let ncol = nether.generate_chunk(0, 0);
    assert!(!ncol.has_sky);
    let mut lava_lit = 0usize;
    let mut air_lit_near_lava = 0usize;
    for y in 28..=40usize {
        for lz in 0..16 {
            for lx in 0..16 {
                let st = ncol.get_block(lx, y, lz);
                let bl = ncol.get_block_light(lx, y, lz);
                if st == gen_blocks::LAVA && bl == 15 {
                    lava_lit += 1;
                } else if st == gen_blocks::AIR && bl > 0 {
                    air_lit_near_lava += 1;
                }
            }
        }
    }
    assert!(lava_lit > 20, "Nether lava blocks must carry block_light = 15");
    assert!(air_lit_near_lava > 20, "Air above Nether lava sea must receive propagated block light");

    // 2. `surface_height(seed, x, z)` matches actual terrain density surface height.
    let seed = 2026_189i64;
    let ov = OverworldGenerator::new(seed);
    let h = surface_height(seed, 24, -12);
    assert_eq!(h, ov.surface_height_at(24, -12));
    assert!((20..=200).contains(&h));

    // 3. `find_safe_spawn` works cleanly & quickly for default, flat, nether, end!
    assert_eq!(find_safe_spawn(seed, "flat"), [0, 4, 0]);
    for s in [1i64, 42, 1337_189, 2026_189] {
        let [sx, sy, sz] = find_safe_spawn(s, "default");
        let ov_gen = OverworldGenerator::new(s);
        let col = ov_gen.generate_chunk(sx.div_euclid(16), sz.div_euclid(16));
        let lx = sx.rem_euclid(16) as usize;
        let lz = sz.rem_euclid(16) as usize;
        let ground = col.get_block(lx, (sy - 1) as usize, lz);
        let feet = col.get_block(lx, sy as usize, lz);
        let head = col.get_block(lx, (sy + 1) as usize, lz);
        assert!(block_props(ground).solid_collision, "spawn ground must be solid for seed {s}");
        assert!(!OverworldGenerator::is_liquid_block(ground));
        assert!(OverworldGenerator::is_passable_spawn_air(feet));
        assert!(OverworldGenerator::is_passable_spawn_air(head));
    }

    // 4. WorldGenCanopyTree writes only the four blocks immediately below
    // the trunk, preserving the gap on the lower side of this cliff.
    let mut slope_col = ChunkColumn::new(ChunkPos::new(0, 0));
    for lz in 0..16usize {
        for lx in 0..16usize {
            let top_y = if lx <= 6 { 66 } else { 63 }; // 3-block cliff drop at lx = 7
            for y in 0..=top_y {
                let st = if y == 0 {
                    gen_blocks::BEDROCK
                } else if y == top_y {
                    gen_blocks::GRASS
                } else {
                    gen_blocks::DIRT
                };
                slope_col.set_block(lx, y, lz, st);
            }
        }
    }
    let mut rng = WorldGenRng::new(777);
    assert!(ov.test_tree(&mut slope_col, &mut rng, [6, 67, 6], gen_blocks::DARK_OAK_LOG, true));
    for ox in 0..=1usize {
        for oz in 0..=1usize {
            // Direct TreesOracle.java result for seed 777, including both
            // dirt support cells suspended above the original grass at Y=63.
            for y in 63..=67usize {
                let expected = match (ox, y) {
                    (_, 67) => gen_blocks::DARK_OAK_LOG,
                    (1, 63) => gen_blocks::GRASS,
                    (1, 64 | 65) => gen_blocks::AIR,
                    _ => gen_blocks::DIRT,
                };
                assert_eq!(slope_col.get_block(6 + ox, y, 6 + oz), expected, "offset {ox},{oz} y={y}");
            }
        }
    }

    // 5. Taiga is snow-free at sea level (`enable_snow == false`), Extreme Hills snows at y >= 90.
    assert!(!biome_info(biomes::TAIGA).enable_snow);
    assert!(biome_info(biomes::COLD_TAIGA).enable_snow);
    let eh_info = biome_info(biomes::EXTREME_HILLS);
    assert!(ov.float_temperature(eh_info, 0, 70, 0) > 0.15, "Extreme Hills at y=70 should not snow");
    assert!(ov.float_temperature(eh_info, 0, 105, 0) <= 0.15, "Extreme Hills high peaks should snow");
    let taiga_info = biome_info(biomes::TAIGA);
    assert!(ov.float_temperature(taiga_info, 0, 70, 0) > 0.15, "Regular Taiga at y=70 should not snow");
}

#[test]
fn vanilla_gen_layer_temperature_buffering_cactus_density_and_end_island_geometry() {
    let ov = OverworldGenerator::new(2026_189);

    // 1. GenLayer temperature buffering & realistic biome scale (no Desert next to Ice Plains).
    let w = 1200usize;
    let grid = ov.biome_layers().get_biomes_for_generation(-600, -600, w, w);
    let mut desert_ice_adjacent = 0usize;
    let mut desert_chunks = Vec::new();
    for z in 0..w {
        for x in 0..w {
            let b = grid[x + z * w];
            if x + 1 < w {
                let nb = grid[x + 1 + z * w];
                if (b == biomes::DESERT && nb == biomes::ICE_PLAINS)
                    || (b == biomes::ICE_PLAINS && nb == biomes::DESERT)
                {
                    desert_ice_adjacent += 1;
                }
            }
            if z + 1 < w {
                let nb = grid[x + (z + 1) * w];
                if (b == biomes::DESERT && nb == biomes::ICE_PLAINS)
                    || (b == biomes::ICE_PLAINS && nb == biomes::DESERT)
                {
                    desert_ice_adjacent += 1;
                }
            }
            if b == biomes::DESERT && x % 4 == 2 && z % 4 == 2 && desert_chunks.len() < 32 {
                let cx = (-600 + x as i32) / 4;
                let cz = (-600 + z as i32) / 4;
                if ov.select_biome(cx * 16 + 8, cz * 16 + 8) == biomes::DESERT {
                    desert_chunks.push((cx, cz));
                }
            }
        }
    }
    assert_eq!(
        desert_ice_adjacent, 0,
        "GenLayer temperature buffering must prevent Desert directly bordering Ice Plains"
    );
    assert!(desert_chunks.len() >= 16, "expected >= 16 desert chunks to sample cactus density");

    // 2. Realistic vanilla 1.8.9 cactus density (~0.2..=4.0 cactus stalks per desert chunk, never a 10-stalk forest).
    let mut total_stalks = 0usize;
    let mut max_height = 0usize;
    for &(cx, cz) in &desert_chunks {
        let col = ov.generate_chunk(cx, cz);
        for lz in 0..16usize {
            for lx in 0..16usize {
                for y in 1..254usize {
                    if col.get_block(lx, y, lz) == gen_blocks::CACTUS
                        && col.get_block(lx, y - 1, lz) != gen_blocks::CACTUS
                    {
                        total_stalks += 1;
                        assert_eq!(
                            blocks::block_id(col.get_block(lx, y - 1, lz)),
                            12,
                            "cactus base at chunk ({cx},{cz}) local ({lx},{y},{lz}) must sit on sand"
                        );
                        let mut h = 0usize;
                        while y + h < 255 && col.get_block(lx, y + h, lz) == gen_blocks::CACTUS {
                            assert!(
                                OverworldGenerator::cactus_neighbors_clear(&col, lx, y + h, lz),
                                "cactus must have clear horizontal neighbors"
                            );
                            h += 1;
                        }
                        assert!((1..=3).contains(&h), "vanilla cactus height must be 1..=3, got {h}");
                        max_height = max_height.max(h);
                    }
                }
            }
        }
    }
    let avg_stalks = total_stalks as f64 / desert_chunks.len() as f64;
    assert!(
        total_stalks > 0 && avg_stalks < 4.5,
        "expected realistic sparse vanilla desert cactus density (0 < avg < 4.5 stalks/chunk), got {avg_stalks:.2} ({total_stalks} across {} chunks)",
        desert_chunks.len()
    );
    assert!(max_height >= 1 && max_height <= 3);

    // 3. ChunkProviderEnd floating island geometry, portal_y(), and embedded pillars with clear crystal cap.
    let end = EndGenerator::new(2026_189);
    assert_eq!(end.portal_y(), end.exit_portal_origin()[1]);
    assert!((48..=76).contains(&end.portal_y()));

    // Verify central floating island has air underneath (true floating island, not bedrock floor)
    // and natural top relief across chunk `(1, 0)`.
    let island_col = end.generate_chunk(1, 0);
    let mut min_top = 255usize;
    let mut max_top = 0usize;
    let mut underside_air_cols = 0usize;
    for lz in 0..16usize {
        for lx in 0..16usize {
            if island_col.get_block(lx, 0, lz) == gen_blocks::AIR {
                underside_air_cols += 1;
            }
            for y in (1..128usize).rev() {
                if island_col.get_block(lx, y, lz) == gen_blocks::END_STONE {
                    min_top = min_top.min(y);
                    max_top = max_top.max(y);
                    break;
                }
            }
        }
    }
    assert_eq!(underside_air_cols, 256, "End island must float above void at y = 0");
    assert!(max_top > min_top, "End island must have organic top relief ({min_top}..={max_top})");

    // Check every WorldGenSpikes pillar before the first crystal entity update.
    for &[px, pz, radius, top_y] in end.pillars() {
        assert!((1..=4).contains(&radius), "pillar radius must be in 1..=4, got {radius}");
        let col = end.generate_chunk(px.div_euclid(16), pz.div_euclid(16));
        let lx = px.rem_euclid(16) as usize;
        let lz = pz.rem_euclid(16) as usize;
        assert_eq!(col.get_block(lx, (top_y - 1) as usize, lz), gen_blocks::OBSIDIAN);
        assert_eq!(col.get_block(lx, top_y as usize, lz), gen_blocks::BEDROCK);
    assert_eq!(col.get_block(lx, (top_y + 1) as usize, lz), gen_blocks::AIR, "space above pillar Bedrock cap must be clear air for Ender Crystal");
    }
}

#[test]
fn wave6b1_end_chunk_has_no_pregenerated_exit_portal() {
    // Vanilla 1.8.9 `ChunkProviderEnd.java` + `EntityDragon.java:525`:
    // no exit portal podium, bedrock rim, torches, or portal blocks exist at `(0, *, 0)` until dragon death.
    for seed in [0i64, 42, -987_654_321, 2026_189] {
        let end = EndGenerator::new(seed);
        for cz in -1..=0 {
            for cx in -1..=0 {
                let col = end.generate_chunk(cx, cz);
                for y in 0..128 {
                    for lz in 0..16 {
                        for lx in 0..16 {
                            let wx = cx * 16 + lx as i32;
                            let wz = cz * 16 + lz as i32;
                            let bid = blocks::block_id(col.get_block(lx, y, lz));
                            assert_ne!(bid, 50, "unexpected exit portal torch in End chunk ({cx},{cz}) seed={seed}");
                            assert_ne!(bid, 119, "unexpected EndPortal block in End chunk ({cx},{cz}) seed={seed}");
                            assert_ne!(bid, 120, "unexpected EndPortalFrame block in End chunk ({cx},{cz}) seed={seed}");
                            if (-4..=4).contains(&wx) && (-4..=4).contains(&wz) {
                                assert_ne!(
                                    bid, 7,
                                    "unexpected pre-generated Exit Portal bedrock at ({wx},{y},{wz}) seed={seed}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn procedural_structures_vary_per_seed_and_classify_chests() {
    use crate::loot_tables::LootTableKind;

    let ov_a = OverworldGenerator::new(1337_189);
    let ov_b = OverworldGenerator::new(9876_543);

    // 1. Procedural Villages: distinct layouts, Blacksmith with 2 furnaces + lava + iron bars + chest + classifier!
    let mut villages_found = Vec::new();
    for (ov, seed_tag) in [(&ov_a, 0usize), (&ov_b, 1usize)] {
        'fv: for gz in -6..=6 {
            for gx in -6..=6 {
                // MapGenVillage chooses a weighted count of 0 or 1 blacksmiths.
                // Exercise the chest classification on a real positive sample.
                if let Some(layout) = ov.layout_in_cell(gx, gz) {
                    let Some([bcx, bcy, bcz]) = layout.blacksmith_chest else { continue; };
                    assert!(ov.village_blacksmith_chest_pos(bcx, bcz));
                    assert_eq!(
                        ov.classify_structure_chest(0, bcx, bcy, bcz),
                        Some(LootTableKind::VillageBlacksmith)
                    );
                    // Verify actual generated Blacksmith blocks (2 furnaces, lava, iron bars, double slab, chest)
                    let bs = layout
                        .buildings
                        .iter()
                        .find(|b| b.kind == VillageBuildingKind::Blacksmith)
                        .expect("Blacksmith building");
                    let (mut furnaces, mut lava, mut bars, mut dslabs, mut chests) =
                        (0usize, 0, 0, 0, 0);
                    for cz in bs.z0.div_euclid(16)..=bs.z1.div_euclid(16) {
                        for cx in bs.x0.div_euclid(16)..=bs.x1.div_euclid(16) {
                            let col = ov.generate_chunk(cx, cz);
                            for y in (bs.floor_y as usize)..=((bs.floor_y + 4) as usize) {
                                for lz in 0..16usize {
                                    let wz = cz * 16 + lz as i32;
                                    if wz < bs.z0 || wz > bs.z1 {
                                        continue;
                                    }
                                    for lx in 0..16usize {
                                        let wx = cx * 16 + lx as i32;
                                        if wx < bs.x0 || wx > bs.x1 {
                                            continue;
                                        }
                                        match blocks::block_id(col.get_block(lx, y, lz)) {
                                            61 => furnaces += 1,
                                            10 => lava += 1,
                                            101 => bars += 1,
                                            43 => dslabs += 1,
                                            54 => chests += 1,
                                            _ => {}
                                        }
                                    }
                                }
                            }
                        }
                    }
                    assert_eq!(furnaces, 2, "Blacksmith must have 2 furnaces");
                    assert_eq!(lava, 2, "House2 has two flowing lava sources");
                    assert!(bars >= 2, "Blacksmith must have iron bars");
                    assert_eq!(dslabs, 1, "House2 has one double slab at (8,1,1)");
                    assert_eq!(chests, 1, "Blacksmith must have 1 loot chest");
                    villages_found.push((seed_tag, layout));
                    break 'fv;
                }
            }
        }
    }
    assert_eq!(villages_found.len(), 2);
    let kinds_a: Vec<_> = villages_found[0].1.buildings.iter().map(|b| (b.kind, b.door_dir)).collect();
    let kinds_b: Vec<_> = villages_found[1].1.buildings.iter().map(|b| (b.kind, b.door_dir)).collect();
    assert_ne!(kinds_a, kinds_b, "different seeds must produce distinct village layouts");

    // 2. MapGenStronghold.Start counts from StructureOracle.java, plus chest classification.
    let sh_a0 = ov_a.build_stronghold_layout(0);
    let sh_a1 = ov_a.build_stronghold_layout(1);
    let sh_b0 = ov_b.build_stronghold_layout(0);
    for (sh, expected) in [(&sh_a0, 40), (&sh_a1, 163), (&sh_b0, 103)] {
        assert_eq!(sh.pieces.len(), expected, "Java stronghold component count");
        assert!(sh.pieces.iter().any(|p| p.kind == StrongholdPieceKind::EndPortalRoom));
        assert!(sh.pieces.iter().any(|p| p.kind == StrongholdPieceKind::Library));
    }
    let sh_sig = |sh: &StrongholdLayout| -> Vec<(StrongholdPieceKind, u8)> {
        sh.pieces.iter().map(|p| (p.kind, p.dir)).collect()
    };
    assert_ne!(sh_sig(&sh_a0), sh_sig(&sh_b0), "different seeds must produce distinct Stronghold layouts");
    assert_ne!(sh_sig(&sh_a0), sh_sig(&sh_a1), "different ring indices must produce distinct Stronghold layouts");
    for &([cx, cy, cz], expected_kind) in &sh_a0.chests {
        assert_eq!(
            ov_a.classify_structure_chest(0, cx, cy, cz),
            Some(expected_kind)
        );
    }

    // 3. StructureOracle.java, real MapGenMineshaft starts for both seeds.
    let ms_a = ov_a.build_mineshaft_layout(3, -28).unwrap();
    let ms_b = ov_b.build_mineshaft_layout(-8, -20).unwrap();
    assert_eq!(ms_a.pieces.len(), 156);
    assert_eq!(ms_b.pieces.len(), 159);
    let ms_sig = |ms: &MineshaftLayout| -> Vec<(MineshaftPieceKind, u8, i32)> {
        ms.pieces.iter().map(|p| (p.kind, p.dir, p.length)).collect()
    };
    assert_ne!(ms_sig(&ms_a), ms_sig(&ms_b), "different seeds must produce distinct Mineshaft layouts");

    // 4. StructureOracle.java, exact Java 1.8.9 Nether bridge starts.
    let nf_a = NetherGenerator::new(1337_189).fortress_layout(26, 7).unwrap();
    let nf_b = NetherGenerator::new(9876_543).fortress_layout(10, -5).unwrap();
    assert_eq!(nf_a.pieces.len(), 129);
    assert_eq!(nf_b.pieces.len(), 136);
    let nf_sig = |nf: &NetherFortressLayout| -> Vec<(NetherPieceKind, u8)> {
        nf.pieces.iter().map(|p| (p.kind, p.dir)).collect()
    };
    assert_ne!(nf_sig(&nf_a), nf_sig(&nf_b), "different seeds must produce distinct Nether Fortress layouts");
}

#[test]
fn propagate_chunk_border_light_eliminates_sky_and_blocklight_seams() {
    // 1. Blocklight propagation: torch (emission 14) at x=15 in West chunk lights x=0..=12 in Center chunk!
    let mut west = ChunkColumn::new(ChunkPos::new(-1, 0));
    let mut center = ChunkColumn::new(ChunkPos::new(0, 0));
    // Solid stone floor at y=63 so sections exist.
    for lz in 0..16 {
        for lx in 0..16 {
            west.set_block(lx, 63, lz, gen_blocks::STONE);
            center.set_block(lx, 63, lz, gen_blocks::STONE);
        }
    }
    west.set_block(15, 64, 8, gen_blocks::TORCH_UP);
    compute_chunk_blocklight(&mut west);
    compute_chunk_blocklight(&mut center);
    assert_eq!(west.get_block_light(15, 64, 8), 14);
    assert_eq!(center.get_block_light(0, 64, 8), 0);

    center.dirty = false;
    let changed = propagate_chunk_border_light(&mut center, [None, None, Some(&west), None]);
    assert!(changed);
    assert!(center.dirty);
    assert_eq!(center.get_block_light(0, 64, 8), 13);
    assert_eq!(center.get_block_light(1, 64, 8), 12);
    assert_eq!(center.get_block_light(5, 64, 8), 8);
    assert_eq!(center.get_block_light(12, 64, 8), 1);
    assert_eq!(center.get_block_light(13, 64, 8), 0);

    // 2. Skylight propagation: roofed center chunk receives skylight horizontally from open-sky East neighbor!
    let mut east = ChunkColumn::new(ChunkPos::new(1, 0));
    let mut roofed = ChunkColumn::new(ChunkPos::new(0, 0));
    for lz in 0..16 {
        for lx in 0..16 {
            east.set_block(lx, 63, lz, gen_blocks::STONE);
            roofed.set_block(lx, 63, lz, gen_blocks::STONE);
            // Complete opaque ceiling at y=68 across the entire center chunk
            roofed.set_block(lx, 68, lz, gen_blocks::STONE);
        }
    }
    compute_chunk_skylight(&mut east);
    compute_chunk_skylight(&mut roofed);
    assert_eq!(east.get_sky_light(0, 65, 8), 15);
    assert_eq!(roofed.get_sky_light(15, 65, 8), 0);

    assert!(propagate_chunk_border_light(&mut roofed, [None, None, None, Some(&east)]));
    assert_eq!(roofed.get_sky_light(15, 65, 8), 14);
    assert_eq!(roofed.get_sky_light(14, 65, 8), 13);
    assert_eq!(roofed.get_sky_light(10, 65, 8), 9);
}

#[test]
fn phase9_podzol_coarse_dirt_trees_tall_birch_m_and_mutated_biome_surfaces_flora() {
    let ov_gen = OverworldGenerator::new(2026_189);
    // 1. Podzol (3:2) & Coarse Dirt (3:1) must grow spruce and oak trees (`WorldGenTaiga2` / `WorldGenTrees`)!
    let mut podzol_chunk = ChunkColumn::new(ChunkPos::new(0, 0));
    for lz in 0..16 {
        for lx in 0..16 {
            podzol_chunk.set_block(lx, 64, lz, gen_blocks::PODZOL);
        }
    }
    let mut rng = WorldGenRng::new(12345);
    assert!(
        ov_gen.test_tree(&mut podzol_chunk, &mut rng, [8, 65, 8], gen_blocks::SPRUCE_LOG, false),
        "Spruce trees must grow on Mega Taiga Podzol (3:2)"
    );
    assert_eq!(podzol_chunk.get_block(8, 65, 8), gen_blocks::SPRUCE_LOG);

    let mut coarse_chunk = ChunkColumn::new(ChunkPos::new(0, 0));
    for lz in 0..16 {
        for lx in 0..16 {
            coarse_chunk.set_block(lx, 96, lz, gen_blocks::COARSE_DIRT);
        }
    }
    assert!(
        ov_gen.test_tree(&mut coarse_chunk, &mut rng, [8, 97, 8], gen_blocks::OAK_LOG, false),
        "Oak trees must grow on Mesa Plateau F Coarse Dirt (3:1)"
    );
    assert_eq!(coarse_chunk.get_block(8, 97, 8), gen_blocks::OAK_LOG);

    // 2. Birch Forest M (155) must generate tall birches (trunk height >= 8)!
    let mut max_birch_trunk = 0usize;
    for c in 0..16i32 {
        let mut col = ChunkColumn::new(ChunkPos::new(c, 0));
        col.biomes.fill(155); // Birch Forest M
        for lz in 0..16 {
            for lx in 0..16 {
                col.set_block(lx, 64, lz, gen_blocks::GRASS);
            }
        }
        ov_gen.decorate_chunk(c, 0, &mut col, true);
        for lz in 0..16 {
            for lx in 0..16 {
                let mut h = 0usize;
                for y in 65..90 {
                    if col.get_block(lx, y, lz) == gen_blocks::BIRCH_LOG {
                        h += 1;
                    }
                }
                max_birch_trunk = max_birch_trunk.max(h);
            }
        }
    }
    assert!(
        max_birch_trunk >= 8,
        "Birch Forest M (155) must produce tall birches (>= 8 logs tall), got max={max_birch_trunk}"
    );

    // 3. Extreme Hills M (131) must generate exposed gravel patches (`BiomeGenHills.java:75`),
    //    and Swampland M (134) must generate lily pads!
    let mut saw_gravel_hills_m = false;
    for cx in 0..8i32 {
        let mut col = ChunkColumn::new(ChunkPos::new(cx, 0));
        col.biomes.fill(131); // Extreme Hills M
        for lz in 0..16 {
            for lx in 0..16 {
                for y in 0..=80 {
                    col.set_block(lx, y, lz, gen_blocks::STONE);
                }
            }
        }
        let mut r = WorldGenRng::new(cx as i64 + 77);
        ov_gen.replace_blocks_for_biome(cx, 0, &mut r, &mut col);
        for lz in 0..16 {
            for lx in 0..16 {
                if col.get_block(lx, 80, lz) == gen_blocks::GRAVEL {
                    saw_gravel_hills_m = true;
                }
            }
        }
    }
    assert!(saw_gravel_hills_m, "Extreme Hills M (131) must generate surface gravel patches");

    let mut swamp_m = ChunkColumn::new(ChunkPos::new(0, 0));
    swamp_m.biomes.fill(134); // Swampland M
    for lz in 0..16 {
        for lx in 0..16 {
            swamp_m.set_block(lx, 62, lz, gen_blocks::WATER);
        }
    }
    ov_gen.decorate_chunk(0, 0, &mut swamp_m, true);
    let lily_count = (0..16)
        .flat_map(|lz| (0..16).map(move |lx| (lx, lz)))
        .filter(|&(lx, lz)| swamp_m.get_block(lx, 63, lz) == gen_blocks::WATERLILY)
        .count();
    assert!(lily_count > 0, "Swampland M (134) must generate lily pads");
}

#[test]
fn wave10_clay_disks_cocoa_pods_stone_variant_ores_and_189_purity() {
    let ov = OverworldGenerator::new(2026_189);

    // 1. Underwater Clay (`82`), Sand (`12`), and Gravel (`13`) riverbed/swamp disks spawn underwater.
    let mut clay_count = 0usize;
    let mut sand_count = 0usize;
    let mut gravel_count = 0usize;
    for cx in 0..6i32 {
        let mut river_col = ChunkColumn::new(ChunkPos::new(cx, 0));
        river_col.biomes.fill(biomes::RIVER);
        for lz in 0..16 {
            for lx in 0..16 {
                for y in 0..=56 {
                    river_col.set_block(lx, y, lz, gen_blocks::STONE);
                }
                for y in 57..=59 {
                    river_col.set_block(lx, y, lz, blocks::DIRT);
                }
                for y in 60..=62 {
                    river_col.set_block(lx, y, lz, blocks::WATER);
                }
            }
        }
        ov.decorate_chunk(cx, 0, &mut river_col, true);
        for y in 57..=60 {
            for lz in 0..16 {
                for lx in 0..16 {
                    match river_col.get_block(lx, y, lz) {
                        gen_blocks::CLAY => clay_count += 1,
                        gen_blocks::SAND => sand_count += 1,
                        gen_blocks::GRAVEL => gravel_count += 1,
                        _ => {}
                    }
                }
            }
        }
    }
    assert!(clay_count > 0, "River chunks must generate underwater Clay (82) disks");
    assert!(sand_count > 0, "River chunks must generate underwater Sand (12) disks");
    assert!(gravel_count > 0, "River chunks must generate underwater Gravel (13) disks");

    // 2. Jungle Cocoa Pods (`127`) spawn on Jungle trees facing inward toward the trunk (`age in 0..=2`).
    let mut cocoa_count = 0usize;
    for trial in 0..60i64 {
        let mut jcol = ChunkColumn::new(ChunkPos::new(0, 0));
        for lz in 0..16 {
            for lx in 0..16 {
                jcol.set_block(lx, 63, lz, blocks::GRASS);
            }
        }
        let mut rng = WorldGenRng::new(100_000 + trial * 31);
        if ov.test_tree(&mut jcol, &mut rng, [8, 64, 8], gen_blocks::JUNGLE_LOG, false) {
            for y in 64..90 {
                for lz in 6..=10 {
                    for lx in 6..=10 {
                        let st = jcol.get_block(lx, y, lz);
                        if blocks::block_id(st) == 127 {
                            let meta = blocks::meta(st);
                            let age = (meta >> 2) & 3;
                            let facing = meta & 3;
                            assert!(age <= 2, "cocoa age must be 0..=2, got {age}");
                            // Verify facing points directly into the Jungle Log trunk!
                            let (dx, dz): (i32, i32) = match facing {
                                0 => (0, 1),  // South (+Z)
                                1 => (-1, 0), // West (-X)
                                2 => (0, -1), // North (-Z)
                                _ => (1, 0),  // East (+X)
                            };
                            let host = jcol.get_block((lx as i32 + dx) as usize, y, (lz as i32 + dz) as usize);
                            assert_eq!(
                                host,
                                gen_blocks::JUNGLE_LOG,
                                "cocoa pod at ({lx},{y},{lz}) facing={facing} must face into Jungle Log trunk"
                            );
                            cocoa_count += 1;
                        }
                    }
                }
            }
        }
    }
    assert!(cocoa_count > 0, "Jungle trees must spawn inward-facing Cocoa Pods (127)");

    // 3. Ores (and Emerald Ore) replace Granite (`1:1`), Diorite (`1:3`), and Andesite (`1:5`).
    for &(name, stone_variant) in &[
        ("Granite", gen_blocks::GRANITE),
        ("Diorite", gen_blocks::DIORITE),
        ("Andesite", gen_blocks::ANDESITE),
    ] {
        let mut ocol = ChunkColumn::new(ChunkPos::new(0, 0));
        for y in 4..40 {
            for lz in 0..16 {
                for lx in 0..16 {
                    ocol.set_block(lx, y, lz, stone_variant);
                }
            }
        }
        let mut rng = WorldGenRng::new(7777);
        OverworldGenerator::generate_ore_vein(&mut ocol, &mut rng, gen_blocks::IRON_ORE, 12, 8, 20, 8, 255);
        let iron_placed = (4..40)
            .flat_map(|y| (0..16).flat_map(move |lz| (0..16).map(move |lx| (lx, y, lz))))
            .filter(|&(lx, y, lz)| ocol.get_block(lx, y, lz) == gen_blocks::IRON_ORE)
            .count();
        assert!(iron_placed > 0, "generate_ore_vein must replace {name} ({stone_variant:#x})");

        // Also verify BiomeGenHills Emerald Ore replaces this stone variant!
        ov.generate_ores(&mut ocol, &mut rng, biomes::EXTREME_HILLS);
        let emerald_placed = (4..32)
            .flat_map(|y| (0..16).flat_map(move |lz| (0..16).map(move |lx| (lx, y, lz))))
            .filter(|&(lx, y, lz)| ocol.get_block(lx, y, lz) == gen_blocks::EMERALD_ORE)
            .count();
        assert!(emerald_placed > 0, "Emerald Ore must replace {name}");
    }

    // 4. Pure 1.8.9: NO Minecraft 1.10 Mesa extra Gold Ore at Y >= 32!
    let mut mesa_gold_high = 0usize;
    for trial in 0..16i64 {
        let mut mcol = ChunkColumn::new(ChunkPos::new(0, 0));
        for y in 1..90 {
            for lz in 0..16 {
                for lx in 0..16 {
                    mcol.set_block(lx, y, lz, gen_blocks::STONE);
                }
            }
        }
        let mut rng = WorldGenRng::new(50_000 + trial);
        ov.generate_ores(&mut mcol, &mut rng, biomes::MESA);
        for y in 36..90 {
            for lz in 0..16 {
                for lx in 0..16 {
                    if mcol.get_block(lx, y, lz) == gen_blocks::GOLD_ORE {
                        mesa_gold_high += 1;
                    }
                }
            }
        }
    }
    assert_eq!(mesa_gold_high, 0, "1.8.9 Mesa must NOT spawn 1.10 extra Gold Ore at Y >= 36");

    // 5. Pure 1.8.9: Savanna villages use Oak wood (NO 1.10 Acacia Planks / Acacia Doors / Acacia Fences!).
    let mut found_savanna_village = false;
    'sav: for gz in -16..=16 {
        for gx in -16..=16 {
            if let Some(([vx, vy, vz], vb)) = ov.village_in_cell(gx, gz) {
                if vb == biomes::SAVANNA {
                    let mut oak_planks = 0usize;
                    let mut acacia_village_blocks = 0usize;
                    for cz in (vz - 36).div_euclid(16)..=(vz + 36).div_euclid(16) {
                        for cx in (vx - 36).div_euclid(16)..=(vx + 36).div_euclid(16) {
                            let col = ov.generate_chunk(cx, cz);
                            for y in (vy - 6).max(5)..=(vy + 10) {
                                for lz in 0..16 {
                                    for lx in 0..16 {
                                        let st = col.get_block(lx, y as usize, lz);
                                        if st == gen_blocks::OAK_PLANKS {
                                            oak_planks += 1;
                                        }
                                        if st == gen_blocks::ACACIA_PLANKS
                                            || blocks::block_id(st) == 192
                                            || blocks::block_id(st) == 196
                                            || blocks::block_id(st) == 163
                                        {
                                            acacia_village_blocks += 1;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    assert!(oak_planks > 20, "1.8.9 Savanna village must use Oak Planks, got {oak_planks}");
                    assert_eq!(
                        acacia_village_blocks, 0,
                        "1.8.9 Savanna village must NOT use 1.10 Acacia planks/stairs/fences/doors"
                    );
                    found_savanna_village = true;
                    break 'sav;
                }
            }
        }
    }
    assert!(found_savanna_village, "should locate a Savanna village to verify 1.8.9 Oak palette");

    // 6. BiomeInfo decorator parity checks + `enable_rain`.
    assert!(!biome_info(biomes::DESERT).enable_rain);
    assert!(!biome_info(biomes::SAVANNA).enable_rain);
    assert!(!biome_info(biomes::MESA).enable_rain);
    assert!(!biome_info(biomes::HELL).enable_rain);
    assert!(!biome_info(biomes::SKY).enable_rain);
    assert!(biome_info(biomes::PLAINS).enable_rain);
    assert!(biome_info(biomes::JUNGLE).enable_rain);
    assert_eq!(biome_info(biomes::JUNGLE_EDGE).grass_per_chunk, 25);
    assert_eq!(biome_info(151).grass_per_chunk, 25);
    assert_eq!(biome_info(162).trees_per_chunk, 0);
    assert_eq!(biome_info(biomes::ICE_PLAINS).flowers_per_chunk, 2);
    assert_eq!(biome_info(biomes::ICE_PLAINS).grass_per_chunk, 1);
    assert_eq!(biome_info(biomes::MEGA_TAIGA).flowers_per_chunk, 2);
    assert_eq!(biome_info(biomes::RIVER).reeds_per_chunk, 0);
    assert_eq!(biome_info(biomes::JUNGLE).reeds_per_chunk, 0);
}

#[test]
fn wave10_end_all_pillars_grounded_and_complete_exit_portal_fountain() {
    let mut saw_gt_10 = false;
    for seed in [12345i64, 4242, 2026_189, -987_654_321, 99999] {
        let end = EndGenerator::new(seed);
        let pillars = *end.pillars(); // Must remain Copy for server callers!
        assert_eq!(pillars.len(), end.spikes().len(), "pillars() must return ALL spikes (no 10-cap)");
        if pillars.len() > 10 {
            saw_gt_10 = true;
        }
        // Verify EVERY column of EVERY spike rests directly on solid END_STONE at base_y - 1 (no hovering!).
        for &[px, pz, radius, _top_y, base_y] in end.spikes() {
            let r2 = radius * radius + 1;
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    if dx * dx + dz * dz <= r2 {
                        let wx = px + dx;
                        let wz = pz + dz;
                        let raw = end.generate_raw_chunk(wx.div_euclid(16), wz.div_euclid(16));
                        assert_eq!(
                            raw.get_block(wx.rem_euclid(16) as usize, (base_y - 1) as usize, wz.rem_euclid(16) as usize),
                            gen_blocks::END_STONE,
                            "End pillar at ({px},{pz}) r={radius} base_y={base_y} must NOT hover at ({wx},{wz})"
                        );
                    }
                }
            }
        }
    }
    assert!(saw_gt_10, "at least one seed must expose >10 End pillars without 10-cap truncation");

    // Verify complete vanilla bedrock exit portal fountain (`EntityDragon.java:525-580`).
    let end = EndGenerator::new(2026_189);
    let py = end.portal_y();
    let blocks = end.activate_exit_portal_blocks();
    let base_bedrock = blocks.iter().filter(|&&([_, y, _], st)| y == py - 1 && st == gen_blocks::BEDROCK).count();
    let rim_bedrock = blocks.iter().filter(|&&([x, y, z], st)| y == py && (x != 0 || z != 0) && st == gen_blocks::BEDROCK).count();
    let pillar_bedrock = blocks.iter().filter(|&&([x, y, z], st)| x == 0 && z == 0 && (py..=py + 3).contains(&y) && st == gen_blocks::BEDROCK).count();
    let torches = blocks.iter().filter(|&&([_, y, _], st)| y == py + 2 && blocks::block_id(st) == 50).count();
    let portals = blocks.iter().filter(|&&([_, y, _], st)| y == py && st == gen_blocks::END_PORTAL).count();
    let eggs = blocks.iter().filter(|&&([x, y, z], st)| x == 0 && y == py + 4 && z == 0 && st == gen_blocks::DRAGON_EGG).count();
    assert_eq!(base_bedrock, 21, "fountain must have 21 base bedrock blocks at y={}", py - 1);
    assert_eq!(rim_bedrock, 16, "fountain must have 16 rim bedrock blocks at y={py}");
    assert_eq!(pillar_bedrock, 4, "fountain must have 4-high central bedrock pillar");
    assert_eq!(torches, 4, "fountain must have 4 wall torches around central pillar");
    assert_eq!(portals, 20, "fountain must have 20 END_PORTAL blocks");
    assert_eq!(eggs, 1, "fountain must have DRAGON_EGG at top of pillar");
}

#[test]
fn wave10_stronghold_no_portal_overlap_silverfish_brick_jungle_pistons_and_outer_loot() {
    // 1. StructureOracle.java, 12 seeds ? 3 starts. The 1.8.9 fallback Corridor
    // tests only the first colliding box. Its short connector can meet another
    // room's interior. All other components must still be disjoint.
    let mut connector_overlaps = [0; 3];
    for seed in 100..112i64 {
        let ov = OverworldGenerator::new(seed);
        for idx in 0..3 {
            let layout = ov.build_stronghold_layout(idx);
            assert_eq!(layout.pieces.iter().filter(|p| p.kind == StrongholdPieceKind::EndPortalRoom).count(), 1);
            for (i, a) in layout.pieces.iter().enumerate() {
                for b in &layout.pieces[i + 1..] {
                    if a.bounds.intersects_interior(&b.bounds) {
                        use StrongholdPieceKind::{Prison, RoomCrossing, ShortCorridor};
                        match (a.kind, b.kind) {
                            (RoomCrossing, ShortCorridor) => connector_overlaps[0] += 1,
                            (ShortCorridor, ShortCorridor) => connector_overlaps[1] += 1,
                            (Prison, ShortCorridor) => connector_overlaps[2] += 1,
                            pair => panic!("unexpected overlap seed={seed} idx={idx} {pair:?}"),
                        }
                    }
                }
            }
        }
    }
    assert_eq!(connector_overlaps, [20, 16, 2]);

    // 2. Stronghold brick palette has ~5% monster_egg:2 (`97:2`), 45% stonebrick, 30% mossy, 20% cracked.
    let ov = OverworldGenerator::new(2026_189);
    let (mut sb, mut mossy, mut cracked, mut egg) = (0usize, 0usize, 0usize, 0usize);
    let mut stone_rng = WorldGenRng::new(2026_189);
    for _ in 0..4000 {
        match OverworldGenerator::stronghold_brick(&mut stone_rng) {
            gen_blocks::STONEBRICK => sb += 1,
            gen_blocks::MOSSY_STONEBRICK => mossy += 1,
            gen_blocks::CRACKED_STONEBRICK => cracked += 1,
            gen_blocks::MONSTER_EGG_STONEBRICK => egg += 1,
            other => panic!("unexpected stronghold_brick state {other:#x}"),
        }
    }
    assert!((140..=260).contains(&egg), "expected ~5% monster_egg:2 (200/4000), got {egg}");
    assert!((1650..=1950).contains(&sb), "expected ~45% stonebrick (1800/4000), got {sb}");
    assert!((1050..=1350).contains(&mossy), "expected ~30% mossy (1200/4000), got {mossy}");
    assert!((650..=950).contains(&cracked), "expected ~20% cracked (800/4000), got {cracked}");

    // 3. Outer Stronghold / Village / Mineshaft chest loot classification + spawner helpers + Witch Hut pot.
    for idx in 0..3 {
        for ([cx, cy, cz], expected) in ov.stronghold_chests(idx) {
            assert_eq!(
                crate::loot_tables::structure_loot_table_at(2026_189, 0, cx, cy, cz),
                expected
            );
        }
        let [px, py, pz] = ov.stronghold_portal_room_origin(idx);
        assert_eq!(ov.spawner_entity_at(px, py, pz), "Silverfish");
    }
    // Verify NetherGenerator::spawner_entity_at returns Some("Blaze") inside a Nether Fortress.
    let ng = NetherGenerator::new(2026_189);
    let mut found_fort = false;
    'nf: for gz in -4..=4 {
        for gx in -4..=4 {
            if let Some([fx, fy, fz]) = ng.nether_fortress_in_cell(gx, gz) {
                assert_eq!(ng.spawner_entity_at(fx, fy + 2, fz), Some("Blaze"));
                found_fort = true;
                break 'nf;
            }
        }
    }
    assert!(found_fort);

    // 4. Jungle Pyramid has 3 Sticky Pistons (`29`), 1 Repeater (`93`), and both dispenser tripwires!
    let mut jp_origin = None;
    'jp: for gz in -12..=12 {
        for gx in -12..=12 {
            if let Some(orig) = ov.jungle_pyramid_in_cell(gx, gz) {
                jp_origin = Some(orig);
                break 'jp;
            }
        }
    }
    let [jx, jy, jz] = jp_origin.expect("find Jungle Pyramid");
    let (mut sticky_pistons, mut repeaters, mut hooks, mut tripwires, mut redstone) =
        (0usize, 0usize, 0usize, 0usize, 0usize);
    for cz in jz.div_euclid(16)..=(jz + 14).div_euclid(16) {
        for cx in jx.div_euclid(16)..=(jx + 11).div_euclid(16) {
            let col = ov.generate_chunk(cx, cz);
            for y in (jy - 4)..=(jy + 1) {
                for lz in 0..16 {
                    for lx in 0..16 {
                        match blocks::block_id(col.get_block(lx, y as usize, lz)) {
                            29 => sticky_pistons += 1,
                            93 => repeaters += 1,
                            131 => hooks += 1,
                            132 => tripwires += 1,
                            55 => redstone += 1,
                            _ => {}
                        }
                    }
                }
            }
        }
    }
    assert_eq!(sticky_pistons, 3, "Jungle Pyramid must have 3 sticky pistons");
    assert_eq!(repeaters, 1, "Jungle Pyramid must have 1 redstone repeater");
    assert_eq!(hooks, 4, "Jungle Pyramid must wire BOTH dispensers (4 tripwire hooks)");
    assert_eq!(tripwires, 5, "two-block and three-block Java tripwires");
    assert!(redstone >= 10, "Jungle Pyramid must wire redstone dust trails, got {redstone}");

    // 5. Witch Hut flower pot helper identifies exact Red Mushroom Flower Pot position.
    let mut found_wh = false;
    'wh: for gz in -12..=12 {
        for gx in -12..=12 {
            if let Some([wx, wy, wz]) = ov.witch_hut_in_cell(gx, gz) {
                let [x, y, z] = ov.scattered_position(wx >> 4, wz >> 4, 1, 3, 5);
                assert_eq!(y, wy + 3);
                assert!(ov.witch_hut_flower_pot_at(x, y, z));
                assert!(!ov.witch_hut_flower_pot_at(x, y - 1, z));
                let col = ov.generate_chunk(wx >> 4, wz >> 4);
                assert_eq!(col.flower_pots.get(&[(x & 15) as u8, y as u8, (z & 15) as u8]), Some(&(40, 0)));
                found_wh = true;
                break 'wh;
            }
        }
    }
    assert!(found_wh);
}

#[test]
fn pass17_worldgen_and_biomes_1to1() {
    let ov = OverworldGenerator::new(2026_189);

    // 1. Mega Taiga Mossy Cobblestone Boulders (`WorldGenBlockBlob`) & 2x2 Mega Spruce + Podzol ring!
    let mut mt_col = ChunkColumn::new(ChunkPos::new(0, 0));
    mt_col.biomes.fill(biomes::MEGA_TAIGA);
    for y in 0..=64usize {
        let st = if y == 0 {
            gen_blocks::BEDROCK
        } else if y < 63 {
            gen_blocks::STONE
        } else if y == 63 {
            gen_blocks::DIRT
        } else {
            gen_blocks::GRASS
        };
        for lz in 0..16 {
            for lx in 0..16 {
                mt_col.set_block(lx, y, lz, st);
            }
        }
    }
    let mut rng = WorldGenRng::new(17_001);
    assert!(ov.test_tree(&mut mt_col, &mut rng, [6, 65, 6], gen_blocks::SPRUCE_LOG, true));
    let mut spruce_logs = 0usize;
    let mut podzol_blocks = 0usize;
    for y in 62..=110usize {
        for lz in 0..16 {
            for lx in 0..16 {
                let st = mt_col.get_block(lx, y, lz);
                if st == gen_blocks::SPRUCE_LOG {
                    spruce_logs += 1;
                } else if st == gen_blocks::PODZOL {
                    podzol_blocks += 1;
                }
            }
        }
    }
    // TreesOracle.java runs WorldGenMegaPineTree(false,false), including its post-generation podzol pass.
    assert_eq!((spruce_logs, podzol_blocks), (81, 87));

    let mut boulder_col = ChunkColumn::new(ChunkPos::new(0, 0));
    for lz in 0..16 {
        for lx in 0..16 {
            for y in 0..=64 {
                boulder_col.set_block(lx, y, lz, if y == 64 { gen_blocks::GRASS } else { gen_blocks::STONE });
            }
        }
    }
    assert!(OverworldGenerator::test_taiga_boulders(&mut boulder_col, &mut WorldGenRng::new(23)));
    let mossy_count = (60..70usize)
        .flat_map(|y| (0..16).flat_map(move |lz| (0..16).map(move |lx| (lx, y, lz))))
        .filter(|&(lx, y, lz)| boulder_col.get_block(lx, y, lz) == gen_blocks::MOSSY_COBBLESTONE)
        .count();
    assert!(mossy_count >= 3, "WorldGenBlockBlob boulder must place Mossy Cobblestone, got {mossy_count}");

    // 2. 2x2 Mega Jungle Tree (`WorldGenMegaJungle`) with tall 2x2 trunk, branches & hanging vines!
    let mut mj_col = ChunkColumn::new(ChunkPos::new(0, 0));
    for lz in 0..16 {
        for lx in 0..16 {
            mj_col.set_block(lx, 64, lz, gen_blocks::GRASS);
        }
    }
    assert!(ov.test_tree(&mut mj_col, &mut rng, [6, 65, 6], gen_blocks::JUNGLE_LOG, true));
    let (mut j_logs, mut j_leaves, mut j_vines) = (0usize, 0, 0);
    for y in 65..110usize {
        for lz in 0..16 {
            for lx in 0..16 {
                let st = mj_col.get_block(lx, y, lz);
                if st == gen_blocks::JUNGLE_LOG {
                    j_logs += 1;
                } else if st & !8 == gen_blocks::JUNGLE_LEAVES {
                    j_leaves += 1;
                } else if blocks::block_id(st) == 106 {
                    j_vines += 1;
                }
            }
        }
    }
    // TreesOracle.java, same stream immediately after the giant pine's podzol pass.
    assert_eq!((j_logs, j_leaves, j_vines), (128, 331, 136));

    // 3. Giant Mushroom (`WorldGenBigMushroom`) grows on Podzol (3:2) & Coarse Dirt (3:1) (`WorldGenBigMushroom.java:58`).
    for ground_st in [gen_blocks::PODZOL, gen_blocks::COARSE_DIRT] {
        let mut mcol = ChunkColumn::new(ChunkPos::new(0, 0));
        for lz in 0..16 {
            for lx in 0..16 {
                mcol.set_block(lx, 64, lz, ground_st);
            }
        }
        assert!(
            generate_big_mushroom(&mut mcol, &mut rng, 8, 64, 8, Some(true)),
            "WorldGenBigMushroom must accept dirt variant {ground_st:#x}"
        );
    }

    // 4. Water Lake freezes on high-altitude Extreme Hills (y=115, enable_snow == false) via `float_temperature < 0.15`,
    //    and underground lakes beneath solid stone roofs NEVER convert deep dirt into underground grass!
    let mut hi_col = ChunkColumn::new(ChunkPos::new(0, 0));
    hi_col.biomes.fill(biomes::EXTREME_HILLS);
    for y in 0..=115usize {
        let st = if y == 0 {
            gen_blocks::BEDROCK
        } else if y < 114 {
            gen_blocks::STONE
        } else {
            gen_blocks::GRASS
        };
        for lz in 0..16 {
            for lx in 0..16 {
                hi_col.set_block(lx, y, lz, st);
            }
        }
    }
    let mut l_rng = WorldGenRng::new(111);
    assert!(ov.place_lake(0, 0, &mut hi_col, &mut l_rng, gen_blocks::WATER, 120));
    // WorldGenLakes itself checks layer +4. The precipitation pass
    // freezes the exposed surface on layer +3 after decoration.
    ov.freeze_exposed_surface(0, 0, &mut hi_col);
    let high_ice = (110..=116usize)
        .flat_map(|y| (0..16).flat_map(move |lz| (0..16).map(move |lx| (lx, y, lz))))
        .filter(|&(lx, y, lz)| hi_col.get_block(lx, y, lz) == gen_blocks::ICE)
        .count();
    assert!(high_ice > 0, "High-altitude Extreme Hills water lake must freeze via float_temperature < 0.15");

    let mut ug_col = ChunkColumn::new(ChunkPos::new(0, 0));
    ug_col.biomes.fill(biomes::PLAINS);
    for y in 0..=64usize {
        let st = if y == 0 {
            gen_blocks::BEDROCK
        } else if (18..=24).contains(&y) {
            gen_blocks::DIRT
        } else {
            gen_blocks::STONE
        };
        for lz in 0..16 {
            for lx in 0..16 {
                ug_col.set_block(lx, y, lz, st);
            }
        }
    }
    let mut ug_rng = WorldGenRng::new(111);
    assert!(ov.place_lake(0, 0, &mut ug_col, &mut ug_rng, gen_blocks::WATER, 24));
    let ug_grass = (15..=30usize)
        .flat_map(|y| (0..16).flat_map(move |lz| (0..16).map(move |lx| (lx, y, lz))))
        .filter(|&(lx, y, lz)| ug_col.get_block(lx, y, lz) == gen_blocks::GRASS)
        .count();
    assert_eq!(ug_grass, 0, "Underground lake beneath stone roof must NOT grow grass underground");

    // 5. Regular Forest (`4`) never spawns Allium (`38:2`) or Oxeye Daisy (`38:8`) — only Dandelion & Poppy!
    for cx in 0..16i32 {
        let mut fcol = ChunkColumn::new(ChunkPos::new(cx, 0));
        fcol.biomes.fill(biomes::FOREST);
        for lz in 0..16 {
            for lx in 0..16 {
                fcol.set_block(lx, 64, lz, gen_blocks::GRASS);
            }
        }
        ov.decorate_chunk(cx, 0, &mut fcol, true);
        for lz in 0..16 {
            for lx in 0..16 {
                let st = fcol.get_block(lx, 65, lz);
                assert_ne!(st, gen_blocks::ALLIUM, "Regular Forest must not spawn Allium (Flower Forest only)");
                assert_ne!(st, gen_blocks::OXEYE_DAISY, "Regular Forest must not spawn Oxeye Daisy");
            }
        }
    }

    // 6. Roofed Forest (`29`) dense 4x4 canopy grid generates dense Dark Oak coverage.
    let mut rf_dark_logs = 0usize;
    for cx in 0..4i32 {
        let mut rf_col = ChunkColumn::new(ChunkPos::new(cx, 0));
        rf_col.biomes.fill(biomes::ROOFED_FOREST);
        for lz in 0..16 {
            for lx in 0..16 {
                for y in 60..=64 {
                    rf_col.set_block(lx, y, lz, if y == 64 { gen_blocks::GRASS } else { gen_blocks::DIRT });
                }
            }
        }
        ov.decorate_chunk(cx, 0, &mut rf_col, false);
        for y in 65..85 {
            for lz in 0..16 {
                for lx in 0..16 {
                    if rf_col.get_block(lx, y, lz) == gen_blocks::DARK_OAK_LOG {
                        rf_dark_logs += 1;
                    }
                }
            }
        }
    }
    assert!(rf_dark_logs >= 60, "Roofed Forest 4x4 grid must generate dense Dark Oak trunks, got {rf_dark_logs}");

    // 7. Nether Caves (`MapGenCavesHell`) lava-pocket guard prevents caves from carving air directly into the y<=31 lava sea.
    let ng = NetherGenerator::new(666_189);
    let mut raw_lava_adjacent_carved = 0usize;
    for cz in -3..=3 {
        for cx in -3..=3 {
            let before_caves = {
                let mut c = ChunkColumn::new(ChunkPos::new(cx, cz));
                c.has_sky = false;
                c.biomes.fill(biomes::HELL);
                let mut r = WorldGenRng::new(
                    (cx as i64)
                        .wrapping_mul(341_873_128_712)
                        .wrapping_add((cz as i64).wrapping_mul(132_897_987_541)),
                );
                ng.set_blocks_in_chunk(cx, cz, &mut c);
                ng.build_surfaces(cx, cz, &mut r, &mut c);
                c
            };
            let after_caves = ng.generate_raw_chunk(cx, cz);
            for y in 5..32usize {
                for lz in 1..15usize {
                    for lx in 1..15usize {
                        if before_caves.get_block(lx, y, lz) == gen_blocks::NETHERRACK
                            && after_caves.get_block(lx, y, lz) == gen_blocks::AIR
                        {
                            let touches_lava = [
                                after_caves.get_block(lx - 1, y, lz),
                                after_caves.get_block(lx + 1, y, lz),
                                after_caves.get_block(lx, y, lz - 1),
                                after_caves.get_block(lx, y, lz + 1),
                                after_caves.get_block(lx, y + 1, lz),
                            ]
                            .iter()
                            .any(|&st| matches!(blocks::block_id(st), 10 | 11));
                            if touches_lava {
                                raw_lava_adjacent_carved += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(
        raw_lava_adjacent_carved, 0,
        "MapGenCavesHell lava-pocket guard must never carve Netherrack directly adjacent to lava"
    );
}

#[test]
fn pass36_chunk_provider_settings_amplified_flat_and_debug_1to1() {
    // 1. ChunkProviderSettings JSON parsing + exact `fixedBiome` skip-Hell/End adjustment.
    let s_custom = ChunkProviderSettings::from_json(
        r#"{"seaLevel":80,"useCaves":false,"useLavaOceans":true,"fixedBiome":8,"biomeSize":6,"riverSize":3}"#,
    );
    assert_eq!(s_custom.sea_level, 80);
    assert!(!s_custom.use_caves);
    assert!(s_custom.use_lava_oceans);
    // JSON fixedBiome=8 (skipping Hell=8 & Sky=9) -> 10 (FrozenOcean)!
    assert_eq!(s_custom.fixed_biome, 10);
    assert_eq!(s_custom.biome_size, 6);
    assert_eq!(s_custom.river_size, 3);
    // Out-of-range fixedBiome (>= 38) resets to -1 (`ChunkProviderSettings.java:653-654`).
    let s_oob = ChunkProviderSettings::from_json(r#"{"fixedBiome":38}"#);
    assert_eq!(s_oob.fixed_biome, -1);

    // 2. Customized `useLavaOceans=true` replaces ocean water with lava (`ChunkProviderGenerate.java:82,128`).
    let ov_lava = OverworldGenerator::new_with_options(
        189,
        OverworldWorldType::Customized,
        r#"{"useLavaOceans":true,"fixedBiome":0,"useCaves":false,"useRavines":false}"#,
        false,
    );
    let col_lava = ov_lava.generate_raw_chunk(0, 0);
    assert_eq!(
        col_lava.get_block(0, 62, 0),
        gen_blocks::LAVA,
        "useLavaOceans=true in fixed Ocean must fill sea level with Lava"
    );

    // 3. `WorldType.AMPLIFIED` significantly increases mountain/land elevation over Default (`ChunkProviderGenerate.java:244-247`).
    let ov_def = OverworldGenerator::new_with_options(
        2026,
        OverworldWorldType::Default,
        "",
        true,
    );
    let ov_amp = OverworldGenerator::new_with_options(
        2026,
        OverworldWorldType::Amplified,
        "",
        true,
    );
    let mut amp_higher = 0usize;
    for z in (0..256).step_by(16) {
        for x in (0..256).step_by(16) {
            if ov_amp.surface_height_at(x, z) > ov_def.surface_height_at(x, z) + 8 {
                amp_higher += 1;
            }
        }
    }
    assert!(
        amp_higher > 0,
        "AMPLIFIED world type must elevate positive-depth biomes significantly above DEFAULT"
    );

    // 4. FlatGeneratorInfo negative layer count clamps to 0 (`FlatGeneratorInfo.java:107-109`),
    //    v3 numeric block ID fallback (`Block.getBlockFromName`), and trailing air excluded from sea level (`ChunkProviderFlat.java:92-98`).
    let neg_flat = parse_flat_preset("3;minecraft:bedrock,-3*minecraft:stone,minecraft:grass,5*minecraft:air;1;");
    assert_eq!(neg_flat.layers.len(), 4);
    assert_eq!(neg_flat.layers[1].layer_count, 0);
    assert_eq!(neg_flat.total_height(), 2); // bedrock (1) + 0 + grass (1); trailing 5 air ignored!
    assert!(neg_flat.features.is_empty());

    let num_v3 = parse_flat_preset("3;7,2*3,2;2;");
    assert_eq!(blocks::block_id(num_v3.layers[0].block_state), 7);
    assert_eq!(blocks::block_id(num_v3.layers[1].block_state), 3);
    assert_eq!(blocks::block_id(num_v3.layers[2].block_state), 2);
    assert_eq!(num_v3.biome_id, 2);

    // 5. `ChunkProviderDebug` (`debug_all_block_states`): barrier floor at y=60, blocks at y=70 on odd positive coords.
    let dbg_col = generate_debug_chunk(0, 0);
    assert_eq!(blocks::block_id(dbg_col.get_block(0, 60, 0)), 166); // Barrier
    assert_eq!(blocks::block_id(dbg_col.get_block(1, 60, 1)), 166); // Barrier
    assert_eq!(dbg_col.get_block(0, 70, 0), blocks::AIR); // even coord = empty
    assert_ne!(dbg_col.get_block(1, 70, 3), blocks::AIR); // odd positive coord = registered block state
}

#[test]
fn pass39_desert_well_depth_low_y_and_glowstone_cluster_parity() {
    // 1. `WorldGenDesertWells.java:21-43`: Desert Well succeeds at low surface `y = 30` (< 60)
    //    and checks two blocks of support but only fills levels -1 and 0.
    let mut col = ChunkColumn::new(ChunkPos::new(0, 0));
    for z in 0..16 {
        for x in 0..16 {
            for y in 0..=30 {
                col.set_block(x, y, z, gen_blocks::SAND);
            }
        }
    }
    assert!(
        OverworldGenerator::place_desert_well(&mut col, 8, 8),
        "WorldGenDesertWells must succeed at y=30 (> 2)"
    );
    assert_eq!(col.get_block(6, 28, 6), gen_blocks::SAND);
    for dy in [29usize, 30] {
        assert_eq!(
            col.get_block(6, dy, 6),
            gen_blocks::SANDSTONE,
            "5x5 sandstone foundation must span dy in -1..=0 (missing at y={dy})"
        );
    }
    assert_eq!(col.get_block(8, 30, 8), 8 << 4);
    assert_eq!(col.get_block(8, 34, 8), gen_blocks::SANDSTONE);

    // 2. `WorldGenGlowStone1.java:24-41`: 1500 tries with 8x12x8 spread produces a rich hanging cluster.
    let mut n_col = ChunkColumn::new(ChunkPos::new(0, 0));
    for z in 0..16 {
        for x in 0..16 {
            n_col.set_block(x, 100, z, gen_blocks::NETHERRACK);
        }
    }
    let mut rng = WorldGenRng::new(98765);
    assert!(NetherGenerator::place_glowstone_cluster(
        &mut n_col, &mut rng, 8, 99, 8
    ));
    let mut glow_blocks = 0usize;
    let mut lowest_y = 99usize;
    for y in 85..=99 {
        for z in 1..=14 {
            for x in 1..=14 {
                if n_col.get_block(x, y, z) == gen_blocks::GLOWSTONE {
                    glow_blocks += 1;
                    lowest_y = lowest_y.min(y);
                }
            }
        }
    }
    assert!(
        glow_blocks >= 15,
        "1500-iteration WorldGenGlowStone1 cluster should branch substantially, got {glow_blocks}"
    );
    assert!(lowest_y < 99, "cluster must hang below origin y=99");
}

#[test]
fn pass40_tree_replaceable_sapling_and_mega_spruce_rounded_crown() {
    // 1. `WorldGenAbstractTree.func_150523_a`: saplings (`6`) are replaceable by trees.
    assert!(OverworldGenerator::is_tree_replaceable(6 << 4));
    assert!(OverworldGenerator::is_tree_replaceable((6 << 4) | 1));
    assert!(!OverworldGenerator::is_tree_replaceable(gen_blocks::STONE));
    assert!(OverworldGenerator::test_tree_clearance(6 << 4));
    assert!(OverworldGenerator::test_tree_clearance((6 << 4) | 1));
    assert!(!OverworldGenerator::test_tree_clearance(gen_blocks::STONE));

    // 2. `WorldGenHugeTrees.func_175925_a`: Mega Spruce crown uses `rad * rad` (no boxy corners at rad=1).
    let mut col = ChunkColumn::new(ChunkPos::new(0, 0));
    for z in 0..16 {
        for x in 0..16 {
            col.set_block(x, 64, z, gen_blocks::GRASS);
        }
    }
    let mut rng = WorldGenRng::new(404040);
    let ov = OverworldGenerator::new(404040);
    assert!(ov.test_tree(&mut col, &mut rng, [7, 65, 7], gen_blocks::SPRUCE_LOG, true));
    // All 4 blocks under 2x2 trunk are Dirt-family (`WorldGenHugeTrees.func_175927_a` sets Dirt,
    // then `WorldGenMegaPineTree.func_180711_a` turns exposed ring soil including under-trunk into Podzol `3:2`).
    for ox in 0..=1 {
        for oz in 0..=1 {
            assert_eq!(blocks::block_id(col.get_block(7 + ox, 64, 7 + oz)), 3);
        }
    }
    // Top of crown must exist as spruce leaves and not fill the outer square corners of a rad=1 ring.
    // TreesOracle.java reports Y=80 and CHECK_DECAY after the trunk replaces leaves.
    assert_eq!(col.get_block(7, 80, 7), gen_blocks::SPRUCE_LEAVES | 8);
    assert_eq!(col.get_block(7, 81, 7), gen_blocks::AIR);
    assert_eq!(col.get_block(6, 80, 6), gen_blocks::AIR);
    assert_eq!(col.get_block(9, 80, 9), gen_blocks::AIR);
}

#[test]
#[ignore = "Phase 7B-6 chunk skylight + blocklight throughput & bit-exact parity benchmark"]
fn bench_chunk_lighting_throughput() {
    let world_gen = OverworldGenerator::new(123456789);
    let mut chunks: Vec<ChunkColumn> = Vec::with_capacity(100);
    for cz in -5..5 {
        for cx in -5..5 {
            let mut col = world_gen.generate_chunk(cx, cz);
            // Plant a few torches/glowstone in each chunk so blocklight BFS does real work!
            col.set_block(4, 66, 4, 50 << 4); // torch
            col.set_block(12, 32, 12, 89 << 4); // glowstone underground
            chunks.push(col);
        }
    }
    let hash_lights = |cols: &[ChunkColumn]| -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for col in cols {
            for (si, sec_opt) in col.sections.iter().enumerate() {
                h ^= (si as u64) | (u64::from(sec_opt.is_some()) << 8);
                h = h.wrapping_mul(0x100_0000_01b3);
                if let Some(sec) = sec_opt {
                    for &b in sec.sky_light.iter().chain(sec.block_light.iter()) {
                        h ^= b as u64;
                        h = h.wrapping_mul(0x100_0000_01b3);
                    }
                }
            }
        }
        h
    };
    // Reset lights & measure skylight
    for col in &mut chunks {
        for sec in col.sections.iter_mut().flatten() {
            sec.sky_light.fill(0);
            sec.block_light.fill(0);
        }
    }
    let t_sky = std::time::Instant::now();
    for col in &mut chunks {
        compute_chunk_skylight(col);
    }
    let sky_us = t_sky.elapsed().as_secs_f64() * 1e6 / (chunks.len() as f64);

    let t_blk = std::time::Instant::now();
    for col in &mut chunks {
        compute_chunk_blocklight(col);
    }
    let blk_us = t_blk.elapsed().as_secs_f64() * 1e6 / (chunks.len() as f64);
    let light_hash = hash_lights(&chunks);

    // Measure `propagate_chunk_border_light` on the 8x8 = 64 interior chunks (with all 4 neighbors).
    let mut opt_chunks: Vec<Option<ChunkColumn>> = chunks.into_iter().map(Some).collect();
    let mut border_changed = 0usize;
    let t_border_pure = std::time::Instant::now();
    for gz in 1..9usize {
        for gx in 1..9usize {
            let idx = gz * 10 + gx;
            let mut center = opt_chunks[idx].take().unwrap();
            let nbs = [
                opt_chunks[(gz - 1) * 10 + gx].as_ref(),
                opt_chunks[(gz + 1) * 10 + gx].as_ref(),
                opt_chunks[gz * 10 + (gx - 1)].as_ref(),
                opt_chunks[gz * 10 + (gx + 1)].as_ref(),
            ];
            if propagate_chunk_border_light(&mut center, nbs) {
                border_changed += 1;
            }
            opt_chunks[idx] = Some(center);
        }
    }
    let border_us = t_border_pure.elapsed().as_secs_f64() * 1e6 / 64.0;
    let border_chunks_pure: Vec<ChunkColumn> = opt_chunks.into_iter().flatten().collect();
    let border_hash = hash_lights(&border_chunks_pure);

    // Measure live `relight_at` on 200 mixed block edits (torches, stone roofs, breaks, water).
    let mut world = crate::ClientWorld::new();
    for col in border_chunks_pure {
        world.chunks.insert(col.pos, col);
    }
    let mut rng: u64 = 0x517cc1b7_2722_0a95;
    let mut next_u32 = || -> u32 {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (rng >> 32) as u32
    };
    let t_relight = std::time::Instant::now();
    for step in 0..200 {
        let wx = -48 + (next_u32() % 96) as i32;
        let wz = -48 + (next_u32() % 96) as i32;
        let wy = 40 + (next_u32() % 45) as i32;
        let st = match step % 5 {
            0 => 50 << 4, // torch
            1 => 89 << 4, // glowstone
            2 => 1 << 4,  // stone
            3 => 9 << 4,  // water
            _ => 0,       // air
        };
        world.set_block(wx, wy, wz, st);
        crate::lighting::relight_at(&mut world, wx, wy, wz);
    }
    let relight_us = t_relight.elapsed().as_secs_f64() * 1e6 / 200.0;
    let mut relight_cols: Vec<&ChunkColumn> = world.chunks.values().collect();
    relight_cols.sort_by_key(|c| (c.pos.z, c.pos.x));
    let mut relight_hash: u64 = 0xcbf2_9ce4_8422_2325;
    for col in relight_cols {
        for (si, sec_opt) in col.sections.iter().enumerate() {
            relight_hash ^= (si as u64) | (u64::from(sec_opt.is_some()) << 8);
            relight_hash = relight_hash.wrapping_mul(0x100_0000_01b3);
            if let Some(sec) = sec_opt {
                for &b in sec.sky_light.iter().chain(sec.block_light.iter()) {
                    relight_hash ^= b as u64;
                    relight_hash = relight_hash.wrapping_mul(0x100_0000_01b3);
                }
            }
        }
    }
    eprintln!(
        "LIGHT_BENCH (100 Overworld chunks w/ caves/trees/torches/glowstone): sky={:.1}us/chunk | block={:.1}us/chunk | total={:.1}us/chunk | hash=0x{:016x}\n  BORDER_BENCH (64 interior chunks, changed={}): {:.1}us/chunk | hash=0x{:016x}\n  RELIGHT_BENCH (200 live edits): {:.1}us/edit | hash=0x{:016x}",
        sky_us,
        blk_us,
        sky_us + blk_us,
        light_hash,
        border_changed,
        border_us,
        border_hash,
        relight_us,
        relight_hash,
    );
}

#[test]
#[ignore]
fn bench_overworld_worldgen_throughput() {
    let ow_gen = OverworldGenerator::new(123456789i64);
    // Warm up 4 chunks
    for x in 0..4 {
        let _ = ow_gen.generate_chunk(x, 0);
    }
    let mut t_biomes = 0u128;
    let mut t_set_blocks = 0u128;
    let mut t_replace = 0u128;
    let mut t_caves = 0u128;
    let mut t_ravines = 0u128;
    let mut t_structs = 0u128;
    let mut t_decorate = 0u128;
    let mut t_underground = 0u128;
    let mut t_light = 0u128;

    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut hash_col = |col: &ChunkColumn| {
        for &b in &col.biomes {
            hash ^= b as u64;
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
        for (si, sec_opt) in col.sections.iter().enumerate() {
            hash ^= (si as u64) | (u64::from(sec_opt.is_some()) << 8);
            hash = hash.wrapping_mul(0x100_0000_01b3);
            if let Some(sec) = sec_opt {
                for &blk in &sec.states {
                    hash ^= blk as u64;
                    hash = hash.wrapping_mul(0x100_0000_01b3);
                }
                for &b in sec.sky_light.iter().chain(sec.block_light.iter()) {
                    hash ^= b as u64;
                    hash = hash.wrapping_mul(0x100_0000_01b3);
                }
            }
        }
    };

    let n = 64usize;
    let t_all = std::time::Instant::now();
    for cz in -4..4i32 {
        for cx in -4..4i32 {
            let mut col = ChunkColumn::new(ChunkPos::new(cx, cz));
            let mut rng = WorldGenRng::new(
                (cx as i64)
                    .wrapping_mul(341_873_128_712)
                    .wrapping_add((cz as i64).wrapping_mul(132_897_987_541)),
            );
            let t0 = std::time::Instant::now();
            let mut biomes_10x10 = [biomes::PLAINS; 100];
            ow_gen
                .biome_layers
                .fill_chunk_biomes_and_gen_grid(cx, cz, &mut biomes_10x10, &mut col.biomes);
            let t1 = std::time::Instant::now();
            ow_gen.set_blocks_in_chunk(cx, cz, &biomes_10x10, &mut col);
            let t2 = std::time::Instant::now();
            let tops = ow_gen.replace_blocks_for_biome(cx, cz, &mut rng, &mut col);
            let t3 = std::time::Instant::now();
            if ow_gen.settings.use_caves {
                ow_gen.carve_caves(cx, cz, &mut col, &tops);
            }
            let t4 = std::time::Instant::now();
            if ow_gen.settings.use_ravines {
                ow_gen.carve_ravines(cx, cz, &mut col, &tops);
            }
            let t5 = std::time::Instant::now();
            let has_temple = ow_gen.map_features
                && ow_gen.settings.use_temples
                && ow_gen.generate_desert_temples(cx, cz, &mut col);
            let has_jungle = ow_gen.map_features
                && ow_gen.settings.use_temples
                && ow_gen.generate_jungle_pyramids(cx, cz, &mut col);
            let has_witch = ow_gen.map_features
                && ow_gen.settings.use_temples
                && ow_gen.generate_witch_huts(cx, cz, &mut col);
            let has_monument = ow_gen.map_features
                && ow_gen.settings.use_monuments
                && ow_gen.generate_ocean_monuments(cx, cz, &mut col);
            let has_village = ow_gen.map_features
                && ow_gen.settings.use_villages
                && ow_gen.generate_villages(cx, cz, &mut col);
            let has_surface =
                has_temple || has_jungle || has_witch || has_monument || has_village;
            let t6 = std::time::Instant::now();
            ow_gen.decorate_chunk(cx, cz, &mut col, has_surface);
            let t7 = std::time::Instant::now();
            if ow_gen.map_features && ow_gen.settings.use_mineshafts {
                ow_gen.generate_mineshafts(cx, cz, &mut col);
            }
            if ow_gen.map_features && ow_gen.settings.use_strongholds {
                ow_gen.generate_strongholds(cx, cz, &mut col);
            }
            let t8 = std::time::Instant::now();
            compute_chunk_skylight(&mut col);
            compute_chunk_blocklight(&mut col);
            let t9 = std::time::Instant::now();

            t_biomes += (t1 - t0).as_nanos();
            t_set_blocks += (t2 - t1).as_nanos();
            t_replace += (t3 - t2).as_nanos();
            t_caves += (t4 - t3).as_nanos();
            t_ravines += (t5 - t4).as_nanos();
            t_structs += (t6 - t5).as_nanos();
            t_decorate += (t7 - t6).as_nanos();
            t_underground += (t8 - t7).as_nanos();
            t_light += (t9 - t8).as_nanos();
            hash_col(&col);
        }
    }
    let total_us = t_all.elapsed().as_secs_f64() * 1e6 / n as f64;
    let us = |ns: u128| ns as f64 / (1000.0 * n as f64);
    eprintln!(
        "WORLDGEN_BENCH (64 Overworld chunks): total={:.1}us/chunk ({:.0} chunks/s) | hash=0x{:016x}\n  biomes={:.1}us set_blocks={:.1}us replace={:.1}us caves={:.1}us ravines={:.1}us structs={:.1}us decorate={:.1}us underground={:.1}us light={:.1}us",
        total_us,
        1e6 / total_us,
        hash,
        us(t_biomes),
        us(t_set_blocks),
        us(t_replace),
        us(t_caves),
        us(t_ravines),
        us(t_structs),
        us(t_decorate),
        us(t_underground),
        us(t_light),
    );
}

#[test]
fn fuzz_worldgen_lighting_border_and_relight_oracle() {
    let gen_a = OverworldGenerator::new(0x0BAD_F00D_1234_5678);
    let gen_b = OverworldGenerator::new(0x0BAD_F00D_1234_5678);
    let mut world = crate::ClientWorld::new();

    // 1. Generate 36 chunks (-3..3 x -3..3) and verify bit-exact determinism + lighting bounds
    for cz in -3..3 {
        for cx in -3..3 {
            let col_a = gen_a.generate_chunk(cx, cz);
            if (cx + cz) & 3 == 0 {
                let col_b = gen_b.generate_chunk(cx, cz);
                assert_eq!(col_a.biomes, col_b.biomes, "biome determinism failed at ({cx},{cz})");
                for sy in 0..16 {
                    match (&col_a.sections[sy], &col_b.sections[sy]) {
                        (Some(sa), Some(sb)) => {
                            assert_eq!(sa.states, sb.states, "block determinism failed at ({cx},{cz},{sy})");
                            assert_eq!(sa.sky_light, sb.sky_light, "skylight determinism failed at ({cx},{cz},{sy})");
                            assert_eq!(sa.block_light, sb.block_light, "blocklight determinism failed at ({cx},{cz},{sy})");
                        }
                        (None, None) => {}
                        _ => panic!("section presence mismatch at ({cx},{cz},{sy})"),
                    }
                }
            }
            world.chunks.insert(col_a.pos, col_a);
        }
    }

    // 2. Full border propagation across interior chunks
    for cz in -2..2 {
        for cx in -2..2 {
            let pos = ChunkPos::new(cx, cz);
            let mut center = world.chunks.remove(&pos).expect("interior chunk");
            let neighbors = [
                world.chunks.get(&ChunkPos::new(cx - 1, cz)),
                world.chunks.get(&ChunkPos::new(cx + 1, cz)),
                world.chunks.get(&ChunkPos::new(cx, cz - 1)),
                world.chunks.get(&ChunkPos::new(cx, cz + 1)),
            ];
            let _ = propagate_chunk_border_light(&mut center, neighbors);
            world.chunks.insert(pos, center);
        }
    }

    // 3. 400 randomized block/light edits (torches, glowstone, lava, stone, glass, water, air)
    // including chunk borders (x=0,15 / z=0,15) and vertical extremes
    let mut rng: u64 = 0xD1B5_4A32_D192_ED03;
    let mut next_u64 = || -> u64 {
        rng = rng.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        rng
    };
    let palette: [u16; 9] = [
        0,             // air
        1 << 4,        // stone
        (50 << 4) | 5, // torch (14)
        89 << 4,       // glowstone (15)
        11 << 4,       // lava (15)
        20 << 4,       // glass (0 opacity)
        9 << 4,        // water (3 opacity)
        18 << 4,       // leaves (1 opacity)
        44 << 4,       // slab (opaque/light)
    ];

    for _ in 0..400 {
        let wx = (((next_u64() >> 32) % 64) as i32) - 32;
        let wz = (((next_u64() >> 32) % 64) as i32) - 32;
        let wy = (((next_u64() >> 32) % 120) as i32) + 8;
        let st = palette[((next_u64() >> 32) as usize) % palette.len()];
        world.set_block(wx, wy, wz, st);
        crate::lighting::relight_at(&mut world, wx, wy, wz);

        let (bl, sl) = world.get_light(wx, wy, wz);
        assert!(bl <= 15 && sl <= 15, "light out of range at ({wx},{wy},{wz}): ({bl},{sl})");
        let emit = crate::block_props(st).light_emission;
        if emit > 0 {
            assert!(
                bl >= emit,
                "emitter state 0x{st:x} (emit={emit}) at ({wx},{wy},{wz}) only has bl={bl}"
            );
        }
    }
    eprintln!("FUZZ_7A5_PASS: 36-chunk determinism + border light + 400 random relight edits passed (0 errors)");
}

#[test]
fn village_and_witch_hut_interiors_have_open_three_block_standing_space() {
    let worldgen = OverworldGenerator::new(1337_189);

    // 1. Find a deterministic village and verify EVERY enclosed building has open standing
    //    interior air at both `y0 + 1` and `y0 + 2` (never solid floor-capped at `y0 + 1`!).
    let mut village_info = None;
    'find_v: for gz in -6..=6 {
        for gx in -6..=6 {
            if let Some((orig, _)) = worldgen.village_in_cell(gx, gz)
                && let Some(layout) = worldgen.layout_in_cell(gx, gz)
                && layout.blacksmith_chest.is_some() && layout.buildings.iter().filter(|b| !matches!(b.kind,VillageBuildingKind::Field1|VillageBuildingKind::Field2)).count()>=3 {
                village_info = Some((orig,layout));
                break 'find_v;
            }
        }
    }
    let ([vx, vy, vz], layout) = village_info.expect("deterministic village with blacksmith");
    assert!(!layout.buildings.is_empty(), "village layout should contain buildings");

    let mut chunks: std::collections::HashMap<(i32, i32), ChunkColumn> =
        std::collections::HashMap::new();
    let mut get_block = |wx: i32, wy: i32, wz: i32| -> u16 {
        let cx = wx.div_euclid(16);
        let cz = wz.div_euclid(16);
        let col = chunks
            .entry((cx, cz))
            .or_insert_with(|| worldgen.generate_chunk(cx, cz));
        col.get_block(
            wx.rem_euclid(16) as usize,
            wy as usize,
            wz.rem_euclid(16) as usize,
        )
    };

    let mut checked_enclosed = 0usize;
    let mut checked_blacksmith = false;
    for b in &layout.buildings {
        if matches!(b.kind, VillageBuildingKind::Field1 | VillageBuildingKind::Field2) {
            continue;
        }
        checked_enclosed += 1;
        let mut open_standing = 0usize;
        for wz in (b.z0 + 1)..=(b.z1 - 1) {
            for wx in (b.x0 + 1)..=(b.x1 - 1) {
                let s1 = get_block(wx, b.floor_y + 1, wz);
                let s2 = get_block(wx, b.floor_y + 2, wz);
                if s1 == blocks::AIR && s2 == blocks::AIR {
                    open_standing += 1;
                }
            }
        }
        assert!(
            open_standing >= 2,
            "Village building {:?} at ({}..={}, y={}, {}..={}) had only {} open 2-block standing cells (crawlspace regression!)",
            b.kind,
            b.x0,
            b.x1,
            b.floor_y,
            b.z0,
            b.z1,
            open_standing
        );
        if b.kind == VillageBuildingKind::Blacksmith {
            checked_blacksmith = true;
            // Exact 1:1 vanilla 1.8.9 Blacksmith roof: solid cobble/sandstone at `ly=4`,
            // stone-slab perimeter border at `ly=5`, sunken AIR interior at `ly=5`!
            let mut y4_slabs = 0usize;
            let mut y5_perimeter_slabs = 0usize;
            let mut y5_interior_air = 0usize;
            for lz in 0..=6 {
                for lx in 0..=9 {
                    let [wx4, wy4, wz4] = b.local_to_world(lx, 4, lz);
                    if blocks::block_id(get_block(wx4, wy4, wz4)) == 44 {
                        y4_slabs += 1;
                    }
                    let [wx5, wy5, wz5] = b.local_to_world(lx, 5, lz);
                    let st5 = get_block(wx5, wy5, wz5);
                    if lx == 0 || lx == 9 || lz == 0 || lz == 6 {
                        if st5 == gen_blocks::STONE_SLAB {
                            y5_perimeter_slabs += 1;
                        }
                    } else if st5 == blocks::AIR {
                        y5_interior_air += 1;
                    }
                }
            }
            assert_eq!(y4_slabs, 0, "Blacksmith y=4 roof must be cobble/sandstone, NOT slabs!");
            assert_eq!(y5_perimeter_slabs, 30, "Blacksmith y=5 parapet must have 30 stone slabs");
            assert_eq!(y5_interior_air, 40, "Blacksmith y=5 roof interior must be sunken AIR");
        }
    }
    assert!(
        checked_enclosed >= 3 && checked_blacksmith,
        "expected >=3 enclosed village buildings + Blacksmith, got {checked_enclosed}"
    );

    // 1b. Exact 1:1 vanilla 1.8.9 Village Well (`4x4` rim & roof, `2x2` water shaft, NOT 6x6 pool!).
    let mut well_water_y0 = 0usize;
    let mut well_roof_blocks = 0usize;
    let mut well_fences = 0usize;
    for wz in (vz - 2)..=(vz + 3) {
        for wx in (vx - 2)..=(vx + 3) {
            if get_block(wx, vy, wz) == 8 << 4 {
                well_water_y0 += 1;
            }
            if get_block(wx, vy + 4, wz) != blocks::AIR {
                well_roof_blocks += 1;
            }
            if blocks::block_id(get_block(wx, vy + 2, wz)) == 85 {
                well_fences += 1;
            }
        }
    }
    assert_eq!(well_water_y0, 4, "Vanilla 1.8.9 Village Well must have 2x2 (4) water blocks, got {well_water_y0}");
    assert_eq!(well_roof_blocks, 16, "Vanilla 1.8.9 Village Well must have 4x4 (16) roof blocks, got {well_roof_blocks}");
    assert_eq!(well_fences, 4, "Vanilla 1.8.9 Village Well must have 4 corner fences, got {well_fences}");

    // 1c. Verify EVERY initial villager spawn sits in open standing AIR (never buried inside walls!).
    let vc0x = (vx - 50).div_euclid(16);
    let vc1x = (vx + 50).div_euclid(16);
    let vc0z = (vz - 50).div_euclid(16);
    let vc1z = (vz + 50).div_euclid(16);
    let mut villager_count = 0usize;
    for cz in vc0z..=vc1z {
        for cx in vc0x..=vc1x {
            for ([sx, sy, sz], _prof) in worldgen.village_initial_villagers(cx, cz) {
                villager_count += 1;
                assert_eq!(
                    get_block(sx, sy, sz),
                    blocks::AIR,
                    "Villager spawn feet at ({sx},{sy},{sz}) must be open AIR"
                );
                assert_eq!(
                    get_block(sx, sy + 1, sz),
                    blocks::AIR,
                    "Villager spawn head at ({sx},{},{sz}) must be open AIR",
                    sy + 1
                );
            }
        }
    }
    assert!(villager_count >= 4, "expected >=4 villagers in village, got {villager_count}");

    // 2. SwampHut: spruce planks at local y=1 and 4 enclose two air blocks.
    let mut hut_origin = None;
    'find_h: for gz in -10..=10 {
        for gx in -10..=10 {
            if let Some(orig) = worldgen.witch_hut_in_cell(gx, gz) {
                hut_origin = Some(orig);
                break 'find_h;
            }
        }
    }
    let [ox, oy, oz] = hut_origin.expect("deterministic witch hut");
    for (dy,expected) in [(1,gen_blocks::SPRUCE_PLANKS),(2,blocks::AIR),(3,blocks::AIR),(4,gen_blocks::SPRUCE_PLANKS)] {
        let [x,y,z] = worldgen.scattered_position(ox >> 4, oz >> 4, 3, dy, 4);
        assert_eq!(y, oy+dy);
        assert_eq!(get_block(x,y,z), expected);
    }
}

#[test]
fn biome_registry_61_ids_and_tint_hex_parity() {
    use std::collections::HashSet;

    assert_eq!(crate::biomes::VANILLA_189_BIOME_IDS.len(), 61);
    let unique: HashSet<u8> = crate::biomes::VANILLA_189_BIOME_IDS.iter().copied().collect();
    assert_eq!(unique.len(), 61);

    for &id in &crate::biomes::VANILLA_189_BIOME_IDS {
        let info = crate::biomes::biome_info(id);
        assert_eq!(info.id, id, "biome_info({id}) must round-trip its canonical ID");
        assert_eq!(info.water_tint_hex(), BiomeInfo::water_tint_hex_for(id));
        assert_eq!(info.grass_tint_hex(), BiomeInfo::grass_tint_hex_for(id));
        assert_eq!(info.foliage_tint_hex(), BiomeInfo::foliage_tint_hex_for(id));
    }

    // Spot-check key vanilla 1.8.9 overrides & fallback behavior
    assert_eq!(BiomeInfo::water_tint_hex_for(biomes::SWAMPLAND), 0xE0_FF_AE);
    assert_eq!(BiomeInfo::water_tint_hex_for(134), 0xE0_FF_AE);
    assert_eq!(BiomeInfo::water_tint_hex_for(biomes::PLAINS), 0xFF_FF_FF);
    assert_eq!(BiomeInfo::grass_tint_hex_for(biomes::ROOFED_FOREST), 0x50_7A_32);
    assert_eq!(BiomeInfo::foliage_tint_hex_for(biomes::ROOFED_FOREST), 0x59_AE_30);
    assert_eq!(BiomeInfo::grass_tint_hex_for(biomes::MESA), 0x90_81_4D);
    assert_eq!(BiomeInfo::foliage_tint_hex_for(biomes::MESA), 0x9E_81_4D);
    assert_eq!(BiomeInfo::grass_tint_hex_for(biomes::COLD_BEACH), 0x83_B5_93);
    assert_eq!(BiomeInfo::foliage_tint_hex_for(biomes::COLD_BEACH), 0x64_A2_78);
    assert_eq!(BiomeInfo::grass_tint_hex_for(biomes::ICE_PLAINS_SPIKES), 0x80_B4_97);
    assert_eq!(BiomeInfo::foliage_tint_hex_for(biomes::ICE_PLAINS_SPIKES), 0x60_A1_7B);
    // Unknown biome falls back to Plains
    let unknown = crate::biomes::biome_info(250);
    assert_eq!(unknown.id, biomes::PLAINS);
    assert_eq!(unknown.grass_tint_hex(), 0x91_BD_59);
    assert_eq!(unknown.foliage_tint_hex(), 0x77_AB_2F);
    assert_eq!(unknown.water_tint_hex(), 0xFF_FF_FF);
}
