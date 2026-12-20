use std::collections::{HashMap, HashSet};

use valkyria_core::BlockPos;

use super::beacons::compute_beacon_beam_segments;
use super::spawning::{
    can_slime_spawn_at, pick_natural_spawns, pick_natural_spawns_full,
    pick_natural_spawns_with_context,
};
use super::structures::is_in_ocean_monument;
use super::villages::{is_valid_village_door, should_trigger_village_siege};
use super::*;
use crate::worldgen::biomes as wg_biomes;

#[inline]
const fn state(id: u16, meta: u8) -> u16 {
    (id << 4) | ((meta & 0x0F) as u16)
}

// ------------------------------------------------------------------------
// 1. SpawnerAnimals / NaturalMobSpawner
// ------------------------------------------------------------------------

#[test]
fn mob_category_caps_and_all_189_mob_ids() {
    assert_eq!(MobCategory::Hostile.max_count(), 70);
    assert_eq!(MobCategory::Passive.max_count(), 10);
    assert_eq!(MobCategory::Water.max_count(), 5);
    assert_eq!(MobCategory::Ambient.max_count(), 15);

    // Hostiles
    for id in [
        50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63, 64, 66, 67, 68,
    ] {
        assert_eq!(mob_category(id), MobCategory::Hostile, "mob id {id}");
    }
    // Ambient
    assert_eq!(mob_category(65), MobCategory::Ambient);
    // Water
    assert_eq!(mob_category(94), MobCategory::Water);
    // Passives
    for id in [90, 91, 92, 93, 95, 96, 97, 98, 99, 100, 101, 120] {
        assert_eq!(mob_category(id), MobCategory::Passive, "mob id {id}");
    }
}

#[test]
fn should_despawn_matches_entity_living() {
    // Persistent mobs never despawn regardless of distance or RNG.
    assert!(!should_despawn(200.0 * 200.0, true, 10_000, 0));

    // Instant despawn strictly beyond 128 blocks.
    assert!(!should_despawn(128.0 * 128.0, false, 0, 1));
    assert!(should_despawn(128.0 * 128.0 + 0.01, false, 0, 123));

    // Within 32 blocks never despawns even if idle > 600 and rng % 800 == 0.
    assert!(!should_despawn(32.0 * 32.0, false, 1000, 0));
    assert!(!should_despawn(10.0 * 10.0, false, 1000, 800));

    // Between 32 and 128: requires idle_ticks > 600 AND rng_u32 % 800 == 0.
    let mid_dist_sq = 64.0 * 64.0;
    assert!(!should_despawn(mid_dist_sq, false, 600, 0));
    assert!(!should_despawn(mid_dist_sq, false, 601, 1));
    assert!(should_despawn(mid_dist_sq, false, 601, 0));
    assert!(should_despawn(mid_dist_sq, false, 750, 1600));
}

#[test]
fn natural_spawns_overworld_night_hostiles_ring_and_caps() {
    let player = [0.0, 64.0, 0.0];
    let flat_stone = |p: BlockPos| {
        if p.y <= 63 { state(1, 0) } else { 0 }
    };
    let dark = |_: BlockPos| 4u8;

    let allowed_hostiles: HashSet<u8> = [54, 51, 50, 52, 58, 66, 55].into_iter().collect();
    let mut seen_types = HashSet::new();
    for seed in 0..100u64 {
        let spawns =
            pick_natural_spawns(0, 18_000, player, [0, 11, 6, 16], seed, flat_stone, dark);
        assert!(!spawns.is_empty(), "seed {seed} should spawn hostiles");
        assert!(spawns.len() <= 4, "pack size should be 1..=4");
        for s in spawns {
            assert!(allowed_hostiles.contains(&s.mob_type));
            seen_types.insert(s.mob_type);
            let dx = s.x - player[0];
            let dy = s.y - player[1];
            let dz = s.z - player[2];
            let dist_sq = dx * dx + dy * dy + dz * dz;
            assert!(
                (24.0 * 24.0..=128.0 * 128.0).contains(&dist_sq),
                "dist_sq={dist_sq}"
            );
            assert_eq!(s.y, 64.0);
        }
    }
    assert!(seen_types.contains(&54));
    assert!(seen_types.contains(&51));
    assert!(seen_types.contains(&50));
    assert!(seen_types.contains(&52));

    // Vanilla `SpawnerAnimals.java:59` (`count <= cap`): at exact cap (70/70) allows 1 final spawn,
    // and above cap (71/70) yields 0 spawns.
    let at_cap =
        pick_natural_spawns(0, 18_000, player, [70, 11, 6, 16], 42, flat_stone, dark);
    assert_eq!(at_cap.len(), 1);

    let over_cap = pick_natural_spawns(0, 18_000, player, [71, 11, 6, 16], 42, flat_stone, dark);
    assert!(over_cap.is_empty());

    // Bright light (light = 12) prevents hostile spawns and stone prevents passive spawns.
    let lit =
        pick_natural_spawns(0, 18_000, player, [0, 0, 6, 16], 42, flat_stone, |_| 12);
    assert!(lit.is_empty());
}

#[test]
fn natural_spawns_overworld_day_grass_passives() {
    let player = [100.0, 64.0, -50.0];
    let flat_grass = |p: BlockPos| {
        if p.y == 63 {
            state(2, 0) // Grass
        } else if p.y < 63 {
            state(3, 0)
        } else {
            0
        }
    };
    let bright = |_: BlockPos| 15u8;

    let allowed_passives: HashSet<u8> = [90, 91, 92, 93, 100, 101].into_iter().collect();
    let mut seen = HashSet::new();
    for seed in 0..80u64 {
        let spawns =
            pick_natural_spawns(0, 6_000, player, [71, 0, 6, 16], seed, flat_grass, bright);
        assert!(!spawns.is_empty());
        assert!(spawns.len() <= 4);
        for s in spawns {
            assert!(allowed_passives.contains(&s.mob_type));
            seen.insert(s.mob_type);
        }
    }
    assert!(seen.len() >= 4, "expected variety of passive mobs, saw {seen:?}");

    // Light < 9 blocks passive spawns.
    let dim =
        pick_natural_spawns(0, 6_000, player, [71, 0, 6, 16], 7, flat_grass, |_| 8);
    assert!(dim.is_empty());
}

