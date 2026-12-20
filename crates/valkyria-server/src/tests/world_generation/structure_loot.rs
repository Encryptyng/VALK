//! StructureBlocksOracle.java with the 1.8.9 server's actual provideChunk terrain.
use super::*;

fn overworld() -> ServerWorld {
    let seed = 2026189;
    ServerWorld::new(
        IntegratedServerConfig {
            seed,
            superflat: false,
            ..Default::default()
        },
        Arc::new(DefaultOverworldChunkProvider::new(seed)),
        None,
    )
}

#[test]
fn java_chest_and_dispenser_slots_reach_the_server() {
    let mut world = overworld();
    let cases: &[(i32, [i32; 3], u16, &[(usize, i16, u8)])] = &[
        (0, [1235, 23, -222], 54, &[(6, 368, 1), (20, 260, 3)]),
        (
            0,
            [1256, 18, -236],
            54,
            &[(10, 339, 2), (12, 339, 3), (21, 340, 2), (22, 339, 4)],
        ),
        (0, [-4532, 53, -3942], 54, &[(8, 266, 5)]),
        (0, [3619, 62, 1169], 23, &[(1, 262, 3), (5, 262, 7)]),
        (0, [3625, 62, 1171], 23, &[(1, 262, 6), (2, 262, 6)]),
        (
            0,
            [3624, 61, 1171],
            54,
            &[
                (11, 367, 4),
                (15, 367, 7),
                (19, 265, 2),
                (21, 403, 1),
                (26, 352, 5),
            ],
        ),
        (-1, [-1894, 50, 248], 54, &[(12, 418, 1), (15, 266, 1)]),
    ];
    for &(dimension, [x, y, z], id, expected) in cases {
        let pos = BlockPos::new(x, y, z);
        let chunk = world.get_or_generate_chunk_in_dim(dimension, x >> 4, z >> 4);
        assert_eq!(
            chunk.get_block((x & 15) as usize, y as usize, (z & 15) as usize) >> 4,
            id,
            "{pos:?}"
        );
        if id == 23 {
            populate_structure_dispenser_loot(dimension, pos, &mut world);
        } else {
            populate_structure_chest_loot(dimension, pos, &mut world);
        }
        let inventory = &world.tile_inventories[&(dimension as i8, pos)];
        let actual = inventory
            .iter()
            .enumerate()
            .filter_map(|(slot, stack)| stack.as_ref().map(|s| (slot, s.item_id, s.count)))
            .collect::<Vec<_>>();
        assert_eq!(actual, expected, "{pos:?}");
        for book in inventory
            .iter()
            .flatten()
            .filter(|item| item.item_id == 403)
        {
            let mut java = NbtCompound::new();
            java.set_short("id", 4);
            java.set_short("lvl", 4);
            assert_eq!(
                book.nbt.as_ref().unwrap().get_list("StoredEnchantments"),
                Some(&[NbtTag::Compound(java)][..])
            );
        }
    }
}

#[test]
fn parallel_chunk_generation_creates_a_single_java_cart() {
    let mut world = overworld();
    let batch = [(10, 33), (10, 32), (11, 32), (10, 33)];
    world.pregenerate_chunks_parallel(0, &batch);
    world.pregenerate_chunks_parallel(0, &batch);
    let mut carts = world.vehicles.iter().filter(|v| {
        v.kind == VehicleKind::ChestMinecart && (v.x, v.y, v.z) == (170.5, 22.5, 531.5)
    });
    let cart = carts.next().expect("Java minecart");
    assert_eq!(
        cart.inventory[19].as_ref().map(|s| (s.item_id, s.count)),
        Some((331, 8))
    );
    assert!(carts.next().is_none());
}

#[test]
#[ignore = "tools/parity/check_structures.py supplies seeds and Java NBT"]
fn compare_structure_books() {
    let dir = std::env::var("STRUCTURE_ORACLE_DIR").unwrap();
    let mut books = 0;
    let mut enchants = 0;
    for file in ["books-blocks.txt", "books-raw.txt"] {
        let cases = std::fs::read_to_string(format!("{dir}/{file}")).unwrap();
        for row in cases.lines() {
            let mut fields = row.split_whitespace();
            let seed = fields.next().unwrap().parse::<i64>().unwrap();
            let slot = fields.next().unwrap();
            let mut rng = valkyria_inventory::advanced_containers::JavaRandom::new(seed);
            let actual = structure_book_tag(&mut rng, 30);
            let expected = fields
                .map(|e| {
                    let (id, level) = e.split_once(':').unwrap();
                    let mut tag = NbtCompound::new();
                    tag.set_short("id", id.parse().unwrap());
                    tag.set_short("lvl", level.parse().unwrap());
                    NbtTag::Compound(tag)
                })
                .collect::<Vec<_>>();
            assert_eq!(
                actual.get_list("StoredEnchantments"),
                Some(expected.as_slice()),
                "{file} {seed} {slot}"
            );
            books += 1;
            enchants += expected.len();
        }
    }
    assert!(books > 0);
    println!("books={books} enchantments={enchants}");
}
