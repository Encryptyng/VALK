use super::*;

#[test]
#[ignore = "set STRUCTURE_ORACLE_DIR to the directory containing range.txt from StructureOracle.java"]
fn compare_all_mineshaft_layouts() {
    let path = std::env::var("STRUCTURE_ORACLE_DIR").unwrap();
    let data = std::fs::read_to_string(format!("{path}/range.txt")).unwrap();
    let mut starts = data.lines().filter(|l| l.starts_with("mine "));
    let (mut checks, mut count, mut total) = (0, 0, 0);
    for range in data.lines().filter(|l| l.starts_with("range mine ")) {
        let mut numbers = range.split_whitespace().skip(2);
        let seed = numbers.next().unwrap().parse().unwrap();
        let [x0, z0, x1, z1] =
            std::array::from_fn(|_| numbers.next().unwrap().parse::<i32>().unwrap());
        let map = MapSeed::new(seed);
        for x in x0..=x1 {
            for z in z0..=z1 {
                checks += 1;
                if let Some(layout) = MineshaftLayout::new(map, x, z, 63) {
                    count += 1;
                    let line = starts.next().expect("additional mine");
                    let mut expected = line.split_whitespace();
                    let header = expected.by_ref().take(4).collect::<Vec<_>>().join(" ");
                    assert_eq!(header, format!("mine {seed} {x} {z}"));
                    for (n, p) in layout.pieces.iter().enumerate() {
                        total += 1;
                        let name = match p.kind {
                            DirtRoom => "Room",
                            Crossing => "Cross",
                            Stairs => "Stairs",
                            Corridor => "Corridor",
                        };
                        let b = p.bounds;
                        let dir = if matches!(p.kind, DirtRoom | Crossing) {
                            -1
                        } else {
                            i32::from(p.dir ^ 2)
                        };
                        let cross = if p.kind == Crossing { p.dir ^ 2 } else { 0 };
                        let flags = u8::from(p.rails)
                            + 2 * u8::from(p.spiders)
                            + 4 * u8::from(p.kind == Crossing && b.y1 - b.y0 > 2);
                        let actual = format!(
                            "{name},{},{},{},{},{},{},{dir},{},{cross},{flags}",
                            b.x0, b.y0, b.z0, b.x1, b.y1, b.z1, p.depth
                        );
                        assert_eq!(Some(actual.as_str()), expected.next(), "{header} piece={n}");
                    }
                    assert_eq!(expected.next(), None, "{header} missing piece");
                }
            }
        }
    }
    assert!(starts.next().is_none());
    println!("chunks={checks} mines={count} components={total}");
}

#[test]
#[ignore = "set STRUCTURE_ORACLE_DIR to the directory containing mine-region.txt from MineshaftRegionOracle.java"]
fn compare_mineshaft_regions() {
    let path = std::env::var("STRUCTURE_ORACLE_DIR").unwrap();
    let data = std::fs::read_to_string(format!("{path}/mine-region.txt")).unwrap();
    let (mut count, mut hits, mut bad) = (0, 0, 0);
    for area in data.split("region ").skip(1) {
        let mut lines = area.lines();
        let mut fields = lines.next().unwrap().split_whitespace();
        let seed = fields.next().unwrap().parse::<i64>().unwrap();
        let [left, top, nx, nz] =
            std::array::from_fn(|_| fields.next().unwrap().parse::<i32>().unwrap());
        let ov = OverworldGenerator::new(seed);
        let mut active = std::collections::HashMap::<(i32, i32), ChunkColumn>::new();
        for cz in top - 1..top + nz {
            active.retain(|&(_, z), _| z >= cz);
            for cx in left - 1..left + nx {
                let mut fields = lines.next().unwrap().split_whitespace();
                let [s, x, z, draws, state] =
                    std::array::from_fn(|_| fields.next().unwrap().parse::<i64>().unwrap());
                assert_eq!((s, x, z), (seed, cx as i64, cz as i64));
                let mut columns = std::array::from_fn(|i| {
                    let key = (cx + (i & 1) as i32, cz + (i >> 1) as i32);
                    active
                        .remove(&key)
                        .unwrap_or_else(|| ov.generate_raw_chunk(key.0, key.1))
                });
                let mut rng = MapSeed::new(seed).population(cx, cz);
                ov.draw_mine_window(
                    cx,
                    cz,
                    &mut columns,
                    &mut rng,
                    &mut Vec::new(),
                    Some((left - 1, top - 1)),
                );
                for col in columns {
                    active.insert((col.pos.x, col.pos.z), col);
                }
                count += 1;
                if draws > 0 {
                    hits += 1;
                }
                if rng.raw_state() != state as u64 {
                    bad += 1;
                    let mut probe = MapSeed::new(seed).population(cx, cz);
                    let actual = (0..10000).find(|_| {
                        if probe.raw_state() == rng.raw_state() {
                            true
                        } else {
                            probe.next_i32();
                            false
                        }
                    });
                    println!("mismatch {seed} {cx} {cz} Java={draws} Rust={actual:?}");
                }
            }
        }
        assert!(lines.next().is_none());
    }
    println!("windows={count} with_draws={hits} mismatches={bad}");
    assert_eq!(bad, 0);
}