#[test]
fn natural_spawns_nether_end_and_water() {
    let player = [0.0, 64.0, 0.0];
    // Open Nether (Netherrack 87): spawns ZombiePigman (57), Ghast (56), MagmaCube (62) — NOT Blazes!
    let flat_netherrack = |p: BlockPos| {
        if p.y <= 63 { state(87, 0) } else { 0 }
    };
    let nether_open_allowed: HashSet<u8> = [57, 56, 62].into_iter().collect();
    let mut seen_nether = HashSet::new();
    for seed in 0..500u64 {
        let spawns = pick_natural_spawns(
            -1,
            12_000,
            player,
            [0, 10, 5, 15],
            seed,
            flat_netherrack,
            |_| 10,
        );
        assert!(!spawns.is_empty());
        for s in spawns {
            assert!(
                nether_open_allowed.contains(&s.mob_type),
                "open Nether must only spawn PigZombie/Ghast/MagmaCube, got {}",
                s.mob_type
            );
            seen_nether.insert(s.mob_type);
        }
    }
    assert_eq!(seen_nether, nether_open_allowed);

    // Player-placed Nether Brick (112) OUTSIDE a deterministic Nether Fortress must NOT spawn
    // Blazes (61) or Wither Skeletons (51) (`ChunkProviderHell.java:376-389`).
    let flat_fortress = |p: BlockPos| {
        if p.y <= 63 { state(112, 0) } else { 0 }
    };
    for seed in 0..100u64 {
        let outside_spawns = pick_natural_spawns(
            -1,
            12_000,
            player,
            [0, 11, 6, 16],
            seed,
            flat_fortress,
            |_| 0,
        );
        for s in outside_spawns {
            assert!(
                nether_open_allowed.contains(&s.mob_type),
                "Nether Bricks outside a fortress must NOT spawn Blazes/WitherSkeletons, got {}",
                s.mob_type
            );
        }
    }

    // Inside a genuine deterministic Nether Fortress bounding box: spawns Blaze (61),
    // WitherSkeleton (51), ZombiePigman (57), MagmaCube (62)!
    let f_world_seed = 42_189i64;
    let fort_center = (0..100)
        .find_map(|i| {
            let bx = i * 128 + 8;
            let p = BlockPos::new(bx, 60, 8);
            is_in_nether_fortress_for_seed(f_world_seed, p).then_some(p)
        })
        .expect("should find a deterministic Nether Fortress");
    let fort_player = [fort_center.x as f64 - 30.0, fort_center.y as f64, fort_center.z as f64];
    let fort_floor = |p: BlockPos| {
        if p.y <= fort_center.y - 1 { state(112, 0) } else { 0 }
    };
    let fortress_allowed: HashSet<u8> = [61, 51, 57, 62].into_iter().collect();
    let mut seen_fortress = HashSet::new();
    for seed in 0..400u64 {
        let spawns = pick_natural_spawns_with_context(
            f_world_seed,
            -1,
            12_000,
            fort_player,
            [0, 11, 6, 16],
            seed,
            fort_floor,
            |_| 0,
            |_, _| wg_biomes::HELL,
        );
        for s in spawns {
            let sp = BlockPos::new(s.x.floor() as i32, s.y.floor() as i32, s.z.floor() as i32);
            if is_in_nether_fortress_for_seed(f_world_seed, sp) {
                assert!(
                    fortress_allowed.contains(&s.mob_type),
                    "Nether Fortress spawned unexpected mob {}",
                    s.mob_type
                );
                seen_fortress.insert(s.mob_type);
            }
        }
    }
    assert_eq!(seen_fortress, fortress_allowed);

    // End spawns only Endermen (58) with light <= 7 and 3-block clearance.
    let flat_endstone = |p: BlockPos| {
        if p.y <= 63 { state(121, 0) } else { 0 }
    };
    let end_spawns =
        pick_natural_spawns(1, 0, player, [0, 10, 5, 15], 11, flat_endstone, |_| 0);
    assert!(!end_spawns.is_empty());
    assert!(end_spawns.iter().all(|s| s.mob_type == 58));
    // Enderman blocked when ceiling is only 2 blocks high (`y >= 66` solid) or light > 7.
    let low_ceiling_end = |p: BlockPos| {
        if p.y <= 63 || p.y >= 66 { state(121, 0) } else { 0 }
    };
    assert!(
        pick_natural_spawns(1, 0, player, [0, 10, 5, 15], 11, low_ceiling_end, |_| 0).is_empty()
    );
    assert!(
        pick_natural_spawns(1, 0, player, [0, 10, 5, 15], 11, flat_endstone, |_| 8).is_empty()
    );

    // Water spawns Squid (94) strictly in y = 45..=62.
    let ocean = |p: BlockPos| {
        if p.y <= 40 {
            state(1, 0)
        } else if p.y <= 62 {
            state(9, 0)
        } else {
            0
        }
    };
    let water_spawns =
        pick_natural_spawns(0, 6_000, [0.0, 55.0, 0.0], [71, 11, 0, 16], 99, ocean, |_| 15);
    assert!(!water_spawns.is_empty());
    for s in water_spawns {
        assert_eq!(s.mob_type, 94);
        assert!((45.0..=62.0).contains(&s.y));
    }

    // Bedrock (7), Glass (20), Stained Glass (95), and bottom slabs (44:0, 126:0) NEVER allow spawns;
    // top slabs (44:8) DO allow spawns per vanilla 1.8.9!
    for &(bad_id, bad_meta) in &[(7u16, 0u8), (20, 0), (95, 0), (44, 0), (126, 0), (18, 0), (79, 0)] {
        let flat_bad = |p: BlockPos| {
            if p.y <= 63 { state(bad_id, bad_meta) } else { 0 }
        };
        let none =
            pick_natural_spawns(0, 18_000, player, [0, 10, 5, 15], 1, flat_bad, |_| 0);
        assert!(
            none.is_empty(),
            "mobs must NEVER spawn on block {bad_id}:{bad_meta}"
        );
    }
    let flat_top_slab = |p: BlockPos| {
        if p.y == 63 {
            state(44, 8) // upper stone slab (valid spawn surface in 1.8.9)
        } else if p.y < 63 {
            state(1, 0)
        } else {
            0
        }
    };
    let slab_spawns =
        pick_natural_spawns(0, 18_000, player, [0, 10, 5, 15], 1, flat_top_slab, |_| 0);
    assert!(!slab_spawns.is_empty(), "top half-slab (44:8) should allow mob spawns");
}

