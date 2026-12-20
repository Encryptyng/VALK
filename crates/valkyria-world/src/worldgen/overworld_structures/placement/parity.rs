//! Java isolated-room tests against tools/parity/StructureBlocksOracle.java.
use super::super::{OverworldGenerator, geometry::MapSeed};
use super::*;
use valkyria_core::ChunkPos;

fn flat(kind: &str, y: usize) -> u16 {
    match kind {
        "monument" if (30..63).contains(&y) => WATER,
        "monument" if y >= 30 => AIR,
        "fort" if y >= 40 => AIR,
        _ if y >= 64 => AIR,
        _ => STONE,
    }
}

fn column(kind: &str, cx: i32, cz: i32) -> ChunkColumn {
    let mut col = ChunkColumn::new(ChunkPos::new(cx, cz));
    for y in 0..64 {
        for z in 0..16 {
            for x in 0..16 {
                col.set_block(x, y, z, flat(kind, y));
            }
        }
    }
    col
}

fn entity(kind: &str, [x, y, z]: [i32; 3]) -> String {
    let dy = if kind == "EntityMinecartChest" {
        0.5
    } else {
        0.0
    };
    format!(
        "entity {kind} {:.1} {:.1} {:.1}",
        x as f64 + 0.5,
        y as f64 + dy,
        z as f64 + 0.5
    )
}

fn inventory(c: StructureInventory) -> String {
    use std::fmt::Write;
    let [x, y, z] = c.position;
    let mut line = if c.kind == LootTableKind::Mineshaft {
        entity("EntityMinecartChest", c.position)
    } else {
        format!("inventory {x} {y} {z}")
    };
    for item in c.items {
        write!(
            line,
            " {},{},{},{}",
            item.slot, item.item_id, item.count, item.damage
        )
        .unwrap();
    }
    line
}

