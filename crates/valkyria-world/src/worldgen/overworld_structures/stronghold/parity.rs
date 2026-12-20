//! Fixtures from tools/parity/StructureOracle.java against server-mcp.jar.
use super::*;
use std::fmt::Write;

fn describe(ov: &OverworldGenerator, index: usize) -> String {
    let (x, z) = ov.strongholds[index];
    let mut line = format!("stronghold {} {} {}", ov.seed, x >> 4, z >> 4);
    let layout = ov.build_stronghold_layout(index);
    for p in layout.pieces {
        let kind = match p.kind {
            Start => "Stairs2",
            SpiralStairs => "Stairs",
            StraightCorridor => "Straight",
            LeftTurn => "LeftTurn",
            StairsDown => "StairsStraight",
            RoomCrossing => "RoomCrossing",
            Crossing => "Crossing",
            ChestCorridor => "ChestCorridor",
            Prison => "Prison",
            Library => "Library",
            EndPortalRoom => "PortalRoom",
            ShortCorridor => "Corridor",
        };
        let door = match p.door {
            Door::Opening => "OPENING",
            Door::Wood => "WOOD_DOOR",
            Door::Iron => "IRON_DOOR",
            Door::Grates => "GRATES",
        };
        let b = p.bounds;
        write!(
            line,
            " {kind},{},{},{},{},{},{},{},{},{door},{}",
            b.x0,
            b.y0,
            b.z0,
            b.x1,
            b.y1,
            b.z1,
            p.dir ^ 2,
            p.depth,
            p.variant
        )
        .unwrap();
    }
    line
}

#[test]
fn java_layouts_include_all_bounds_directions_doors_and_branches() {
    for (seed, checksums) in [
        (
            2026189,
            [0xfb96f5ef040c6e34, 0xc25d4264ce3903a9, 0x0dc9ef54735b8ffa],
        ),
        (
            1337189,
            [0x5d3c371cbdc84e03, 0x2d3e2e014e3c3705, 0xc11c763ba0ec4495],
        ),
        (
            9876543,
            [0x7de274976aefc093, 0x2447f587d90540f4, 0x4d3daec74eb48a65],
        ),
    ] {
        let ov = OverworldGenerator::new(seed);
        for (index, expected) in checksums.into_iter().enumerate() {
            let hash = describe(&ov, index)
                .bytes()
                .fold(0xcbf29ce484222325u64, |h, c| {
                    (h ^ c as u64).wrapping_mul(0x100000001b3)
                });
            assert_eq!(hash, expected, "seed={seed} index={index}");
        }
    }
}

#[test]
#[ignore = "set STRUCTURE_ORACLE_DIR to the directory containing sh.txt from StructureOracle.java"]
fn compare_all_stronghold_layouts() {
    let dir = std::env::var("STRUCTURE_ORACLE_DIR").unwrap();
    let data = std::fs::read_to_string(format!("{dir}/sh.txt")).unwrap();
    let mut count = 0;
    for (row, line) in data.lines().enumerate() {
        let seed = line.split_whitespace().nth(1).unwrap().parse().unwrap();
        let ov = OverworldGenerator::new(seed);
        let got = describe(&ov, row % 3);
        if got != line {
            let mut a = got.split_whitespace();
            let mut b = line.split_whitespace();
            for i in 0.. {
                let (actual, expected) = (a.next(), b.next());
                assert_eq!(actual, expected, "seed={seed} index={} token={i}", row % 3);
                if actual.is_none() {
                    break;
                }
            }
        }
        count += line.split_whitespace().count() - 4;
    }
    println!("strongholds={} components={count}", data.lines().count());
}