#[test]
fn slime_chunks_and_swamp_moon_phase_rules_match_vanilla_189() {
    let seed = 2026_189i64;
    // 1. Approximately 10% of chunks are slime chunks (`nextInt(10) == 0`).
    let mut slime_chunks = 0usize;
    let mut first_slime_chunk = None;
    for cz in -10..10 {
        for cx in -10..10 {
            if is_slime_chunk(seed, cx, cz) {
                slime_chunks += 1;
                if first_slime_chunk.is_none() {
                    first_slime_chunk = Some((cx, cz));
                }
            }
        }
    }
    assert!((20..=70).contains(&slime_chunks), "expected ~40/400 slime chunks, got {slime_chunks}");
    let (scx, scz) = first_slime_chunk.expect("should find a slime chunk");

    // Slime spawns below y=40 in slime chunk even at bright light = 15!
    let pos_low = BlockPos::new(scx * 16 + 8, 25, scz * 16 + 8);
    assert!(can_slime_spawn_at(seed, 0, wg_biomes::PLAINS, pos_low, 15, 1));
    // Never at y >= 40 in Plains.
    let pos_hi = BlockPos::new(scx * 16 + 8, 45, scz * 16 + 8);
    assert!(!can_slime_spawn_at(seed, 0, wg_biomes::PLAINS, pos_hi, 0, 1));

    // 2. Swamp Slimes depend on moon phase: full moon (day 0 -> factor 1.0) spawns, new moon (day 4 -> factor 0.0) NEVER spawns!
    assert_eq!(moon_phase(0), 0);
    assert_eq!(moon_phase_factor(0), 1.0);
    assert_eq!(moon_phase(4 * 24_000 + 18_000), 4);
    assert_eq!(moon_phase_factor(4 * 24_000 + 18_000), 0.0);

    let swamp_pos = BlockPos::new(100, 62, 100);
    let full_moon_hits = (0..100u64)
        .filter(|&r| can_slime_spawn_at(seed, 18_000, wg_biomes::SWAMPLAND, swamp_pos, 0, r))
        .count();
    let new_moon_hits = (0..100u64)
        .filter(|&r| {
            can_slime_spawn_at(
                seed,
                4 * 24_000 + 18_000,
                wg_biomes::SWAMPLAND,
                swamp_pos,
                0,
                r,
            )
        })
        .count();
    assert!(full_moon_hits > 20, "full moon in Swamp should allow Slimes, got {full_moon_hits}/100");
    assert_eq!(new_moon_hits, 0, "new moon (factor 0.0) in Swamp must NEVER spawn Slimes");

    // 3. `pick_natural_spawns_with_context` spawns Slimes underground in bright slime chunks (y < 40, light = 15).
    let player_under = [scx as f64 * 16.0 - 40.0, 25.0, scz as f64 * 16.0];
    let flat_cave = |p: BlockPos| {
        if p.y <= 24 { state(1, 0) } else { 0 }
    };
    let mut saw_slime_ctx = false;
    for r in 0..80u64 {
        let cands = pick_natural_spawns_with_context(
            seed,
            0,
            6_000,
            player_under,
            [0, 11, 6, 16],
            r,
            flat_cave,
            |_| 15,
            |_, _| wg_biomes::PLAINS,
        );
        for c in cands {
            assert_eq!(c.mob_type, 55, "only Slimes may spawn at light=15 underground in slime chunks");
            assert!(is_slime_chunk(seed, (c.x.floor() as i32).div_euclid(16), (c.z.floor() as i32).div_euclid(16)));
            saw_slime_ctx = true;
        }
    }
    assert!(saw_slime_ctx, "expected Slime spawns in bright underground slime chunks");
}

#[test]
fn mushroom_island_spawns_only_mooshrooms_and_cave_bats() {
    let player = [0.0, 64.0, 0.0];
    let flat_mycelium = |p: BlockPos| {
        if p.y == 63 {
            state(110, 0) // Mycelium
        } else if p.y < 63 {
            state(3, 0)
        } else {
            0
        }
    };
    let flat_grass = |p: BlockPos| {
        if p.y == 63 { state(2, 0) } else if p.y < 63 { state(3, 0) } else { 0 }
    };
    let ocean_water = |p: BlockPos| {
        if p.y <= 40 { state(1, 0) } else if p.y <= 62 { state(9, 0) } else { 0 }
    };

    for biome in [wg_biomes::MUSHROOM_ISLAND, wg_biomes::MUSHROOM_ISLAND_SHORE] {
        // 1. ZERO hostiles even in pitch dark (light = 0).
        for r in 0..40u64 {
            let hostiles = pick_natural_spawns_with_context(
                12345,
                0,
                18_000,
                player,
                [0, 11, 6, 16],
                r,
                flat_mycelium,
                |_| 0,
                |_, _| biome,
            );
            assert!(
                hostiles.is_empty(),
                "Mushroom Island ({biome}) must NEVER spawn hostiles, got {hostiles:?}"
            );
        }

        // 2. ZERO squids in water (`spawnableWaterCreatureList.clear()`).
        for r in 0..40u64 {
            let squids = pick_natural_spawns_with_context(
                12345,
                0,
                6_000,
                [0.0, 55.0, 0.0],
                [71, 11, 0, 16],
                r,
                ocean_water,
                |_| 15,
                |_, _| biome,
            );
            assert!(
                squids.is_empty(),
                "Mushroom Island ({biome}) must NEVER spawn Squids, got {squids:?}"
            );
        }

        // 3. ONLY Mooshrooms (96) on Mycelium (110) with light >= 9; NONE on Grass (2).
        let mut saw_mooshroom = false;
        for r in 0..20u64 {
            let passives = pick_natural_spawns_with_context(
                12345,
                0,
                6_000,
                player,
                [71, 0, 6, 16],
                r,
                flat_mycelium,
                |_| 15,
                |_, _| biome,
            );
            for c in passives {
                assert_eq!(c.mob_type, 96, "only Mooshrooms may spawn on Mushroom Island");
                saw_mooshroom = true;
            }
            let on_grass = pick_natural_spawns_with_context(
                12345,
                0,
                6_000,
                player,
                [71, 0, 6, 16],
                r,
                flat_grass,
                |_| 15,
                |_, _| biome,
            );
            assert!(on_grass.is_empty(), "Mooshrooms must require Mycelium (110), not Grass");
        }
        assert!(saw_mooshroom, "expected Mooshrooms on Mushroom Island ({biome}) Mycelium");

        // 4. Underground Bats (65) STILL spawn (`BiomeGenMushroomIsland` does NOT clear cave list).
        let cave_air = |p: BlockPos| if p.y <= 5 { state(1, 0) } else { 0 };
        let mut saw_bat = false;
        for r in 0..20u64 {
            let amb = pick_natural_spawns_with_context(
                12345,
                0,
                18_000,
                [0.0, 35.0, 0.0],
                [71, 11, 6, 0],
                r,
                cave_air,
                |_| 0,
                |_, _| biome,
            );
            if amb.iter().any(|c| c.mob_type == 65) {
                saw_bat = true;
                break;
            }
        }
        assert!(saw_bat, "Mushroom Island ({biome}) caves must still allow ambient Bats (65)");
    }
}

