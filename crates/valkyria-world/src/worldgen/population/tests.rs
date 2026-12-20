use super::*;
use std::io::{BufReader, Read};

impl OverworldGenerator {
    /// Tile the synthetic test terrain into the four input columns. Keep
    /// the +8 split, including canopy writes crossing a storage boundary.
    pub(in crate::worldgen) fn decorate_chunk(
        &self,
        cx: i32,
        cz: i32,
        chunk: &mut ChunkColumn,
        _protected: bool,
    ) {
        let map = super::super::overworld_structures::geometry::MapSeed::new(self.seed);
        let mut rng = map.population(cx, cz);
        let biome = chunk.biomes[136];
        let mut input = Arc::new(BaseColumn {
            chunk: std::mem::replace(chunk, ChunkColumn::new(chunk.pos)),
            start: rng,
        });
        *chunk = input.copy_without_light();
        for pz in cz - 1..=cz {
            for px in cx - 1..=cx {
                Arc::get_mut(&mut input).unwrap().chunk.pos = valkyria_core::ChunkPos::new(px, pz);
                let mut patch = Patch::new(self, std::array::from_fn(|_| input.clone()));
                rng = map.population(px, pz);
                patch.biome_features(&mut rng, biome);
                patch.ore_pass(&mut rng, false);
                patch.post_ores(&mut rng, biome);
                patch.extras(&mut rng, biome);
                patch
                    .finish(rng)
                    .apply(chunk, ((cx - px) + 2 * (cz - pz)) as usize);
            }
        }
    }

    pub(in crate::worldgen) fn freeze_exposed_surface(
        &self,
        _cx: i32,
        _cz: i32,
        chunk: &mut ChunkColumn,
    ) {
        self.apply_test_feature(chunk, |patch| {
            patch.precipitation();
            true
        });
    }

    pub(in crate::worldgen) fn place_desert_well(
        chunk: &mut ChunkColumn,
        x: usize,
        z: usize,
    ) -> bool {
        Self::new(0).apply_test_feature(chunk, |patch| patch.desert_well(x as i32, z as i32))
    }

    pub(in crate::worldgen) fn test_taiga_boulders(
        chunk: &mut ChunkColumn,
        rng: &mut WorldGenRng,
    ) -> bool {
        Self::new(0).apply_test_feature(chunk, |patch| {
            patch.taiga_boulders(rng);
            !patch.edits.is_empty()
        })
    }

    pub(super) fn apply_test_feature(
        &self,
        chunk: &mut ChunkColumn,
        draw: impl FnOnce(&mut Patch<'_>) -> bool,
    ) -> bool {
        let mut world = Patch::empty(self);
        std::mem::swap(&mut Arc::get_mut(&mut world.input[0]).unwrap().chunk, chunk);
        world.ceiling = world.input[0]
            .chunk
            .sections
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |i| ((i + 1) * 16) as i32);
        let success = draw(&mut world);
        std::mem::swap(&mut Arc::get_mut(&mut world.input[0]).unwrap().chunk, chunk);
        world.finish(WorldGenRng::new(0)).apply(chunk, 0);
        success
    }

    pub(in crate::worldgen) fn place_lake(
        &self,
        cx: i32,
        cz: i32,
        chunk: &mut ChunkColumn,
        rng: &mut WorldGenRng,
        liquid: u16,
        y: i32,
    ) -> bool {
        assert_eq!((cx, cz), (chunk.pos.x, chunk.pos.z));
        self.apply_test_feature(chunk, |w| w.lake(rng, 0, y, 0, liquid))
    }

    pub(in crate::worldgen) fn test_dungeon(
        &self,
        chunk: &mut ChunkColumn,
        rng: &mut WorldGenRng,
        [x, y, z]: [i32; 3],
    ) -> bool {
        self.apply_test_feature(chunk, |w| w.dungeon(rng, x, y, z))
    }
}

fn read_i32(reader: &mut impl Read) -> i32 {
    let mut b = [0; 4];
    reader.read_exact(&mut b).unwrap();
    i32::from_be_bytes(b)
}

