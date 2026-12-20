//! Ordered population for a finite rectangle. Previous windows have already
//! modified the input columns when a later feature checks for space.
use super::*;
use std::ops::Range;

impl OverworldGenerator {
    /// Generate a fresh rectangle of overworld chunks, increasing Z then X.
    /// Both ranges use chunk coordinates, excluding the upper endpoint.
    /// Only two rows plus a one-chunk border must be resident. This order
    /// makes cross-window effects reproducible for batch generation. Streaming
    /// callers that need independent requests can use `generate_chunk`.
    pub fn generate_region(&self, x: Range<i32>, z: Range<i32>, visit: impl FnMut(ChunkColumn)) {
        self.walk_region(x, z, visit, |_, _, _| {});
    }

    fn walk_region(
        &self,
        x: Range<i32>,
        z: Range<i32>,
        mut visit: impl FnMut(ChunkColumn),
        mut trace: impl FnMut(i32, i32, &Features),
    ) {
        if x.is_empty() || z.is_empty() {
            return;
        }
        let (left, top) = (x.start, z.start);
        let width = (x.end - left + 2) as usize;
        let row = |cz| {
            (left - 1..=x.end)
                .map(|cx| Arc::new(self.initial_column(cx, cz)))
                .collect::<Vec<_>>()
        };
        let mut upper = row(top - 1);
        let mut decorators = [DecoratorState::default(); 256];
        let mut lights = vec![None; width];
        for pz in top - 1..z.end {
            let mut lower = row(pz + 1);
            let (mut northwest, mut west) = (None, None);
            for px in left - 1..x.end {
                let i = (px - left + 1) as usize;
                let mut patch = Patch::new(
                    self,
                    [
                        upper[i].clone(),
                        upper[i + 1].clone(),
                        lower[i].clone(),
                        lower[i + 1].clone(),
                    ],
                );
                let north = lights[i].take();
                patch.sky_history.previous =
                    [northwest, north.clone(), lights[i + 1].clone(), west];
                northwest = north;
                let biome = patch.input[3].chunk.biomes[0] as usize;
                patch.decorator = decorators[biome];
                patch.first = Some((left - 1, top - 1));
                patch.loaded = [
                    (left - 1 - px) * 16,
                    (top - 1 - pz) * 16,
                    (x.end - px) * 16 + 15,
                    (z.end - pz) * 16 + 15,
                ];
                let plan = patch.populate(Pass::Complete);
                trace(px, pz, &plan);
                west = plan.light_edits.clone();
                lights[i] = west.clone();
                decorators[biome] = plan.decorator;
                // No other owner remains once populate() releases its inputs.
                for (offset, cols) in [(0, &mut upper), (2, &mut lower)] {
                    for j in 0..=1 {
                        let col = Arc::get_mut(&mut cols[i + j]).expect("exclusive batch column");
                        plan.apply(&mut col.chunk, offset + j);
                    }
                }
            }
            if pz >= top {
                for col in upper.into_iter().skip(1).take(width - 2) {
                    let mut chunk = Arc::into_inner(col)
                        .expect("exclusive completed column")
                        .chunk;
                    Self::finish_column(&mut chunk);
                    visit(chunk);
                }
            }
            upper = lower;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufWriter, Write};

    #[test]
    fn desert_region_matches_all_64_java_columns() {
        // RegionOracle, fresh 1.8.9 world, structures enabled. Fold all 256
        // biome bytes and 65536 big-endian states per column (Y, Z, X).
        let generator = OverworldGenerator::new(2026189);
        let mut signature = 0xcbf29ce484222325u64;
        let mut count = 0;
        generator.generate_region(-61..-53, -152..-144, |col| {
            assert_eq!((col.pos.x, col.pos.z), (-61 + count % 8, -152 + count / 8));
            count += 1;
            let mut add = |byte: u8| {
                signature = (signature ^ u64::from(byte)).wrapping_mul(0x100000001b3);
            };
            for b in col.biomes {
                add(b);
            }
            for y in 0..256 {
                for z in 0..16 {
                    for x in 0..16 {
                        let [a, b] = col.get_block(x, y, z).to_be_bytes();
                        add(a);
                        add(b);
                    }
                }
            }
        });
        assert_eq!(count, 64);
        assert_eq!(signature, 0x7a03a7e0a1929303);
    }

    #[test]
    #[ignore = "measures the public region and streaming entry points, including initial lighting"]
    fn bench_chunk_delivery() {
        use std::{hint::black_box, thread, time::Instant};
        for (seed, x, z) in [(0, -8, -8), (2026189, 182, 2), (123456789, 5, 21)] {
            let g = OverworldGenerator::new(seed);
            let start = Instant::now();
            let count = 16 * 16;
            g.generate_region(x..x + 16, z..z + 16, |c| {
                black_box(c);
            });
            let batch = start.elapsed();
            let mut durations = vec![];
            for workers in [1, 8] {
                let g = OverworldGenerator::new(seed);
                let start = Instant::now();
                thread::scope(|scope| {
                    for k in 0..workers {
                        let g = &g;
                        scope.spawn(move || {
                            for i in (k..count).step_by(workers) {
                                black_box(
                                    g.generate_chunk(x + (i % 16) as i32, z + (i / 16) as i32),
                                );
                            }
                        });
                    }
                });
                durations.push(start.elapsed());
            }
            println!(
                "seed {seed} chunks {count} ordered {batch:?} stream_one {:?} stream_eight {:?}",
                durations[0], durations[1]
            );
        }
    }

    #[test]
    #[ignore = "tools/parity/check_regions.py supplies region cases and output directory"]
    fn record_ordered_regions() {
        let dir = std::path::PathBuf::from(std::env::var_os("REGION_OUTPUT").unwrap());
        let cases = std::fs::read_to_string(std::env::var_os("REGION_CASES").unwrap()).unwrap();
        let mut trace =
            BufWriter::new(std::fs::File::create(dir.join("rust-windows.txt")).unwrap());
        let mut out = BufWriter::new(std::fs::File::create(dir.join("ordered.bin")).unwrap());
        for line in cases.lines() {
            let mut parts = line.split_whitespace();
            let seed = parts.next().unwrap().parse::<i64>().unwrap();
            let [left, top, nx, nz, structures] =
                std::array::from_fn(|_| parts.next().unwrap().parse::<i32>().unwrap());
            assert!((1..=128).contains(&nx) && (1..=128).contains(&nz));
            let g = OverworldGenerator::new_with_options(
                seed,
                crate::worldgen::OverworldWorldType::Default,
                "",
                structures != 0,
            );
            let mut count = 0;
            g.walk_region(
                left..left + nx,
                top..top + nz,
                |col| {
                    assert_eq!(
                        (col.pos.x, col.pos.z),
                        (left + count % nx, top + count / nx)
                    );
                    count += 1;
                    out.write_all(&col.biomes).unwrap();
                    for section in col.sections {
                        if let Some(sec) = section {
                            for state in sec.states.iter() {
                                out.write_all(&state.to_be_bytes()).unwrap();
                            }
                        } else {
                            out.write_all(&[0; 8192]).unwrap();
                        }
                    }
                },
                |px, pz, plan| {
                    let start = plan.before_decor.0.raw_state();
                    let village = i32::from(plan.before_decor.1);
                    writeln!(
                        trace,
                        "{seed} {px} {pz} {structures} {village} {start} {} {}",
                        plan.rng.raw_state(),
                        plan.biome
                    )
                    .unwrap();
                },
            );
            assert_eq!(count, nx * nz);
        }
        out.flush().unwrap();
        trace.flush().unwrap();
    }
}