#[test]
fn biome_specific_swamp_slime_wolves_ocelots_and_guardians() {
    let seed = 2026_189i64;
    let player = [0.0, 64.0, 0.0];

    // 1. Swamp (6 & 134): Slimes spawn at y=60 on full moon (factor 1.0), NEVER on new moon (0.0).
    let flat_swamp = |p: BlockPos| if p.y <= 59 { state(1, 0) } else { 0 };
    for swamp_biome in [wg_biomes::SWAMPLAND, 134u8] {
        let mut saw_full_moon_slime = false;
        for r in 0..120u64 {
            let players = [player];
            let ctx_full = NaturalSpawnContext {
                world_seed: Some(seed),
                dimension: 0,
                world_time: 18_000,
                player_pos: player,
                all_players: &players,
                world_spawn: None,
                existing_counts: [0, 11, 6, 16],
                eligible_chunks: SPAWN_MOB_COUNT_DIV,
                moon_phase_factor: 1.0,
                spawn_animals: false,
                rng_seed: r,
            };
            let cands = pick_natural_spawns_full(&ctx_full, flat_swamp, |_| 0, |_, _| swamp_biome);
            if cands.iter().any(|c| c.mob_type == 55) {
                saw_full_moon_slime = true;
            }

            let ctx_new = NaturalSpawnContext {
                moon_phase_factor: 0.0,
                ..ctx_full
            };
            let new_cands = pick_natural_spawns_full(&ctx_new, flat_swamp, |_| 0, |_, _| swamp_biome);
            assert!(
                new_cands.iter().all(|c| c.mob_type != 55),
                "Swamp ({swamp_biome}) at y=60 must NEVER spawn Slimes on new moon (factor 0.0)"
            );
        }
        assert!(
            saw_full_moon_slime,
            "expected Swamp ({swamp_biome}) Slimes on full moon at y=60"
        );
    }

    // 2. Wolves (95) in Forest (4) and Taiga (5, 32, 160), NEVER in Plains (1) or Desert (2).
    let flat_grass = |p: BlockPos| if p.y == 63 { state(2, 0) } else if p.y < 63 { state(3, 0) } else { 0 };
    for wolf_biome in [wg_biomes::FOREST, wg_biomes::TAIGA, wg_biomes::MEGA_TAIGA, 160u8] {
        let mut saw_wolf = false;
        for r in 0..120u64 {
            let cands = pick_natural_spawns_with_context(
                seed,
                0,
                6_000,
                player,
                [71, 0, 6, 16],
                r,
                flat_grass,
                |_| 15,
                |_, _| wolf_biome,
            );
            if cands.iter().any(|c| c.mob_type == 95) {
                saw_wolf = true;
                break;
            }
        }
        assert!(saw_wolf, "expected Wolves (95) in biome {wolf_biome}");
    }
    assert!(biome_passive_spawns(wg_biomes::DESERT).is_empty());
    assert!(biome_passive_spawns(wg_biomes::PLAINS).iter().all(|&(id, _)| id != 95));

    // 3. Ocelots (98) in Jungle (21) on Grass (2) and Leaves (18) at y >= 63, even at light = 15.
    let flat_jungle_leaves = |p: BlockPos| {
        if p.y == 69 { state(18, 3) } else if p.y < 69 { state(1, 0) } else { 0 }
    };
    let mut saw_ocelot_leaves = false;
    for r in 0..400u64 {
        let cands = pick_natural_spawns_with_context(
            seed,
            0,
            6_000,
            [0.0, 70.0, 0.0],
            [0, 11, 6, 16],
            r,
            flat_jungle_leaves,
            |_| 15,
            |_, _| wg_biomes::JUNGLE,
        );
        for c in cands {
            assert_eq!(c.mob_type, 98, "only Ocelots may spawn on bright Jungle leaves");
            assert!(c.y >= 63.0);
            saw_ocelot_leaves = true;
        }
        if saw_ocelot_leaves {
            break;
        }
    }
    assert!(saw_ocelot_leaves, "expected Ocelot (98) spawns on Jungle leaves at y >= 63");

    // 4. Guardians (68) in Deep Ocean (24) inside a deterministic Ocean Monument bounding box.
    let mut all_deep = |_, _| wg_biomes::DEEP_OCEAN;
    let monument_origin = (0..32)
        .find_map(|cz| {
            (0..32).find_map(|cx| ocean_monument_origin_for_seed(seed, cx, cz, &mut all_deep))
        })
        .expect("should find a deterministic Ocean Monument in all-Deep-Ocean world");
    let [ox, oy, oz] = monument_origin;
    assert!(is_in_ocean_monument(seed, BlockPos::new(ox, oy + 10, oz), &mut all_deep));
    assert!(!is_in_ocean_monument(seed, BlockPos::new(ox, 62, oz), &mut all_deep));

    let deep_ocean_water = |p: BlockPos| {
        if p.y <= 35 { state(1, 0) } else if p.y <= 62 { state(9, 0) } else { 0 }
    };
    // Stand 40 blocks outside monument center so monument lies squarely in the 24..=128 ring.
    let near_monument_player = [ox as f64 - 40.0, 50.0, oz as f64];
    let mut saw_guardian = false;
    for r in 0..120u64 {
        let cands = pick_natural_spawns_with_context(
            seed,
            0,
            6_000,
            near_monument_player,
            [0, 11, 6, 16],
            r,
            deep_ocean_water,
            |_| 15,
            |_, _| wg_biomes::DEEP_OCEAN,
        );
        for c in cands {
            assert_eq!(c.mob_type, 68, "Ocean Monument water must spawn Guardians (68)");
            assert!((39.0..=61.0).contains(&c.y));
            saw_guardian = true;
        }
        if saw_guardian {
            break;
        }
    }
    assert!(saw_guardian, "expected Guardian (68) spawns inside Deep Ocean Monument");
}

