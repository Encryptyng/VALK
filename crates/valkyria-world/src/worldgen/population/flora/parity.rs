//! Fixtures from tools/parity/FloraOracle.java. Set VALK_FLORA_ORACLE to the
//! directory containing flora.txt and flora.bin to compare every placement.
use super::*;

fn terrain(test: i32, x: i32, y: i32, z: i32) -> u16 {
    if test == 6 {
        return AIR;
    }
    let k = (x * 5 + z * 13) & 15;
    let top = match test {
        1 => 64 + (k & 3),
        4 => 5,
        5 => 253,
        7 => 15,
        _ => 4,
    };
    if y < top {
        return if y == top - 1 {
            DIRT
        } else if y == 0 {
            BEDROCK
        } else {
            STONE
        };
    }
    if y == top {
        return match test {
            2 => match k & 7 {
                0 => WATER,
                1 => FLOWING_WATER | 4,
                2 => WATER | 5,
                3 => DIRT,
                4 => GRASS,
                _ => SAND,
            },
            3 => match k & 7 {
                0 => 172 << 4,
                1 => (159 << 4) | 3,
                2 => DIRT,
                3 => RED_SAND,
                _ => SAND,
            },
            4 => match k & 3 {
                0 => MYCELIUM,
                1 => PODZOL,
                _ => GRASS,
            },
            8 => match k & 3 {
                0 => 60 << 4,
                1 => COARSE_DIRT,
                2 => DIRT,
                _ => GRASS,
            },
            10 => SAND,
            _ => GRASS,
        };
    }
    match test {
        1 if y == top + 3 && k & 4 == 0 => OAK_LEAVES,
        2 if y == top + 2 && k & 7 == 3 => STONE,
        3 if y == top + 1 && k == 3 => OAK_LOG,
        4 if y == top + 2 && k & 12 == 4 => OAK_LEAVES,
        4 if y == top + 3 && k & 12 == 8 => OAK_LEAVES,
        4 if y == top + 4 && k & 12 == 12 => STONE,
        7 if y == 37 => STONE,
        9 if y == 7 => STONE,
        _ => AIR,
    }
}

fn base(g: &OverworldGenerator, test: i32) -> [Arc<BaseColumn>; 4] {
    let mut inputs = Patch::empty(g).input;
    for (i, col) in inputs.iter_mut().enumerate() {
        let c = &mut Arc::get_mut(col).unwrap().chunk;
        for x in 0..16 {
            for z in 0..16 {
                let wx = (x + (i & 1) * 16) as i32;
                let wz = (z + (i >> 1) * 16) as i32;
                for y in 0..256 {
                    let state = terrain(test, wx, y, wz);
                    if state != AIR {
                        c.set_block(x, y as usize, z, state);
                    }
                }
                if test == 9 {
                    c.sections[0].as_mut().unwrap().set_block_light(
                        x,
                        5,
                        z,
                        if x % 2 == 0 { 13 } else { 12 },
                    );
                }
            }
        }
    }
    inputs
}

#[test]
fn mushroom_checks_retain_light_below_a_second_canopy() {
    let g = OverworldGenerator::new(0);
    let mut patch = Patch::empty(&g);
    // At (1876,75,-1615), seed 0, the leaf at 76 reduces sky light
    // to 13. Adding a higher layer at 94 stops the new sweep above 75.
    patch.set(4, 76, 1, SPRUCE_LEAVES);
    patch.set(4, 74, 1, SPRUCE_LEAVES);
    patch.set(4, 94, 1, SPRUCE_LEAVES);
    assert_eq!(patch.height(4, 1), 95);
    assert!(!patch.mushroom_can_stay(4, 75, 1, SPRUCE_LEAVES));
}

#[test]
fn mushroom_above_lower_leaves_can_be_in_an_unlit_section() {
    let g = OverworldGenerator::new(0);
    let mut patch = Patch::empty(&g);
    // When the crown descends across Y=96, the section below starts
    // entirely dark. A leaf in a different column relights only downward.
    patch.set(1, 96, 1, JUNGLE_LEAVES);
    patch.set(1, 95, 1, JUNGLE_LEAVES);
    patch.set(5, 87, 4, JUNGLE_LEAVES);
    assert_eq!(patch.height(5, 4), 88);
    assert!(patch.mushroom_can_stay(5, 88, 4, JUNGLE_LEAVES));
}

