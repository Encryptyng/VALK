use super::*;
use std::io::{BufReader, Read};

#[test]
fn negative_cells_rejections_and_building_mix_match_village_oracle() {
    // All values below are from the supplied server's MapGenVillage.Start.
    let g = OverworldGenerator::new(0);
    assert_eq!(g.village_candidate_chunk(-10, -10), (-314, -315));
    assert!(g.village_plan(-10, -10).is_none());
    let rejected = g.village_plan(-5, -8).unwrap();
    assert_eq!(rejected.start_chunk, [-152, -256]);
    assert_eq!(rejected.pieces.len(), 1);
    assert!(!rejected.sizeable());
    assert!(g.village_origin(-152, -256).is_none());

    let v = g.village_plan(2, -8).unwrap();
    assert!(v.sizeable() && v.desert);
    assert_eq!(v.start_chunk, [77, -246]);
    assert_eq!(v.pieces.len(), 21);
    assert!(!v.pieces.iter().any(|p| p.kind == VillagePieceKind::House2));
    assert!(g.village_chest(77, -246).is_none());

    let v = g.village_plan(-2, -1).unwrap();
    assert!(v.sizeable() && !v.desert);
    assert_eq!(v.start_chunk, [-53, -16]);
    let smith = v.pieces[5];
    assert_eq!(smith.kind, VillagePieceKind::House2);
    assert_eq!(
        (smith.x0, smith.z0, smith.x1, smith.z1, smith.facing),
        (-852, -246, -846, -237, 1)
    );
    assert_eq!(v.pieces[7].crops, [141, 59, 59, 59]);
    assert!(v.pieces[9].terrace);
}

fn read_i32(reader: &mut impl Read) -> i32 {
    let mut bytes = [0; 4];
    reader.read_exact(&mut bytes).unwrap();
    i32::from_be_bytes(bytes)
}

#[test]
#[ignore = "tools/parity/check_villages.py supplies VillageWorldOracle output"]
fn village_world_server_parity() {
    let file =
        std::fs::File::open(std::env::var_os("VILLAGE_WORLD_REF").expect("VILLAGE_WORLD_REF"))
            .unwrap();
    let mut reader = BufReader::new(file);
    let count = read_i32(&mut reader);
    assert!(count > 0);
    let mut bytes = vec![0; 65536 * 2];
    let (mut chunks, mut villagers, mut diffs, mut people_diffs) = (0u64, 0, 0u64, 0);
    let mut kinds = std::collections::BTreeMap::new();
    let mut item_count = 0;
    let mut inventories = 0;
    let mut inventory_errors = 0;
    let mut assigned = 0;
    for _ in 0..count {
        let mut seed_bytes = [0; 8];
        reader.read_exact(&mut seed_bytes).unwrap();
        let seed = i64::from_be_bytes(seed_bytes);
        let g = OverworldGenerator::new(seed);
        let (x, z) = (read_i32(&mut reader), read_i32(&mut reader));
        let n = read_i32(&mut reader);
        let mut people = Vec::new();
        for _ in 0..n {
            let pos = std::array::from_fn::<_, 3, _>(|_| read_i32(&mut reader));
            let prof = read_i32(&mut reader);
            if prof >= 0 {
                assigned += 1;
                assert!(
                    g.village_initial_villagers(pos[0] >> 4, pos[2] >> 4)
                        .contains(&(pos, prof as u8)),
                    "wrong profession {prof} at {pos:?}, seed {seed}"
                );
            }
            people.push(pos);
        }
        let m = read_i32(&mut reader);
        let mut want_items = std::collections::BTreeMap::new();
        let mut got_items = std::collections::BTreeMap::new();
        item_count += m;
        if m > 0 {
            inventories += 1;
        }
        for _ in 0..m {
            let [u, y, w, slot, id, size, meta] = std::array::from_fn(|_| read_i32(&mut reader));
            want_items.insert([u, y, w, slot], [id, size, meta]);
        }
        let [x0, z0, x1, z1] = std::array::from_fn(|_| read_i32(&mut reader));
        let mut actual = Vec::new();
        for cz in z0..=z1 {
            for cx in x0..=x1 {
                reader.read_exact(&mut bytes).unwrap();
                let mut chunk = g.generate_raw_chunk(cx, cz);
                let mut streams = super::super::overworld_structures::geometry::MapSeed::new(seed)
                    .windows(cx, cz);
                g.draw_villages(cx, cz, Some(&mut chunk), &mut streams, |[u, y, w], item| {
                    got_items.insert(
                        [u, y, w, i32::from(item.slot)],
                        [
                            i32::from(item.item_id),
                            i32::from(item.count),
                            i32::from(item.damage),
                        ],
                    );
                });
                chunks += 1;
                actual.extend(
                    g.village_initial_villagers(cx, cz)
                        .into_iter()
                        .map(|(p, _)| p),
                );
                for (i, pair) in bytes.chunks_exact(2).enumerate() {
                    let want = u16::from_be_bytes([pair[0], pair[1]]);
                    let (u, y, w) = (i & 15, i >> 8, (i >> 4) & 15);
                    let got = chunk.get_block(u, y, w);
                    if want == got {
                        continue;
                    }
                    *kinds.entry((want, got)).or_insert(0u64) += 1;
                    if diffs < 30 {
                        let a = cx * 16 + u as i32;
                        let b = cz * 16 + w as i32;
                        let piece = g
                            .village_plan(x >> 5, z >> 5)
                            .unwrap()
                            .pieces
                            .into_iter()
                            .filter(|p| p.overlaps(a - 1, b - 1, a + 1, b + 1))
                            .map(|p| p.kind)
                            .collect::<Vec<_>>();
                        println!(
                            "seed {seed} start {x} {z} block {a} {y} {b} java {want} rust {got} {piece:?}"
                        );
                    }
                    diffs += 1;
                }
            }
        }
        if got_items != want_items {
            if inventory_errors < 3 {
                println!(
                    "inventory seed {seed} start {x} {z} java {want_items:?} rust {got_items:?}"
                );
            }
            inventory_errors += 1;
        }
        villagers += people.len();
        actual.sort_unstable();
        people.sort_unstable();
        if people != actual {
            if people_diffs < 5 {
                println!("villagers seed {seed} start {x} {z} java {people:?} rust {actual:?}");
            }
            people_diffs += 1;
        }
    }
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    println!(
        "villages {count} chunks {chunks} blocks {} villagers {villagers} block_diffs {diffs} spawn_mismatches {people_diffs}",
        chunks * 65536
    );
    if diffs > 0 {
        let mut counts: Vec<_> = kinds.into_iter().collect();
        counts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        println!(
            "(Java, Rust) most common differences {:?}",
            &counts[..counts.len().min(30)]
        );
    }
    println!(
        "blacksmith_chests {inventories} occupied_slots {item_count} fixed_jobs {assigned} loot_mismatches {inventory_errors}"
    );
    assert_eq!((diffs, people_diffs, inventory_errors), (0, 0, 0));
}
