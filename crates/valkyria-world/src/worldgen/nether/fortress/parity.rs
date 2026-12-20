use super::*;

#[test]
#[ignore = "set STRUCTURE_ORACLE_DIR to the directory containing range.txt from StructureOracle.java"]
fn compare_all_fortress_layouts() {
    let dir = std::env::var("STRUCTURE_ORACLE_DIR").unwrap();
    let data = std::fs::read_to_string(format!("{dir}/range.txt")).unwrap();
    let mut starts = data.lines().filter(|l| l.starts_with("fort "));
    let (mut checks, mut count, mut total) = (0, 0, 0);
    for range in data.lines().filter(|l| l.starts_with("range fort ")) {
        let mut numbers = range.split_whitespace().skip(2);
        let seed = numbers.next().unwrap().parse().unwrap();
        let [x0, z0, x1, z1] =
            std::array::from_fn(|_| numbers.next().unwrap().parse::<i32>().unwrap());
        let ng = NetherGenerator::new(seed);
        for x in x0..=x1 {
            for z in z0..=z1 {
                checks += 1;
                let Some(layout) = ng.fortress_layout(x, z) else {
                    continue;
                };
                count += 1;
                let line = starts.next().expect("additional fortress");
                let mut expected = line.split_whitespace();
                let header = expected.by_ref().take(4).collect::<Vec<_>>().join(" ");
                assert_eq!(header, format!("fort {seed} {x} {z}"));
                for (n, p) in layout.pieces.iter().enumerate() {
                    total += 1;
                    let b = p.bounds;
                    let actual = format!(
                        "{:?},{},{},{},{},{},{},{},{},{},{}",
                        p.kind,
                        b.x0,
                        b.y0,
                        b.z0,
                        b.x1,
                        b.y1,
                        b.z1,
                        p.dir ^ 2,
                        p.depth,
                        p.fill_seed,
                        u8::from(p.chest)
                    );
                    assert_eq!(Some(actual.as_str()), expected.next(), "{header} piece={n}");
                }
                assert_eq!(expected.next(), None, "{header} missing piece");
            }
        }
    }
    assert!(starts.next().is_none());
    println!("chunks={checks} fortresses={count} components={total}");
}