#[test]
fn full_context_exclusion_scaled_caps_and_spawn_animals_gate() {
    // 1. Cap scaling: `cap * eligible_chunks / 289` (`SpawnerAnimals.java:58`).
    assert_eq!(scaled_mob_cap(MobCategory::Hostile, 0), 0);
    assert_eq!(scaled_mob_cap(MobCategory::Hostile, 289), 70);
    assert_eq!(scaled_mob_cap(MobCategory::Hostile, 578), 140);
    assert_eq!(scaled_mob_cap(MobCategory::Passive, 289), 10);
    assert_eq!(scaled_mob_cap(MobCategory::Passive, 578), 20);
    assert_eq!(scaled_mob_cap(MobCategory::Water, 289), 5);
    assert_eq!(scaled_mob_cap(MobCategory::Ambient, 289), 15);
    assert_eq!(scaled_mob_cap(MobCategory::Hostile, 144), 70 * 144 / 289);

    let flat_stone = |p: BlockPos| if p.y <= 63 { state(1, 0) } else { 0 };
    let flat_grass = |p: BlockPos| if p.y == 63 { state(2, 0) } else if p.y < 63 { state(3, 0) } else { 0 };

    // 2. With 2 players' chunks (578), existing=70 hostiles is STILL below cap 140 so spawning proceeds;
    //    with 144 chunks (cap 34), existing=34 yields 0 spawns.
    let p1 = [0.0, 64.0, 0.0];
    let p2 = [50.0, 64.0, 0.0];
    let players = [p1, p2];
    let world_spawn = Some([0.0, 64.0, 50.0]);

    let ctx_2p = NaturalSpawnContext {
        world_seed: Some(77),
        dimension: 0,
        world_time: 18_000,
        player_pos: p1,
        all_players: &players,
        world_spawn,
        existing_counts: [70, 20, 10, 30],
        eligible_chunks: 578,
        moon_phase_factor: 0.5,
        spawn_animals: false,
        rng_seed: 123,
    };
    let cands_2p = pick_natural_spawns_full(&ctx_2p, flat_stone, |_| 0, |_, _| wg_biomes::PLAINS);
    assert!(
        !cands_2p.is_empty(),
        "578 eligible chunks raises Hostile cap to 140, so existing=70 must still spawn"
    );

    // 3. Every candidate must be >= 24 blocks from ALL players AND >= 24 blocks from world_spawn!
    for r in 0..80u64 {
        let ctx = NaturalSpawnContext { rng_seed: r, ..ctx_2p };
        for c in pick_natural_spawns_full(&ctx, flat_stone, |_| 0, |_, _| wg_biomes::PLAINS) {
            for p in &players {
                let dist_sq = (c.x - p[0]).powi(2) + (c.y - p[1]).powi(2) + (c.z - p[2]).powi(2);
                assert!(
                    dist_sq >= 576.0,
                    "candidate ({}, {}, {}) violated 24-block exclusion from player {:?} (dist_sq={dist_sq})",
                    c.x, c.y, c.z, p
                );
            }
            let ws = world_spawn.unwrap();
            let ws_dist_sq = (c.x - ws[0]).powi(2) + (c.y - ws[1]).powi(2) + (c.z - ws[2]).powi(2);
            assert!(
                ws_dist_sq >= 576.0,
                "candidate ({}, {}, {}) violated 24-block exclusion from world_spawn (dist_sq={ws_dist_sq})",
                c.x, c.y, c.z
            );
        }
    }

    // 4. Lower eligible_chunks (144 -> hostile cap = 34): existing=35 (> 34) yields 0 spawns.
    let ctx_small = NaturalSpawnContext {
        existing_counts: [35, 11, 6, 16],
        eligible_chunks: 144,
        ..ctx_2p
    };
    assert!(
        pick_natural_spawns_full(&ctx_small, flat_stone, |_| 0, |_, _| wg_biomes::PLAINS).is_empty()
    );

    // 5. `spawn_animals = false` skips passive spawns completely; `true` spawns them.
    let ctx_no_animals = NaturalSpawnContext {
        world_seed: Some(77),
        dimension: 0,
        world_time: 6_000,
        player_pos: p1,
        all_players: &[p1],
        world_spawn: None,
        existing_counts: [71, 0, 6, 16],
        eligible_chunks: SPAWN_MOB_COUNT_DIV,
        moon_phase_factor: 1.0,
        spawn_animals: false,
        rng_seed: 9,
    };
    assert!(
        pick_natural_spawns_full(&ctx_no_animals, flat_grass, |_| 15, |_, _| wg_biomes::PLAINS)
            .is_empty(),
        "spawn_animals=false must skip passive mob spawning"
    );
    let ctx_with_animals = NaturalSpawnContext {
        spawn_animals: true,
        ..ctx_no_animals
    };
    assert!(
        !pick_natural_spawns_full(&ctx_with_animals, flat_grass, |_| 15, |_, _| wg_biomes::PLAINS)
            .is_empty(),
        "spawn_animals=true must allow passive mob spawning"
    );
}

#[test]
fn wave9b_witch_hut_exclusive_ghast_clearance_and_deep_caves() {
    let seed = 2026_189i64;
    // 1. Witch Hut (`SwampHut`) bounding box exclusively spawns Witches (66, pack size 1).
    let mut all_swamp = |_, _| wg_biomes::SWAMPLAND;
    let [wx, wz] = (0..32)
        .find_map(|cz| (0..32).find_map(|cx| witch_hut_xz_for_seed(seed, cx, cz, &mut all_swamp)))
        .expect("should find a deterministic Witch Hut in Swampland");
    assert!(is_in_witch_hut(seed, BlockPos::new(wx + 3, 66, wz + 4), &mut all_swamp));
    assert!(!is_in_witch_hut(seed, BlockPos::new(wx + 3, 20, wz + 4), &mut all_swamp));

    // Only place a valid spawn floor INSIDE the Witch Hut bounding box (`y = 66`), stone walls elsewhere!
    let hut_only_floor = |p: BlockPos| {
        if (wx..=wx + 6).contains(&p.x) && (wz..=wz + 8).contains(&p.z) {
            if p.y <= 65 { state(5, 1) } else { 0 }
        } else {
            state(1, 0)
        }
    };
    let near_hut_player = [wx as f64 - 30.0, 66.0, wz as f64];
    let mut witch_count = 0usize;
    for r in 0..400u64 {
        let cands = pick_natural_spawns_with_context(
            seed,
            0,
            18_000,
            near_hut_player,
            [0, 11, 6, 16],
            r,
            hut_only_floor,
            |_| 0,
            |_, _| wg_biomes::SWAMPLAND,
        );
        for c in cands {
            assert_eq!(c.mob_type, 66, "Witch Hut bounding box must spawn ONLY Witches (66), got {}", c.mob_type);
            witch_count += 1;
        }
    }
    assert!(witch_count > 0, "expected exclusive Witch spawns inside Witch Hut bbox");

    // 2. Ghasts (56) NEVER spawn in a 3-tall Nether tunnel (`y=64..=66` air, ceiling at `y=67`).
    let low_nether_tunnel = |p: BlockPos| {
        if p.y <= 63 || p.y >= 67 { state(87, 0) } else { 0 }
    };
    for r in 0..400u64 {
        let cands = pick_natural_spawns(
            -1,
            12_000,
            [0.0, 64.0, 0.0],
            [0, 11, 6, 16],
            r,
            low_nether_tunnel,
            |_| 0,
        );
        assert!(
            cands.iter().all(|c| c.mob_type != 56),
            "Ghasts must NOT spawn in 3-tall tunnels"
        );
    }

    // 3. Deep cave at Y=11 under a surface player at Y=70 (`dy = 59 > 48`) STILL spawns hostiles!
    let deep_cave_only = |p: BlockPos| {
        if p.y <= 10 || p.y >= 15 { state(1, 0) } else { 0 }
    };
    let mut saw_deep_cave_mob = false;
    for r in 0..80u64 {
        let cands = pick_natural_spawns(
            0,
            18_000,
            [0.0, 70.0, 0.0],
            [0, 11, 6, 16],
            r,
            deep_cave_only,
            |_| 0,
        );
        for c in cands {
            assert_eq!(c.y, 11.0, "deep cave spawn should land at Y=11");
            saw_deep_cave_mob = true;
        }
    }
    assert!(saw_deep_cave_mob, "deep cave at Y=11 under Y=70 player must spawn hostiles");

    // 4. Ocean Monument Guardians spawn ~20x faster under a prismarine roof than under open sky.
    let mut all_deep = |_, _| wg_biomes::DEEP_OCEAN;
    let [ox, _oy, oz] = (0..32)
        .find_map(|cz| (0..32).find_map(|cx| ocean_monument_origin_for_seed(seed, cx, cz, &mut all_deep)))
        .expect("monument");
    let open_water = |p: BlockPos| {
        if p.y <= 35 { state(1, 0) } else if p.y <= 62 { state(9, 0) } else { 0 }
    };
    let roofed_water = |p: BlockPos| {
        if p.y <= 35 || p.y == 63 { state(168, 0) } else if p.y <= 62 { state(9, 0) } else { 0 }
    };
    let p_mon = [ox as f64 - 40.0, 50.0, oz as f64];
    let mut open_hits = 0usize;
    let mut roofed_hits = 0usize;
    for r in 0..80u64 {
        open_hits += pick_natural_spawns_with_context(
            seed, 0, 6_000, p_mon, [0, 11, 6, 16], r, open_water, |_| 15, |_, _| wg_biomes::DEEP_OCEAN,
        ).len();
        roofed_hits += pick_natural_spawns_with_context(
            seed, 0, 6_000, p_mon, [0, 11, 6, 16], r, roofed_water, |_| 15, |_, _| wg_biomes::DEEP_OCEAN,
        ).len();
    }
    assert!(
        roofed_hits > open_hits * 3,
        "roofed monument water ({roofed_hits}) must spawn Guardians much faster than open-sky water ({open_hits})"
    );
}

