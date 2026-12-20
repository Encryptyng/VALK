use super::*;
use std::io::{BufReader, Read};

#[test]
fn reeds_replacing_low_leaves_mark_adjacent_foliage_for_decay() {
    // Recorded with PopulationOracle.java. WorldGenReed can overwrite
    // leaves above its air cell, triggering BlockLeaves.breakBlock.
    for (seed, px, pz, reed, leaf, expected) in [
        (0, -194, -245, [-3091, 66, -3905], [-3090, 66, -3906], 296),
        (189, -243, 223, [-3879, 65, 3583], [-3878, 65, 3583], 297),
        (189, -194, -259, [-3092, 65, -4131], [-3093, 65, -4132], 296),
        (189, -254, -233, [-4053, 64, -3712], [-4054, 64, -3713], 296),
    ] {
        let g = OverworldGenerator::new_with_options(
            seed,
            biomes::OverworldWorldType::Default,
            "",
            false,
        );
        let input =
            std::array::from_fn(|i| g.before_population(px + (i & 1) as i32, pz + (i >> 1) as i32));
        let data = Patch::new(&g, input).populate(Pass::Decorated);
        for ([x, y, z], state) in [(reed, gen_blocks::REEDS), (leaf, expected)] {
            let (cx, cz) = (x >> 4, z >> 4);
            let mut chunk = g.before_population(cx, cz).copy_without_light();
            data.apply(&mut chunk, ((cx - px) + 2 * (cz - pz)) as usize);
            assert_eq!(
                chunk.get_block((x & 15) as usize, y as usize, (z & 15) as usize),
                state,
                "seed={seed} window=({px},{pz}) position=({x},{y},{z})"
            );
        }
    }
}

#[test]
fn roofed_forest_uses_the_java_species_rolls_and_leaf_decay_flags() {
    // CanopyOracle.java flat grass, with the live 1.8.9 chunk callbacks.
    let g = OverworldGenerator::new(0);
    for (seed, next, logs, leaves, decay, brown, red) in [
        (0, -796_109_001_762_322_003, 202, 391, 154, 0, 0),
        (
            8_954_585_201_088_970_005,
            3_413_071_294_578_965_418,
            257,
            454,
            243,
            6,
            0,
        ),
        (
            -936_173_441_027_062_376,
            937_893_546_934_909_972,
            220,
            351,
            209,
            0,
            12,
        ),
    ] {
        let mut patch = Patch::empty(&g);
        for x in 0..32 {
            for z in 0..32 {
                patch.set(x, 63, z, gen_blocks::GRASS);
            }
        }
        let mut rng = WorldGenRng::new(seed);
        patch.roofed_forest(&mut rng);
        assert_eq!(rng.next_long(), next, "seed={seed}");
        let count = |s| patch.edits.values().filter(|&&state| state == s).count();
        assert_eq!(count(gen_blocks::DARK_OAK_LOG), logs, "seed={seed}");
        assert_eq!(count(gen_blocks::DARK_OAK_LEAVES), leaves, "seed={seed}");
        assert_eq!(count(gen_blocks::DARK_OAK_LEAVES | 8), decay, "seed={seed}");
        assert_eq!(
            count(gen_blocks::BROWN_MUSHROOM_BLOCK_STEM),
            brown,
            "seed={seed}"
        );
        assert_eq!(
            count(gen_blocks::RED_MUSHROOM_BLOCK_STEM),
            red,
            "seed={seed}"
        );
    }
}

struct Scene(BufReader<std::fs::File>);
impl Scene {
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        let mut bytes = [0; N];
        self.0.read_exact(&mut bytes).unwrap();
        bytes
    }
    fn long(&mut self) -> i64 {
        i64::from_be_bytes(self.bytes())
    }
    fn int(&mut self) -> i32 {
        i32::from_be_bytes(self.bytes())
    }
    fn column(&mut self) -> [u16; 256] {
        let mut blocks = [0; 256];
        loop {
            let from = u16::from_be_bytes(self.bytes());
            if from == 65535 {
                break;
            }
            let end = u16::from_be_bytes(self.bytes());
            blocks[from as usize..end as usize].fill(u16::from_be_bytes(self.bytes()));
        }
        blocks
    }
}

