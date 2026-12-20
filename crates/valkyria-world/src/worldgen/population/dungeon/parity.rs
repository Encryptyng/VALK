//! Java fixtures from tools/parity/DungeonOracle.java. VALK_DUNGEON_ORACLE
//! can point to a directory with dungeon.txt and dungeon.bin for an extended
//! run including a direct comparison of every sampled block state.
use super::*;
use std::fmt::Write as _;

const REFERENCE: &str = include_str!("reference.txt");

fn terrain(test: i32, x: i32, y: i32, z: i32, rx: i32, rz: i32) -> u16 {
    if test != 1
        && x == -rx - 1
        && (0..=1).contains(&y)
        && (z == 0 || test == 2 && (-3..=2).contains(&z) || test == 13 && z.abs() <= 2)
    {
        return AIR;
    }
    match (test, x, y, z) {
        (3, 0, 4, 0) | (4, 0, -1, 0) => AIR,
        (5, _, -2, _) if (x + z * 3) & 3 == 0 => AIR,
        (6, _, -1, _) => gen_blocks::BEDROCK,
        (10, 1, 0, 0) | (16, 0, 0, 0) => CHEST_NORTH,
        (11, _, -1 | 4, _) => gen_blocks::COBWEB,
        (12, 0, 0, _) | (17, 1, 0, _) if z == -rz - 1 => gen_blocks::WATER,
        (14, 0, 0, _) if z == rz + 1 => gen_blocks::LAVA,
        (15, _, 0, 1) if x == rx + 1 => CHEST_NORTH,
        (17, 0, 0, _) if z == -rz - 1 => gen_blocks::LAVA,
        _ => gen_blocks::STONE,
    }
}

#[test]
fn material_and_full_block_checks_match_java() {
    for line in REFERENCE.lines().take(2) {
        let mut fields = line.split_whitespace();
        let name = fields.next().unwrap();
        let ids = fields
            .map(|id| id.parse::<u16>().unwrap())
            .collect::<Vec<_>>();
        for id in 0..198 {
            let got = match name {
                "solid" => is_material_solid(id << 4),
                "full" => full_block(id << 4),
                _ => panic!("Unknown check {name}"),
            };
            assert_eq!(got, ids.contains(&id), "{name} at id {id}");
        }
    }
}

#[test]
fn generated_dungeons_match_java_blocks_inventories_spawners_and_next_rng() {
    let dir = std::env::var_os("VALK_DUNGEON_ORACLE").map(std::path::PathBuf::from);
    let text = dir
        .as_ref()
        .map(|p| std::fs::read_to_string(p.join("dungeon.txt")).unwrap());
    let raw = dir
        .as_ref()
        .map(|p| std::fs::read(p.join("dungeon.bin")).unwrap());
    let g = OverworldGenerator::new(0);
    let mut patch = Patch::empty(&g);
    let mut index = 0;
    let mut rooms = 0;
    let mut min_slots = 27;
    let mut books = 0;
    let mut chests = 0;
    let mut slots = 0;
    let mut doubles = 0;
    let mut generated = 0;
    for line in text.as_deref().unwrap_or(REFERENCE).lines().skip(2) {
        let fields: Vec<_> = line.split_whitespace().collect();
        let num = |i: usize| fields[i].parse::<i32>().unwrap();
        let (mode, seed) = (num(0), fields[1].parse::<i64>().unwrap());
        let (x, y, z, rx, rz) = (num(2), num(3), num(4), num(5), num(6));
        let mut rng = WorldGenRng::new(seed);
        patch.edits.clear();
        patch.chests.clear();
        patch.spawners.clear();
        for i in -4..=4 {
            for j in -4..=4 {
                for h in -2..=4 {
                    patch.set(x + i, y + h, z + j, terrain(mode, i, h, j, rx, rz));
                }
            }
        }
        // Verify that replacing an existing center tile discards its inventory.
        if mode == 16 {
            patch.chests.push(([x, y, z], Vec::new(), 0));
        }

        let valid = patch.dungeon(&mut rng, x, y, z);
        assert_eq!(valid, fields[7] == "true", "{line}");
        assert_eq!(rng.next_i32(), num(9), "next Random: {line}");
        let mut hash = 0xcbf29ce484222325_u64;
        for h in y - 2..=y + 4 {
            for j in z - 5..=z + 5 {
                for i in x - 5..=x + 5 {
                    let state = patch.get(i, h, j);
                    hash = (hash ^ u64::from(state)).wrapping_mul(0x100000001b3);
                    if let Some(raw) = &raw {
                        let expected = u16::from_be_bytes([raw[index], raw[index + 1]]);
                        assert_eq!(state, expected, "block ({i},{h},{j}): {line}");
                    }
                    index += 2;
                }
            }
        }
        assert_eq!(hash, u64::from_str_radix(fields[8], 16).unwrap(), "{line}");
        if valid {
            assert_eq!(patch.spawners, [([x, y, z], fields[10])], "{line}");
            generated += 1;
        } else {
            assert!(patch.spawners.is_empty(), "{line}");
        }
        assert_eq!(patch.chests.len(), fields.len() - 11, "{line}");
        if let [a, b] = patch.chests.as_slice() {
            if (a.0[0] - b.0[0]).abs() + (a.0[2] - b.0[2]).abs() == 1 {
                doubles += 1;
            }
        }
        for ((pos, items, book_seed), expected) in patch.chests.iter().zip(&fields[11..]) {
            assert_eq!(pos[1], y);
            let mut actual = format!("{},{},{book_seed}", pos[0], pos[2]);
            assert!(items.windows(2).all(|pair| pair[0].slot < pair[1].slot));
            for item in items {
                let book = item.item_id == crate::loot_tables::items::ENCHANTED_BOOK;
                assert_eq!(item.enchant_level, book.then_some(30));
                books += usize::from(book);
                write!(
                    actual,
                    ",{}:{}:{}:{}",
                    item.slot, item.item_id, item.count, item.damage
                )
                .unwrap();
            }
            assert_eq!(&actual, expected, "final inventory and book seed: {line}");
            min_slots = min_slots.min(items.len());
            slots += items.len();
            chests += 1;
        }
        rooms += 1;
    }
    assert!(rooms >= 21 && doubles >= 2 && books > 0);
    assert!(min_slots <= 3, "eight picks must overwrite duplicate slots");
    if let Some(raw) = raw {
        assert_eq!(raw.len(), index);
        println!(
            "{rooms} cases, {generated} rooms, {} blocks, {chests} chests, {doubles} pairs, {slots} filled slots, {books} books",
            index / 2
        );
    }
}