/// Raw output from MineshaftRegionOracle and the preceding flowing spring
/// observed by RegionOracle in the same 1.8.9 world after full population.
#[test]
fn shared_window_order_spawners_and_preceding_spring() {
    fn run(seed: i64, x: i32, z: i32, first: (i32, i32), spring: Option<[i32; 3]>) -> u64 {
        let ov = OverworldGenerator::new(seed);
        let mut cols =
            std::array::from_fn(|i| ov.generate_raw_chunk(x + (i & 1) as i32, z + (i >> 1) as i32));
        if let Some([wx, y, wz]) = spring {
            for step in 0..=1 {
                cols[0].set_block(
                    (wx & 15) as usize,
                    y as usize,
                    ((wz + step) & 15) as usize,
                    FLOWING_WATER | step as u16,
                );
            }
        }
        let mut rng = MapSeed::new(seed).population(x, z);
        ov.draw_mine_window(x, z, &mut cols, &mut rng, &mut Vec::new(), Some(first));
        rng.raw_state()
    }

    // Two starts in each window, including opposite signs in the packed key.
    assert_eq!(run(2026189, -60, -153, (-62, -153), None), 170457537444859);
    assert_eq!(run(123456789, -21, 73, (-26, 72), None), 88171539929144);
    // Two Java starts with identical hashes. The wide scan discovers
    // (197,-188) first. Both are in range on the narrow scan's first call,
    // where MapGenBase instead inserts (196,-187) first.
    assert_eq!(run(2026189, 196, -191, (172, -207), None), 113838385500256);
    assert_eq!(run(2026189, 196, -191, (191, -193), None), 107909940313558);
    // Expanding the context westward includes the first spider support.
    assert_eq!(run(0, 5, -240, (5, -251), None), 96101324435703);
    assert_eq!(run(0, 5, -240, (3, -251), None), 204633979469493);
    // A spring still west of the current clip appeared only after the
    // corridor was accepted. This room must still consume 115 draws.
    assert_eq!(
        run(2026189, -61, -148, (-73, -161), Some([-972, 27, -2348])),
        34957908395444
    );
    // A spring spilling across z=-2264 excludes one 66-draw corridor.
    assert_eq!(run(2026189, -49, -142, (-73, -161), None), 122153261538219);
    assert_eq!(
        run(2026189, -49, -142, (-73, -161), Some([-775, 28, -2265])),
        153503344277001
    );
}

/// Full RegionOracle.populate fixtures, including BlockRailBase and
/// BlockTorch callbacks omitted from the isolated template oracle.
#[test]
fn live_rail_shapes_and_torch_support_match_region_oracle() {
    let ov = OverworldGenerator::new(2026189);
    let joint = ov.generate_chunk(-59, -153);
    assert_eq!(joint.get_block(6, 17, 3), RAIL_EW);
    assert_eq!(joint.get_block(7, 17, 3), RAIL_NS | 7);
    assert_eq!(joint.get_block(3, 18, 2), AIR);
    let slope = ov.generate_chunk(-59, -152);
    assert_eq!(slope.get_block(1, 16, 7), RAIL_NS);
    assert_eq!(slope.get_block(8, 23, 12), RAIL_NS | 5);
    let crossing = ov.generate_chunk(-59, -154);
    assert_eq!(crossing.get_block(3, 16, 5), RAIL_NS | 9);
}
