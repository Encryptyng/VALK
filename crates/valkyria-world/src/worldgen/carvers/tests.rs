use super::*;
use crate::worldgen::gen_blocks::{LAVA, NETHERRACK, STONE, WATER};
use valkyria_core::ChunkPos;

fn filled_chunk(x: i32, z: i32, block: u16) -> ChunkColumn {
    let mut chunk = ChunkColumn::new(ChunkPos::new(x, z));
    for y in 0..128 {
        for z in 0..16 {
            for x in 0..16 {
                chunk.set_block(x, y, z, block);
            }
        }
    }
    chunk
}

fn block_hash(chunk: &ChunkColumn) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for y in 0..128 {
        for z in 0..16 {
            for x in 0..16 {
                hash = (hash ^ chunk.get_block(x, y, z) as u64).wrapping_mul(0x100000001b3);
            }
        }
    }
    hash
}

/// Fixed fingerprints from three independent generators before consolidation.
/// The uniform inputs isolate branching, geometry and material replacement from terrain noise.
#[test]
fn tunnels_and_ravines_preserve_the_original_sequence() {
    let (seed, x, z) = (-123456789, -8, 7);
    let mut overworld = filled_chunk(x, z, STONE);
    caves(seed, x, z, &mut overworld, Dimension::Overworld, &[None; 256]);
    assert_eq!(block_hash(&overworld), 0xadcc7a9cb3ebceb5);

    let mut canyon = filled_chunk(x, z, STONE);
    ravines(seed, x, z, &mut canyon, &[None; 256]);
    assert_eq!(block_hash(&canyon), 0x68edbd21c87d9705);

    let mut nether = filled_chunk(x, z, NETHERRACK);
    caves(seed, x, z, &mut nether, Dimension::Nether, &[None; 256]);
    assert_eq!(block_hash(&nether), 0x4d9e81003978c1c5);
}

#[test]
fn liquid_guards_cover_the_shell_including_interior_column_caps() {
    let path = Path::new([8., 50., 8.], 0., 0.);
    for (dimension, rock, fluid) in [
        (Dimension::Overworld, STONE, WATER),
        (Dimension::Nether, NETHERRACK, LAVA),
    ] {
        for (x, y) in [(5, 50), (8, 46), (8, 54)] {
            let mut chunk = filled_chunk(0, 0, rock);
            chunk.set_block(x, y, 8, fluid);
            let mut target = Target {
                chunk: &mut chunk, tops: &[None; 256],
                x: 0,
                z: 0,
            };
            assert!(!target.excavate(&path, 2., 2., Section::Cave(dimension)));
            assert_eq!(chunk.get_block(8, 50, 8), rock);
        }

        let mut chunk = filled_chunk(0, 0, rock);
        chunk.set_block(8, 50, 8, fluid);
        let mut target = Target {
            chunk: &mut chunk, tops: &[None; 256],
            x: 0,
            z: 0,
        };
        assert!(target.excavate(&path, 2., 2., Section::Cave(dimension)));
        assert_eq!(chunk.get_block(8, 50, 8), fluid);
        assert_eq!(chunk.get_block(7, 50, 8), 0);
    }
}
