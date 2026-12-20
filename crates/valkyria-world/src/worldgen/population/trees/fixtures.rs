//! Run individual production generators against a test column. The supplied
//! coordinate is the first trunk cell, as in WorldGenerator.generate.
use super::*;

impl OverworldGenerator {
    pub(in crate::worldgen) fn test_tree_clearance(state: u16) -> bool {
        tree_clearance(state)
    }

    pub(in crate::worldgen) fn test_tree(
        &self,
        chunk: &mut ChunkColumn,
        rng: &mut WorldGenRng,
        [x, y, z]: [i32; 3],
        log: u16,
        wide: bool,
    ) -> bool {
        use gen_blocks::*;
        self.apply_test_feature(chunk, |patch| {
            let before = patch.get(x, y, z);
            match (log, wide) {
                (DARK_OAK_LOG, true) => patch.dark_oak(rng, x, y, z),
                (OAK_LOG, false) | (BIRCH_LOG, false) => {
                    patch.forest_tree(rng, x, y, z, log == BIRCH_LOG, false)
                }
                (SPRUCE_LOG, false) => patch.conifer(rng, x, y, z, true),
                (SPRUCE_LOG, true) => patch.mega_pine(rng, x, y, z, false),
                (JUNGLE_LOG, false) => {
                    let base = 4 + rng.next_int(7);
                    patch.jungle_tree(rng, x, y, z, base);
                }
                (JUNGLE_LOG, true) => patch.mega_jungle(rng, x, y, z),
                _ => panic!("unsupported test trunk {log} wide={wide}"),
            }
            before != log && patch.get(x, y, z) == log
        })
    }
}