#[test]
#[ignore = "uses CANOPY_ORACLE from tools/parity/CanopyOracle.java"]
fn roofed_forest_java_replay() {
    replay("CANOPY_ORACLE", true);
}

#[test]
#[ignore = "uses TREE_ORACLE from tools/parity/TreesOracle.java"]
fn decorator_trees_java_replay() {
    replay("TREE_ORACLE", false);
}

fn replay(variable: &str, roofed: bool) {
    let path = std::env::var(variable).unwrap();
    let mut scene = Scene(BufReader::new(std::fs::File::open(path).unwrap()));
    let g = OverworldGenerator::new(0);
    let count = scene.int();
    let (mut cells, mut logs, mut marked, mut caps) = (0u64, 0, 0, 0);
    let (mut attempts, mut vines, mut cocoa, mut failures, mut rng_errors) = (0, 0, 0, 0, 0);
    let mut by_biome = std::collections::BTreeMap::new();
    for _ in 0..count {
        let seed = scene.long();
        let kind = scene.int();
        let biome = if roofed { 29 } else { scene.int() as u8 };
        let mut rng = WorldGenRng::new(seed);
        if roofed {
            attempts += 16;
        } else {
            let counts = (scene.int(), scene.int());
            assert_eq!(counts, super::super::trees::counts(biome), "biome {biome}");
            let mut probe = rng;
            attempts += (counts.0 + i32::from(probe.next_int(10) == 0)).max(0) + counts.1;
        }
        let mut input = Patch::empty(&g).input;
        for z in 0..32 {
            for x in 0..32 {
                let col = &mut Arc::get_mut(&mut input[(x >> 4) + 2 * (z >> 4)])
                    .unwrap()
                    .chunk;
                for (y, state) in scene.column().into_iter().enumerate() {
                    if state != 0 {
                        col.set_block(x & 15, y, z & 15, state);
                    }
                }
            }
        }
        let mut patch = Patch::new(&g, input);
        if roofed {
            patch.roofed_forest(&mut rng);
        } else {
            patch.trees(&mut rng, biome);
        }
        let expected = scene.long();
        let actual = rng.next_long();
        let mut output: [ChunkColumn; 4] =
            std::array::from_fn(|i| patch.input[i].copy_without_light());
        let features = patch.finish(rng);
        // Inspect the same compact edit stream that the server applies to
        // each of the four chunks, including untouched cells.
        for (i, col) in output.iter_mut().enumerate() {
            features.apply(col, i);
        }
        let mut first = None;
        for z in 0..32 {
            for x in 0..32 {
                let col = &output[(x >> 4) + 2 * (z >> 4)];
                for (y, state) in scene.column().into_iter().enumerate() {
                    let result = col.get_block(x & 15, y, z & 15);
                    if result != state && first.is_none() {
                        first = Some((x, y, z, state, result));
                    }
                    match result >> 4 {
                        17 | 162 => logs += 1,
                        18 | 161 if result & 8 != 0 => marked += 1,
                        99 | 100 => caps += 1,
                        106 => vines += 1,
                        127 => cocoa += 1,
                        _ => {}
                    }
                    cells += 1;
                }
            }
        }
        if first.is_some() || expected != actual {
            let n = by_biome.entry(biome).or_insert(0);
            if *n < 3 {
                println!(
                    "seed={seed} scene={kind} biome={biome} first (x,y,z,Java,Rust)={first:?} nextLong Java={expected} Rust={actual}"
                );
            }
            *n += 1;
            failures += 1;
            if expected != actual {
                rng_errors += 1;
            }
        }
    }
    assert_eq!(scene.0.read(&mut [0u8]).unwrap(), 0);
    println!(
        "windows={count} attempts={attempts} cells={cells} logs={logs} decay_leaves={marked} mushroom_blocks={caps} vines={vines} cocoa={cocoa} failures={failures} rng_errors={rng_errors}"
    );
    assert_eq!(failures, 0, "differences by biome {by_biome:?}");
}