#[test]
#[ignore = "tools/parity/check_population.py provides PopulationOracle data"]
fn population_server_parity() {
    let mut reader = BufReader::new(
        std::fs::File::open(std::env::var_os("POPULATION_REF").expect("POPULATION_REF")).unwrap(),
    );
    let pass = match std::env::var("POPULATION_MODE").as_deref() {
        Ok("common") => Pass::Common,
        Ok("natural") => Pass::Natural,
        Ok("decorated") => Pass::Decorated,
        Ok("complete") => Pass::Complete,
        _ => panic!("POPULATION_MODE"),
    };
    let count = read_i32(&mut reader);
    assert!(count > 0);
    let mut last = None;
    let mut generator = None;
    let (mut diffs, mut rng_errors, mut chest_errors, mut spawner_errors, mut failures) =
        (0u64, 0, 0, 0, 0);
    let (mut rooms, mut slots, mut wet, mut hot) = (0, 0, 0, 0);
    let mut types = std::collections::BTreeMap::new();
    let mut by_biome = std::collections::BTreeMap::new();
    for _ in 0..count {
        let mut b = [0; 8];
        reader.read_exact(&mut b).unwrap();
        let seed = i64::from_be_bytes(b);
        let [px, pz, next] = std::array::from_fn(|_| read_i32(&mut reader));
        if last != Some(seed) {
            generator = Some(OverworldGenerator::new_with_options(
                seed,
                super::super::OverworldWorldType::Default,
                "",
                false,
            ));
            last = Some(seed);
        }
        let g = generator.as_ref().unwrap();
        let biome = g.before_population(px + 1, pz + 1).chunk.biomes[0];
        let cols =
            std::array::from_fn(|i| g.before_population(px + (i & 1) as i32, pz + (i >> 1) as i32));
        let data = Patch::new(g, cols).populate(pass);
        let old_diffs = diffs;
        let mut bad_rng = false;
        let mut first = None;
        wet += i32::from(
            data.pieces
                .iter()
                .flatten()
                .any(|&(_, s)| s == gen_blocks::WATER),
        );
        hot += i32::from(
            data.pieces
                .iter()
                .flatten()
                .any(|&(_, s)| s == gen_blocks::LAVA),
        );
        for part in 0..4 {
            let (cx, cz) = (px + (part & 1) as i32, pz + (part >> 1) as i32);
            let mut chunk = g.before_population(cx, cz).copy_without_light();
            data.apply(&mut chunk, part);
            let mut rng = data.rng;
            bad_rng |= rng.next_i32() != next;
            let mut i = 0;
            while i < 65536 {
                let mut pair = [0; 4];
                reader.read_exact(&mut pair).unwrap();
                let n = 1 + u16::from_be_bytes([pair[0], pair[1]]) as usize;
                let want = u16::from_be_bytes([pair[2], pair[3]]);
                assert!(i + n <= 65536);
                for k in i..i + n {
                    let (u, y, w) = (k & 15, k >> 8, (k >> 4) & 15);
                    let got = chunk.get_block(u, y, w);
                    if got != want {
                        diffs += 1;
                        let pair_count = types.entry((want, got)).or_insert(0u64);
                        if *pair_count < 4 {
                            println!(
                                "difference {seed} {px} {pz} biome {biome} Java {want} Rust {got} pos {} {y} {}",
                                cx * 16 + u as i32,
                                cz * 16 + w as i32
                            );
                        }
                        *pair_count += 1;
                        first.get_or_insert((cx * 16 + u as i32, y, cz * 16 + w as i32, want, got));
                    }
                }
                i += n;
            }
        }
        let mut spawners = vec![];
        for _ in 0..read_i32(&mut reader) {
            spawners.push(std::array::from_fn::<_, 4, _>(|_| read_i32(&mut reader)));
        }
        let mut actual: Vec<_> = data
            .spawners
            .iter()
            .map(|&([x, y, z], id)| {
                [
                    x,
                    y,
                    z,
                    match id {
                        "Skeleton" => 0,
                        "Zombie" => 1,
                        "Spider" => 2,
                        _ => -1,
                    },
                ]
            })
            .collect();
        rooms += spawners.len();
        spawners.sort_unstable();
        actual.sort_unstable();
        let mut chests = vec![];
        for _ in 0..read_i32(&mut reader) {
            chests.push(std::array::from_fn::<_, 7, _>(|_| read_i32(&mut reader)));
        }
        let mut inventory = vec![];
        for ([x, y, z], loot, _) in &data.chests {
            for item in loot {
                inventory.push([
                    *x,
                    *y,
                    *z,
                    item.slot as i32,
                    item.item_id as i32,
                    item.count as i32,
                    item.damage as i32,
                ]);
            }
        }
        slots += chests.len();
        inventory.sort_unstable();
        chests.sort_unstable();
        rng_errors += i32::from(bad_rng);
        spawner_errors += i32::from(spawners != actual);
        chest_errors += i32::from(chests != inventory);
        if diffs != old_diffs || bad_rng || spawners != actual || chests != inventory {
            if failures < 24 {
                println!(
                    "seed {seed} window {px} {pz} biome {biome} rng_mismatch {bad_rng} count {} first (x,y,z,Java,Rust) {first:?}",
                    diffs - old_diffs
                );
                if spawners != actual {
                    println!("spawners {spawners:?} {actual:?}");
                }
                if chests != inventory {
                    println!("chests {chests:?} {inventory:?}");
                }
            }
            *by_biome.entry(biome).or_insert(0) += 1;
            failures += 1;
        }
    }
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    let mut pairs: Vec<_> = types.into_iter().collect();
    pairs.sort_by_key(|e| std::cmp::Reverse(e.1));
    println!(
        "windows {count} blocks {} dungeon_spawners {rooms} slots {slots} water_windows {wet} lava_windows {hot}",
        count as u64 * 4 * 65536
    );
    println!(
        "failed_windows {failures} different_blocks {diffs} rng_errors {rng_errors} spawner_errors {spawner_errors} chest_errors {chest_errors} top {:?}",
        &pairs[..pairs.len().min(20)]
    );
    println!("differences by biome {by_biome:?}");
    assert_eq!(failures, 0);
}