// ------------------------------------------------------------------------
// 2. VillageCollection & VillageSiege
// ------------------------------------------------------------------------

#[test]
fn valid_village_door_checks_wooden_doors_and_sky_asymmetry() {
    let door_pos = BlockPos::new(10, 64, 20);

    // Oak door lower half meta=0 -> facing = getHorizontal(0).rotateYCCW() = EAST (+1, 0).
    // Roof covers +X side (1..=3 blocks blocked from sky), -X side sees sky completely.
    let get_oak = |p: BlockPos| {
        if p == door_pos { state(64, 0) } else { 0 }
    };
    let sky_roofed_east = |p: BlockPos| !(p.x > door_pos.x && p.x <= door_pos.x + 3);

    let vd = is_valid_village_door(door_pos, get_oak, sky_roofed_east)
        .expect("roofed wooden door must be valid");
    assert_eq!(vd.pos, door_pos);
    assert_eq!(vd.inside_dir, [1, 0]);

    // All 6 wooden door IDs are accepted; iron door (71) is rejected.
    for wood_id in [64u16, 193, 194, 195, 196, 197] {
        let res = is_valid_village_door(
            door_pos,
            |p| if p == door_pos { state(wood_id, 0) } else { 0 },
            sky_roofed_east,
        );
        assert!(res.is_some(), "wooden door id {wood_id} should be valid");
    }
    assert!(
        is_valid_village_door(
            door_pos,
            |p| if p == door_pos { state(71, 0) } else { 0 },
            sky_roofed_east
        )
        .is_none()
    );

    // Equal sky visibility on both sides -> NOT a valid house door.
    assert!(is_valid_village_door(door_pos, get_oak, |_| true).is_none());
    assert!(is_valid_village_door(door_pos, get_oak, |_| false).is_none());

    // Upper half delegates facing lookup to lower half at y - 1.
    let upper_pos = BlockPos::new(10, 65, 20);
    let get_two_half_door = |p: BlockPos| {
        if p == upper_pos {
            state(193, 8) // upper half
        } else if p == door_pos {
            state(193, 1) // lower half: facing = SOUTH (0, +1)
        } else {
            0
        }
    };
    // Roof on -Z side (inside_dir should be [0, -1]).
    let sky_roofed_north = |p: BlockPos| p.z >= upper_pos.z;
    let vd_upper = is_valid_village_door(upper_pos, get_two_half_door, sky_roofed_north)
        .expect("upper door half should resolve lower facing");
    assert_eq!(vd_upper.inside_dir, [0, -1]);
}

#[test]
fn village_breeding_iron_golem_and_siege_rules() {
    let make_village = |door_count: usize, villagers: usize, golems: usize| {
        let doors = (0..door_count)
            .map(|i| VillageDoor {
                pos: BlockPos::new(i as i32 * 2, 64, 0),
                inside_dir: [0, 1],
            })
            .collect();
        let mut v = VillageState {
            center: BlockPos::new(0, 64, 0),
            radius: 32,
            doors,
            villager_count: villagers,
            iron_golem_count: golems,
        };
        v.recompute_center_and_radius();
        v
    };

    // 10 doors -> cap = floor(10 * 0.35) = 3 villagers.
    assert!(make_village(10, 2, 0).can_breed_villager());
    assert!(!make_village(10, 3, 0).can_breed_villager());

    // Iron golem requires >= 10 villagers, >= 21 doors, golems < villagers / 10.
    assert!(!make_village(20, 10, 0).can_spawn_iron_golem());
    assert!(!make_village(21, 9, 0).can_spawn_iron_golem());
    assert!(make_village(21, 10, 0).can_spawn_iron_golem());
    assert!(!make_village(21, 10, 1).can_spawn_iron_golem());
    assert!(make_village(21, 20, 1).can_spawn_iron_golem());
    assert!(!make_village(21, 20, 2).can_spawn_iron_golem());

    // Village siege: midnight 18000..=18200, doors >= 10, villagers >= 20, ~10% chance.
    let small = make_village(9, 25, 0);
    let underpop = make_village(15, 19, 0);
    let eligible = make_village(12, 20, 0);

    for seed in 0..100u64 {
        assert!(!should_trigger_village_siege(18_000, &small, seed));
        assert!(!should_trigger_village_siege(18_000, &underpop, seed));
        assert!(!should_trigger_village_siege(6_000, &eligible, seed));
        assert!(!should_trigger_village_siege(17_999, &eligible, seed));
        assert!(!should_trigger_village_siege(18_201, &eligible, seed));
    }

    let hits = (0..1000u64)
        .filter(|&seed| should_trigger_village_siege(18_100, &eligible, seed))
        .count();
    assert!(
        (60..=140).contains(&hits),
        "expected ~10% siege rate over 1000 seeds, got {hits}"
    );
}

// ------------------------------------------------------------------------
// 3. Remaining Rare 1.8.9 Block & Entity Mechanics
// ------------------------------------------------------------------------

#[test]
fn dragon_egg_teleport_bounds_and_blocked_case() {
    let origin = BlockPos::new(100, 64, -50);
    let target = compute_dragon_egg_teleport(origin, 12345, |p| {
        if p == origin { state(122, 0) } else { 0 }
    })
    .expect("should find air nearby");

    assert!((origin.x - 15..=origin.x + 15).contains(&target.x));
    assert!((origin.y - 7..=origin.y + 7).contains(&target.y));
    assert!((origin.z - 15..=origin.z + 15).contains(&target.z));
    assert!((1..255).contains(&target.y));
    assert_ne!(target, origin);

    // Completely encased in solid stone -> None after 1000 attempts.
    assert!(compute_dragon_egg_teleport(origin, 12345, |_| state(1, 0)).is_none());

    // Near bottom of world (y=1): never teleports to y <= 0.
    let low = BlockPos::new(0, 1, 0);
    for seed in 0..50u64 {
        if let Some(p) = compute_dragon_egg_teleport(low, seed, |p| {
            if p == low { state(122, 0) } else { 0 }
        }) {
            assert!((1..255).contains(&p.y));
        }
    }
}