#[test]
fn flora_matches_java_decorator_on_every_biome() {
    let dir = std::env::var_os("VALK_FLORA_ORACLE").map(std::path::PathBuf::from);
    let text = dir
        .as_ref()
        .map(|p| std::fs::read_to_string(p.join("flora.txt")).unwrap());
    let raw = dir
        .as_ref()
        .map(|p| std::fs::read(p.join("flora.bin")).unwrap());
    let g = OverworldGenerator::new(0);
    let mut fixtures = HashMap::new();
    let mut index = 0;
    let mut biomes = std::collections::BTreeSet::new();
    let mut plants = std::collections::BTreeSet::new();
    let mut cases = 0;
    let mut failures = 0;
    let mut errors = std::collections::BTreeMap::new();
    for line in text
        .as_deref()
        .unwrap_or(include_str!("reference.txt"))
        .lines()
    {
        let v = line.split_whitespace().collect::<Vec<_>>();
        let biome: u8 = v[0].parse().unwrap();
        let test: i32 = v[1].parse().unwrap();
        let cx: i32 = v[2].parse().unwrap();
        let cz: i32 = v[3].parse().unwrap();
        let seed: i64 = v[4].parse().unwrap();
        let next: i32 = v[5].parse().unwrap();
        let count: usize = v[6].parse().unwrap();
        let expected = u64::from_str_radix(v[7], 16).unwrap();
        biomes.insert(biome);
        let inputs = fixtures.entry(test).or_insert_with(|| base(&g, test));
        for (i, b) in inputs.iter_mut().enumerate() {
            let c = &mut Arc::get_mut(b).unwrap().chunk;
            c.pos = valkyria_core::ChunkPos::new(cx + (i & 1) as i32, cz + (i >> 1) as i32);
            c.biomes.fill(biome);
        }
        let mut patch = Patch::new(&g, inputs.clone());
        let mut rng = WorldGenRng::new(seed);
        patch.flora(&mut rng, biome);
        let actual_next = rng.next_i32();
        let mut edits = Vec::new();
        for (&key, &state) in &patch.edits {
            let (x, y, z) = (
                (key & 31) as i32,
                (key >> 10) as i32,
                ((key >> 5) & 31) as i32,
            );
            if terrain(test, x, y, z) != state {
                edits.push((key, state));
                plants.insert(state);
            }
        }
        edits.sort_unstable();
        let mut hash = 0xcbf29ce484222325_u64;
        for &(key, state) in &edits {
            hash = (hash ^ u64::from(key)).wrapping_mul(0x100000001b3);
            hash = (hash ^ u64::from(state)).wrapping_mul(0x100000001b3);
        }
        let mut diff = hash != expected || actual_next != next || count != edits.len();
        if let Some(raw) = &raw {
            let mut java = Vec::with_capacity(count);
            for _ in 0..count {
                let key = u32::from_be_bytes(raw[index..index + 4].try_into().unwrap());
                let state = u16::from_be_bytes(raw[index + 4..index + 6].try_into().unwrap());
                java.push((key, state));
                index += 6;
            }
            diff |= edits != java;
            if diff && failures < 12 {
                let missing = java
                    .iter()
                    .filter(|e| edits.binary_search(e).is_err())
                    .take(3)
                    .collect::<Vec<_>>();
                let extra = edits
                    .iter()
                    .filter(|e| java.binary_search(e).is_err())
                    .take(3)
                    .collect::<Vec<_>>();
                eprintln!("missing {missing:?} extra {extra:?}");
            }
        }
        if diff {
            if failures < 12 {
                eprintln!(
                    "{line} got RNG={actual_next}, {} edits hash={hash:016x}",
                    edits.len()
                );
            }
            failures += 1;
            *errors
                .entry((test, biome, actual_next != next))
                .or_insert(0usize) += 1;
        }
        cases += 1;
    }
    if let Some(bytes) = raw {
        assert_eq!(index, bytes.len());
        println!(
            "{cases} runs, {} biomes, {} states, {} placements",
            biomes.len(),
            plants.len(),
            index / 6
        );
    }
    assert_eq!(failures, 0, "{errors:?}");
    assert_eq!(biomes.len(), 60);
    assert_eq!(plants.len(), 22);
}
