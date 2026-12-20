use super::*;

/// The first pass of TreesOracle.java covers one flat grass fixture for
/// every overworld biome. The extended replay compares the cells directly.
#[test]
fn tree_positions_metadata_and_rng_match_all_overworld_biomes() {
    let terrain = OverworldGenerator::new(0);
    let mut seen = std::collections::BTreeSet::new();
    for row in include_str!("reference.txt").lines() {
        let mut fields = row.split_whitespace();
        let biome = fields.next().unwrap().parse::<u8>().unwrap();
        let seed = fields.next().unwrap().parse::<i64>().unwrap();
        let next = fields.next().unwrap().parse::<i64>().unwrap();
        let fingerprint = u64::from_str_radix(fields.next().unwrap(), 16).unwrap();
        assert!(seen.insert(biome));
        let mut patch = Patch::empty(&terrain);
        for z in 0..32 {
            for x in 0..32 {
                patch.set(x, 63, z, gen_blocks::GRASS);
            }
        }
        let mut rng = WorldGenRng::new(seed);
        patch.trees(&mut rng, biome);
        assert_eq!(rng.next_long(), next, "seed={seed} biome={biome}");
        // Every non-air cell in the fixture is represented in edits.
        let mut cells = patch
            .edits
            .iter()
            .filter_map(|(&k, &state)| {
                let (x, y, z) = (k & 31, k >> 10, (k >> 5) & 31);
                (state != 0).then_some(
                    (u64::from(z * 32 + x) << 24) | (u64::from(y) << 16) | u64::from(state),
                )
            })
            .collect::<Vec<_>>();
        cells.sort_unstable();
        let actual = cells.iter().fold(0xcbf29ce484222325u64, |h, &v| {
            (h ^ v).wrapping_mul(0x100000001b3)
        });
        assert_eq!(actual, fingerprint, "seed={seed} biome={biome}");
    }
    assert_eq!(seen.len(), 59);
}