#[test]
fn fire_encouragement_and_flammability_matches_vanilla_table() {
    assert_eq!(fire_encouragement_and_flammability(5), (5, 20)); // Planks
    assert_eq!(fire_encouragement_and_flammability(17), (5, 5)); // Log
    assert_eq!(fire_encouragement_and_flammability(162), (5, 5)); // Log2
    assert_eq!(fire_encouragement_and_flammability(18), (30, 60)); // Leaves
    assert_eq!(fire_encouragement_and_flammability(161), (30, 60)); // Leaves2
    assert_eq!(fire_encouragement_and_flammability(35), (30, 60)); // Wool
    assert_eq!(fire_encouragement_and_flammability(47), (30, 20)); // Bookshelf
    assert_eq!(fire_encouragement_and_flammability(46), (15, 100)); // TNT
    assert_eq!(fire_encouragement_and_flammability(85), (5, 20)); // Oak fence
    for fence_id in 188..=192 {
        assert_eq!(fire_encouragement_and_flammability(fence_id), (5, 20));
    }
    assert_eq!(fire_encouragement_and_flammability(170), (60, 20)); // Hay
    assert_eq!(fire_encouragement_and_flammability(173), (5, 5)); // Coal block
    assert_eq!(fire_encouragement_and_flammability(31), (60, 100)); // TallGrass
    assert_eq!(fire_encouragement_and_flammability(37), (60, 100)); // Yellow flower
    assert_eq!(fire_encouragement_and_flammability(38), (60, 100)); // Red flower
    assert_eq!(fire_encouragement_and_flammability(175), (60, 100)); // Double plant
    assert_eq!(fire_encouragement_and_flammability(106), (15, 100)); // Vines
    assert_eq!(fire_encouragement_and_flammability(171), (60, 20)); // Carpet
    assert_eq!(fire_encouragement_and_flammability(1), (0, 0)); // Stone
    assert_eq!(fire_encouragement_and_flammability(49), (0, 0)); // Obsidian
}

#[test]
fn farmland_hydration_exact_radius() {
    let farm = BlockPos::new(10, 64, 10);

    // Corner at dx=4, dz=-4, dy=1 with flowing water (8) hydrates farmland.
    assert!(is_farmland_hydrated(farm, |p| {
        if p == BlockPos::new(14, 65, 6) { state(8, 0) } else { 0 }
    }));

    // Still water (9) at dy=0 hydrates.
    assert!(is_farmland_hydrated(farm, |p| {
        if p == BlockPos::new(6, 64, 14) { state(9, 0) } else { 0 }
    }));

    // Distance 5 on X or dy=-1 or dy=2 does NOT hydrate.
    assert!(!is_farmland_hydrated(farm, |p| {
        if p == BlockPos::new(15, 64, 10)
            || p == BlockPos::new(10, 63, 10)
            || p == BlockPos::new(10, 66, 10)
        {
            state(9, 0)
        } else {
            0
        }
    }));
}

#[test]
fn weighted_pressure_plate_power_gold_and_iron() {
    // Gold (147)
    assert_eq!(weighted_pressure_plate_power(147, 0), 0);
    assert_eq!(weighted_pressure_plate_power(147, 1), 1);
    assert_eq!(weighted_pressure_plate_power(147, 15), 15);
    assert_eq!(weighted_pressure_plate_power(147, 99), 15);

    // Iron (148)
    assert_eq!(weighted_pressure_plate_power(148, 0), 0);
    assert_eq!(weighted_pressure_plate_power(148, 1), 1);
    assert_eq!(weighted_pressure_plate_power(148, 10), 1);
    assert_eq!(weighted_pressure_plate_power(148, 11), 2);
    assert_eq!(weighted_pressure_plate_power(148, 140), 14);
    assert_eq!(weighted_pressure_plate_power(148, 141), 15);
    assert_eq!(weighted_pressure_plate_power(148, 500), 15);

    // Non-weighted block
    assert_eq!(weighted_pressure_plate_power(70, 5), 0);
}

#[test]
fn tripwire_circuit_detection_valid_broken_and_max_length() {
    let hook = BlockPos::new(0, 64, 0);

    // Hook facing East (meta = 3) with 5 tripwires and opposing hook facing West (meta = 1).
    let mut world = HashMap::new();
    for x in 1..=5 {
        world.insert(BlockPos::new(x, 64, 0), state(132, 0));
    }
    world.insert(BlockPos::new(0, 63, 0), state(1, 0)); // solid ground beneath hook => !SUSPENDED
    world.insert(BlockPos::new(6, 64, 0), state(131, 1));

    let circuit =
        detect_tripwire_circuit(hook, 3, |p| world.get(&p).copied().unwrap_or(0))
            .expect("valid 5-wire circuit");
    assert_eq!(circuit.len(), 5);
    assert_eq!(circuit[0], BlockPos::new(1, 64, 0));
    assert_eq!(circuit[4], BlockPos::new(5, 64, 0));

    // Mismatched SUSPENDED bit (suspended wire on grounded hook) -> None (BlockTripWireHook.java:136).
    world.insert(BlockPos::new(3, 64, 0), state(132, 2));
    assert!(detect_tripwire_circuit(hook, 3, |p| world.get(&p).copied().unwrap_or(0)).is_none());
    world.insert(BlockPos::new(3, 64, 0), state(132, 0));

    // Wrong opposite hook facing -> None.
    world.insert(BlockPos::new(6, 64, 0), state(131, 3));
    assert!(detect_tripwire_circuit(hook, 3, |p| world.get(&p).copied().unwrap_or(0)).is_none());

    // Gap in tripwire -> None.
    world.insert(BlockPos::new(6, 64, 0), state(131, 1));
    world.remove(&BlockPos::new(3, 64, 0));
    assert!(detect_tripwire_circuit(hook, 3, |p| world.get(&p).copied().unwrap_or(0)).is_none());

    // Adjacent opposite hooks with 0 tripwires -> None.
    assert!(
        detect_tripwire_circuit(hook, 3, |p| {
            if p == BlockPos::new(1, 64, 0) { state(131, 1) } else { 0 }
        })
        .is_none()
    );

    // Max length 40 suspended tripwires (meta 2, air below hook) succeeds; 41 tripwires fails.
    let max40 = detect_tripwire_circuit(hook, 0, |p| {
        if p.x == 0 && p.y == 64 && (1..=40).contains(&p.z) {
            state(132, 2)
        } else if p == BlockPos::new(0, 64, 41) {
            state(131, 2) // opposite of South(0) is North(2)
        } else {
            0
        }
    });
    assert_eq!(max40.map(|v| v.len()), Some(40));

    let over41 = detect_tripwire_circuit(hook, 0, |p| {
        if p.x == 0 && p.y == 64 && (1..=41).contains(&p.z) {
            state(132, 2)
        } else if p == BlockPos::new(0, 64, 42) {
            state(131, 2)
        } else {
            0
        }
    });
    assert!(over41.is_none());
}