#[test]
#[ignore = "set STRUCTURE_ORACLE_DIR to the directory containing blocks.txt from StructureBlocksOracle.java"]
fn compare_structure_blocks() {
    let dir = std::env::var("STRUCTURE_ORACLE_DIR").unwrap();
    let raw = std::env::var_os("STRUCTURE_ORACLE_RAW").is_some();
    let file = if raw { "raw.txt" } else { "blocks.txt" };
    let data = std::fs::read_to_string(format!("{dir}/{file}")).unwrap();
    let mut failures = 0;
    let mut book_checks = String::new();
    for start in data.split("start ").skip(1) {
        let mut lines = start.lines();
        let header = lines.next().unwrap();
        let mut h = header.split_whitespace();
        let kind = h.next().unwrap();
        if !matches!(kind, "stronghold" | "mine" | "temple" | "monument" | "fort") {
            continue;
        }
        let seed = h.next().unwrap().parse::<i64>().unwrap();
        let sx = h.next().unwrap().parse::<i32>().unwrap();
        let sz = h.next().unwrap().parse::<i32>().unwrap();
        let ov = OverworldGenerator::new(seed);
        let sh = (kind == "stronghold").then(|| {
            ov.build_stronghold_layout(
                ov.strongholds
                    .iter()
                    .position(|&(x, z)| (x >> 4, z >> 4) == (sx, sz))
                    .unwrap(),
            )
        });
        let ng = (kind == "fort").then(|| crate::worldgen::NetherGenerator::new(seed));
        let fortress = ng.as_ref().map(|ng| ng.fortress_layout(sx, sz).unwrap());
        let monument =
            (kind == "monument").then(|| super::super::monument::Monument::new(seed, sx, sz));
        let temple = (kind == "temple").then(|| {
            super::super::scattered::Feature::new(
                seed,
                sx,
                sz,
                ov.select_biome(sx * 16 + 8, sz * 16 + 8),
            )
            .unwrap()
        });
        let temple = temple.map(|f| if raw { f.align(&ov) } else { f });
        let mut mine = (kind == "mine").then(|| ov.build_mineshaft_layout(sx, sz).unwrap());
        let (mut types, mut metadata, mut rngs, mut count, mut regions) = (0, 0, 0, 0, 0);
        let mut expected_containers = lines
            .clone()
            .filter(|l| l.starts_with("inventory "))
            .collect::<Vec<_>>();
        let mut containers = Vec::new();
        let mut expected_books = lines
            .clone()
            .filter_map(|line| line.strip_prefix("book "))
            .map(|line| line.split_once(' ').unwrap())
            .collect::<std::collections::BTreeMap<_, _>>();
        let mut expected_entities = lines
            .clone()
            .filter(|l| l.starts_with("entity "))
            .collect::<Vec<_>>();
        let mut entities = Vec::new();
        if let Some(position) = temple.and_then(|f| f.witch_spawn()) {
            entities.push(entity("EntityWitch", position));
        }
        if let Some(m) = &monument {
            entities.extend(m.elders().map(|pos| entity("EntityGuardian", pos)));
        }
        let mut examples = Vec::new();
        for line in lines.filter(|line| line.starts_with("region ")) {
            let mut r = line.split_whitespace().skip(1);
            let cx = r.next().unwrap().parse::<i32>().unwrap();
            let cz = r.next().unwrap().parse::<i32>().unwrap();
            let expected_rng = r.next().unwrap().parse::<i32>().unwrap();
            let (x0, z0) = (cx * 16 + 8, cz * 16 + 8);
            let clip = Box3::new(x0, 1, z0, x0 + 15, 255, z0 + 15);
            let mut load = |x, z| {
                if raw {
                    if let Some(ng) = &ng {
                        ng.generate_raw_chunk(x, z)
                    } else {
                        ov.generate_raw_chunk(x, z)
                    }
                } else {
                    column(kind, x, z)
                }
            };
            let mut col = load(cx, cz);
            let mut p = Placement {
                chunk: &mut col,
                window: None,
                first: None,
                neighbors: Vec::new(),
                containers: Vec::new(),
                load: &mut load,
                clip,
                bounds: clip,
                dir: 0,
                rng: MapSeed::new(seed).population(cx, cz),
            };
            let mut expected = (0..256 * 128)
                .map(|i| {
                    if raw {
                        p.read(x0 + (i & 15), i >> 8, z0 + ((i >> 4) & 15))
                    } else {
                        flat(kind, (i >> 8) as usize)
                    }
                })
                .collect::<Vec<_>>();
            if let Some(f) = &fortress {
                f.draw(&mut p);
            }
            if let Some(m) = &monument {
                m.draw(&mut p, 63);
            }
            if let Some(f) = temple {
                f.draw(&mut p);
            }
            if let Some(layout) = &sh {
                layout.draw(&mut p);
            }
            if let Some(layout) = &mut mine {
                layout.draw(&mut p);
            }
            for c in std::mem::take(&mut p.containers) {
                use std::fmt::Write;
                let [x, y, z] = c.position;
                if c.kind != LootTableKind::Mineshaft && !matches!(p.read(x, y, z) >> 4, 23 | 54) {
                    continue;
                }
                for item in c.items.iter().filter(|item| item.item_id == 403) {
                    let key = format!("{x},{y},{z},{}", item.slot);
                    let expected = expected_books
                        .remove(key.as_str())
                        .expect("Java book at slot");
                    writeln!(book_checks, "{} {key} {expected}", c.book_seed).unwrap();
                }
                if c.kind == LootTableKind::Mineshaft {
                    entities.push(inventory(c));
                } else {
                    containers.push(inventory(c));
                }
            }
            if p.rng.next_i32() != expected_rng {
                rngs += 1;
            }
            regions += 1;
            for entry in r {
                let (idx, state) = entry.split_once(',').unwrap();
                expected[idx.parse::<usize>().unwrap()] = state.parse().unwrap();
                count += 1;
            }
            for (i, want) in expected.into_iter().enumerate() {
                let i = i as i32;
                let (x, y, z) = (x0 + (i & 15), i >> 8, z0 + ((i >> 4) & 15));
                let got = p.read(x, y, z);
                if want != got {
                    if want >> 4 != got >> 4 {
                        types += 1;
                    } else {
                        metadata += 1;
                    }
                    if examples.len() < 4 {
                        examples.push((x, y, z, (want >> 4, want & 15), (got >> 4, got & 15)));
                    }
                }
            }
        }
        assert!(
            expected_books.is_empty(),
            "Missing enchanted books {header}"
        );
        containers.sort_unstable();
        expected_containers.sort_unstable();
        assert_eq!(containers, expected_containers, "inventory {header}");
        let container_count = containers.len();
        entities.sort_unstable();
        expected_entities.sort_unstable();
        assert_eq!(entities, expected_entities, "entity data {header}");
        let entity_count = entities.len();
        println!(
            "{header}: regions={regions} changed={count} wrong_type={types} wrong_meta={metadata} rng_windows={rngs} entities={entity_count} inventories={container_count} {examples:?}"
        );
        failures += types + metadata + rngs;
    }
    assert_eq!(failures, 0);
    std::fs::write(format!("{dir}/books-{file}"), book_checks).unwrap();
}
