//! StructureOracle.java emits one range header and one line per accepted start.
use super::{OverworldGenerator, monument::Monument, scattered::Feature};

#[test]
#[ignore = "set STRUCTURE_ORACLE_DIR to the directory containing range.txt from StructureOracle.java"]
fn compare_all_temples_and_monuments() {
    let path = std::env::var("STRUCTURE_ORACLE_DIR").unwrap();
    let data = std::fs::read_to_string(format!("{path}/range.txt")).unwrap();
    for kind in ["temple", "monument"] {
        let mut starts = data.lines().filter(|l| l.starts_with(kind));
        let (mut checks, mut count) = (0, 0);
        for range in data
            .lines()
            .filter(|l| l.starts_with(&format!("range {kind} ")))
        {
            let mut numbers = range.split_whitespace().skip(2);
            let seed = numbers.next().unwrap().parse().unwrap();
            let [x0, z0, x1, z1] =
                std::array::from_fn(|_| numbers.next().unwrap().parse::<i32>().unwrap());
            let ov = OverworldGenerator::new(seed);
            let mut actual = Vec::new();
            for gx in x0 >> 5..=x1 >> 5 {
                for gz in z0 >> 5..=z1 >> 5 {
                    checks += 1;
                    if kind == "temple" {
                        let (x, z) = ov.scattered_feature_chunk_coords(gx, gz);
                        if let Some(f) =
                            Feature::new(seed, x, z, ov.select_biome(x * 16 + 8, z * 16 + 8))
                        {
                            let (name, b, dir) = f.descriptor();
                            actual.push((
                                x,
                                z,
                                format!(
                                    "{name},{},{},{},{},{},{},{},0,0,0",
                                    b.x0,
                                    b.y0,
                                    b.z0,
                                    b.x1,
                                    b.y1,
                                    b.z1,
                                    dir ^ 2
                                ),
                            ));
                        }
                    } else if let Some([wx, _, wz]) = ov.ocean_monument_in_cell(gx, gz) {
                        let (x, z) = (wx >> 4, wz >> 4);
                        let m = Monument::new(seed, x, z);
                        let (dir, b) = (m.dir, m.bounds);
                        actual.push((
                            x,
                            z,
                            format!(
                                "MonumentBuilding,{},{},{},{},{},{},{},0,0,0",
                                b.x0,
                                b.y0,
                                b.z0,
                                b.x1,
                                b.y1,
                                b.z1,
                                dir ^ 2
                            ),
                        ));
                    }
                }
            }
            actual.sort_unstable();
            for (x, z, desc) in actual {
                if (x0..=x1).contains(&x) && (z0..=z1).contains(&z) {
                    count += 1;
                    assert_eq!(
                        starts.next(),
                        Some(format!("{kind} {seed} {x} {z} {desc}").as_str())
                    );
                }
            }
        }
        assert!(starts.next().is_none());
        println!("{kind} cells={checks} starts={count}");
    }
}