#[test]
fn beacon_beam_segments_blending_bedrock_and_occlusion() {
    let beacon = BlockPos::new(0, 64, 0);

    // Clear sky + bedrock at y=120 (bedrock does NOT block beacon beam!).
    let clear = compute_beacon_beam_segments(beacon, |p| {
        if p == BlockPos::new(0, 120, 0) { state(7, 0) } else { 0 }
    });
    assert_eq!(clear.len(), 1);
    assert_eq!(clear[0].start_y, 64);
    assert_eq!(clear[0].height, 256 - 64);
    assert_eq!(clear[0].color, [1.0, 1.0, 1.0]);

    // Red stained glass (95:14) at y=70, then Blue stained glass pane (160:11) at y=80.
    let colored = compute_beacon_beam_segments(beacon, |p| {
        if p == BlockPos::new(0, 70, 0) {
            state(95, 14) // Red [0.6, 0.2, 0.2]
        } else if p == BlockPos::new(0, 80, 0) {
            state(160, 11) // Blue [0.2, 0.3, 0.7]
        } else {
            0
        }
    });
    assert_eq!(colored.len(), 3);
    // White from 64..70 (height 6)
    assert_eq!(colored[0].start_y, 64);
    assert_eq!(colored[0].height, 6);
    assert_eq!(colored[0].color, [1.0, 1.0, 1.0]);
    // First glass replaces white directly: Red [0.6, 0.2, 0.2] from 70..80 (height 10)
    assert_eq!(colored[1].start_y, 70);
    assert_eq!(colored[1].height, 10);
    assert_eq!(colored[1].color, [0.6, 0.2, 0.2]);
    // Second glass averages (Red + Blue) * 0.5 = [0.4, 0.25, 0.45] from 80..256
    assert_eq!(colored[2].start_y, 80);
    assert_eq!(colored[2].height, 256 - 80);
    assert!((colored[2].color[0] - 0.4).abs() < 1e-6);
    assert!((colored[2].color[1] - 0.25).abs() < 1e-6);
    assert!((colored[2].color[2] - 0.45).abs() < 1e-6);

    // Opaque stone blocks beam completely.
    let blocked = compute_beacon_beam_segments(beacon, |p| {
        if p == BlockPos::new(0, 90, 0) { state(1, 0) } else { 0 }
    });
    assert!(blocked.is_empty());
}

#[test]
fn anvil_fall_damage_and_damage_meta_progression() {
    assert_eq!(anvil_fall_damage(0.0), 0.0);
    assert_eq!(anvil_fall_damage(1.0), 0.0);
    assert_eq!(anvil_fall_damage(1.1), 2.0);
    assert_eq!(anvil_fall_damage(5.0), 8.0);
    assert_eq!(anvil_fall_damage(21.0), 40.0);
    assert_eq!(anvil_fall_damage(50.0), 40.0);

    // Preserves facing (0..=3) while advancing damage 0 -> 1 -> 2 -> None.
    for facing in 0..4u8 {
        let m0 = facing;
        let m1 = next_anvil_damage_meta(m0).expect("0 -> 1");
        assert_eq!(m1, facing | (1 << 2));
        let m2 = next_anvil_damage_meta(m1).expect("1 -> 2");
        assert_eq!(m2, facing | (2 << 2));
        assert_eq!(next_anvil_damage_meta(m2), None);
    }
}

#[test]
fn flower_pot_maps_all_21_vanilla_plants() {
    let expected = [
        ((38, 0), 1u8),  // Poppy
        ((37, 0), 2),    // Dandelion
        ((6, 0), 3),     // Oak Sapling
        ((6, 1), 4),     // Spruce Sapling
        ((6, 2), 5),     // Birch Sapling
        ((6, 3), 6),     // Jungle Sapling
        ((40, 0), 7),    // Red Mushroom
        ((39, 0), 8),    // Brown Mushroom
        ((81, 0), 9),    // Cactus
        ((32, 0), 10),   // Dead Bush
        ((31, 2), 11),   // Fern
        ((6, 4), 12),    // Acacia Sapling
        ((6, 5), 13),    // Dark Oak Sapling
        ((38, 1), 14),   // Blue Orchid
        ((38, 2), 15),   // Allium
        ((38, 3), 16),   // Azure Bluet
        ((38, 4), 17),   // Red Tulip
        ((38, 5), 18),   // Orange Tulip
        ((38, 6), 19),   // White Tulip
        ((38, 7), 20),   // Pink Tulip
        ((38, 8), 21),   // Oxeye Daisy
    ];
    for ((item_id, damage), meta) in expected {
        assert_eq!(
            flower_pot_meta_for_item(item_id, damage),
            Some(meta),
            "item {item_id}:{damage}"
        );
    }

    // Invalid plants/items return None.
    assert_eq!(flower_pot_meta_for_item(1, 0), None);
    assert_eq!(flower_pot_meta_for_item(31, 1), None); // Tall grass (not fern)
    assert_eq!(flower_pot_meta_for_item(38, 9), None);
    assert_eq!(flower_pot_meta_for_item(6, 6), None);
}

#[test]
fn cake_bites_repeater_locking_and_name_tag_easter_eggs() {
    // Cake bites 0..=5 -> +1, >= 6 -> None.
    for b in 0..=5u8 {
        assert_eq!(cake_eat_next_meta(b), Some(b + 1));
    }
    assert_eq!(cake_eat_next_meta(6), None);
    assert_eq!(cake_eat_next_meta(7), None);

    // Repeater at (0, 64, 0) facing North (meta & 3 == 2, delay 2 -> meta = 6).
    // Perpendicular sides are East (+1, 0) [side=3] and West (-1, 0) [side=1].
    let pos = BlockPos::new(0, 64, 0);
    // Powered repeater at (+1, 64, 0) with facing East (meta & 3 == 3 -> outputs West into pos) locks it!
    assert!(is_repeater_locked(pos, 6, |p| {
        if p == BlockPos::new(1, 64, 0) { state(94, 3) } else { 0 }
    }));
    // Powered repeater at (-1, 64, 0) with facing West (meta & 3 == 1 -> outputs East into pos) locks it!
    assert!(is_repeater_locked(pos, 6, |p| {
        if p == BlockPos::new(-1, 64, 0) { state(94, 1) } else { 0 }
    }));
    // Unpowered repeater (93) does NOT lock.
    assert!(!is_repeater_locked(pos, 6, |p| {
        if p == BlockPos::new(1, 64, 0) { state(93, 3) } else { 0 }
    }));
    // Powered repeater pointing AWAY (facing West at +1, 64, 0 -> outputs East away from pos) does NOT lock.
    assert!(!is_repeater_locked(pos, 6, |p| {
        if p == BlockPos::new(1, 64, 0) { state(94, 1) } else { 0 }
    }));
    // Powered repeater at front/back (0, 64, -1) does NOT lock.
    assert!(!is_repeater_locked(pos, 6, |p| {
        if p == BlockPos::new(0, 64, -1) { state(94, 2) } else { 0 }
    }));

    // Name tag Easter eggs
    assert!(is_name_tag_upside_down("Dinnerbone"));
    assert!(is_name_tag_upside_down("Grumm"));
    assert!(!is_name_tag_upside_down("dinnerbone"));
    assert!(!is_name_tag_upside_down("Notch"));

    assert!(is_name_tag_rainbow_sheep("jeb_"));
    assert!(!is_name_tag_rainbow_sheep("jeb"));
    assert!(!is_name_tag_rainbow_sheep("Jeb_"));
}
