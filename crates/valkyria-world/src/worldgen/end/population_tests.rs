use super::*;
use std::io::{BufReader, Read};

struct Scene(BufReader<std::fs::File>);
impl Scene {
    fn bytes<const N: usize>(&mut self) -> [u8; N] {
        let mut bytes = [0; N];
        self.0.read_exact(&mut bytes).unwrap();
        bytes
    }
    fn long(&mut self) -> i64 {
        i64::from_be_bytes(self.bytes())
    }
    fn int(&mut self) -> i32 {
        i32::from_be_bytes(self.bytes())
    }
    fn pose(&mut self) -> ([f64; 3], f32) {
        (
            std::array::from_fn(|_| f64::from_be_bytes(self.bytes())),
            f32::from_be_bytes(self.bytes()),
        )
    }
}

#[test]
#[ignore = "requires END_ORACLE from tools/parity/run_end_parity.ps1"]
fn end_population_java() {
    let path = std::env::var("END_ORACLE").unwrap();
    let mut scene = Scene(BufReader::new(std::fs::File::open(path).unwrap()));
    assert_eq!(scene.int(), 0x189e0001);
    let regions = scene.int();
    let (mut crystals, mut obsidian, mut caps, mut cells) = (0, 0u64, 0u64, 0u64);
    let (mut min, mut max) = (usize::MAX, 0);
    for _ in 0..regions {
        let seed = scene.long();
        let stream = scene.long();
        let mode = scene.int();
        let x0 = scene.int();
        let z0 = scene.int();
        let order = (0..169)
            .map(|_| (scene.int(), scene.int()))
            .collect::<Vec<_>>();
        let mut rng = WorldGenRng::new(stream);
        let mut end = EndGenerator::with_population(seed, &mut rng, order);
        if mode == 0 {
            let production = EndGenerator::new(seed);
            assert_eq!(
                production.spikes(),
                end.spikes(),
                "default order seed={seed}"
            );
            end = production;
        }
        let (dragon, yaw) = scene.pose();
        let expected = scene.int() as usize;
        assert_eq!(dragon, [0.0, 128.0, 0.0]);
        assert_eq!(
            expected,
            end.pillars().len(),
            "seed={seed} mode={mode} spike count"
        );
        assert_eq!(yaw, end.dragon_yaw(), "seed={seed} mode={mode} dragon yaw");
        for (index, &[x, z, r, top]) in end.pillars().iter().enumerate() {
            let (pos, rotation) = scene.pose();
            let generated = [f64::from(x) + 0.5, f64::from(top), f64::from(z) + 0.5];
            assert_eq!(
                pos, generated,
                "seed={seed} mode={mode} crystal={index} r={r}"
            );
            assert_eq!(
                rotation,
                end.crystal_yaws()[index],
                "seed={seed} mode={mode} crystal yaw={index}"
            );
        }
        assert_eq!(
            scene.long(),
            rng.next_long(),
            "seed={seed} mode={mode} post-population RNG"
        );
        min = min.min(expected);
        max = max.max(expected);
        crystals += expected;
        for cz in z0..z0 + 14 {
            for cx in x0..x0 + 14 {
                let col = end.generate_populated_chunk(cx, cz);
                for z in 0..16 {
                    for x in 0..16 {
                        let mut reference = [0u16; 128];
                        loop {
                            let start = scene.bytes::<1>()[0];
                            if start == 255 {
                                break;
                            }
                            let stop = scene.bytes::<1>()[0];
                            let state = u16::from_be_bytes(scene.bytes());
                            reference[start as usize..stop as usize].fill(state);
                        }
                        for (y, state) in reference.into_iter().enumerate() {
                            let actual = col.get_block(x, y, z);
                            assert_eq!(
                                state,
                                actual,
                                "seed={seed} mode={mode} world=({}, {y}, {})",
                                cx * 16 + x as i32,
                                cz * 16 + z as i32
                            );
                            if state == gen_blocks::OBSIDIAN {
                                obsidian += 1;
                            }
                            if state == gen_blocks::BEDROCK {
                                caps += 1;
                            }
                            cells += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(scene.0.read(&mut [0u8]).unwrap(), 0);
    println!(
        "regions={regions} populated_chunks={} checked_chunks={} checked_cells={cells} crystals={crystals} pillar_range={min}..{max} obsidian={obsidian} bedrock={caps}",
        regions * 169,
        regions * 196
    );
}

#[test]
fn end_population_uses_shared_random_without_extra_spikes() {
    // Direct EndOracle fixture. Seven accepted spikes, in population order.
    let end = EndGenerator::new(-1_213_094_600_922_508_022);
    let positions: Vec<_> = end
        .pillars()
        .iter()
        .map(|&[x, z, _, y]| [x, y, z])
        .collect();
    assert_eq!(
        positions,
        [
            [-58, 98, -51],
            [1, 90, -41],
            [-7, 88, -28],
            [20, 85, -34],
            [-79, 75, 6],
            [47, 74, 47],
            [36, 67, 62]
        ]
    );
    assert_eq!(end.dragon_yaw(), 243.16214);
    assert_eq!(end.crystal_yaws()[0], 315.90735);
    // A different traversal of exactly the same 169 chunks changes the draws.
    let mut rng = WorldGenRng::new(0);
    let order = (-6..=6).rev().flat_map(|x| (-6..=6).map(move |z| (x, z)));
    let reverse = EndGenerator::with_population(0, &mut rng, order);
    assert_eq!(reverse.pillars().len(), 15);
    assert_eq!(reverse.dragon_yaw(), 281.55817);
    let normal = EndGenerator::new(0);
    assert_eq!(normal.pillars().len(), 13);
    assert_eq!(normal.dragon_yaw(), 256.32687);
}
