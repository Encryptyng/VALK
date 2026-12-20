//! Candidate veins for one Java population stream. The ore predicate
//! only accepts stone (including all its variants). Consequently the
//! final replacement at an eligible location depends on the stream, not
//! on any blocks in adjacent cells.
use super::*;

pub(super) struct Veins {
    start: WorldGenRng,
    end: WorldGenRng,
    top: i32,
    parts: [Vec<(u16, u16)>; 4],
}

impl Veins {
    fn build(g: &OverworldGenerator, x: i32, z: i32, start: WorldGenRng, top: i32) -> Self {
        let mut end = start;
        let sections = ((top + 15) >> 4).clamp(1, 16) as usize;
        let mut scratch = ChunkColumn::new(valkyria_core::ChunkPos::new(x, z));
        for section in &mut scratch.sections[..sections] {
            *section = Some(ChunkSection::new_empty());
        }
        let parts = std::array::from_fn(|i| {
            scratch.pos = valkyria_core::ChunkPos::new(x + (i & 1) as i32, z + (i >> 1) as i32);
            for section in scratch.sections.iter_mut().flatten() {
                section.states.fill(gen_blocks::STONE);
                section.non_air_count = 4096;
            }
            end = start;
            g.generate_ores_at(&mut scratch, &mut end, x, z);
            let mut cells = Vec::new();
            for (sy, section) in scratch.sections.iter().flatten().enumerate() {
                for (line, row) in section.states.chunks_exact(16).enumerate() {
                    if row == [gen_blocks::STONE; 16] {
                        continue;
                    }
                    for (k, &state) in row.iter().enumerate() {
                        if state != gen_blocks::STONE {
                            cells.push((((sy << 12) | (line << 4) | k) as u16, state));
                        }
                    }
                }
            }
            cells
        });
        Self {
            start,
            end,
            top: (sections * 16) as i32,
            parts,
        }
    }
}
impl Patch<'_> {
    pub(super) fn try_veins(&mut self, cols: &mut [ChunkColumn; 4], rng: &mut WorldGenRng) -> bool {
        let pos = self.input[0].chunk.pos;
        let (x, z) = (pos.x, pos.z);
        let plan = Queue::load(&self.g.population.veins, (x, z), || {
            Veins::build(self.g, x, z, *rng, self.ceiling.max(96))
        });
        // A previous lake or a different structure can shift this window.
        // In that case the caller reruns WorldGenMinable on the live inputs.
        if *rng != plan.start || self.ceiling > plan.top {
            return false;
        }
        *rng = plan.end;
        for (i, col) in cols.iter_mut().enumerate() {
            let (dx, dz) = ((i & 1) * 16, (i >> 1) * 16);
            let changes = &mut self.ore_changes[i];
            changes.reserve(plan.parts[i].len());
            for &(index, new) in &plan.parts[i] {
                let key = index as usize;
                let Some(sec) = col.sections[key >> 12].as_mut() else {
                    continue;
                };
                let old = &mut sec.states[key & 4095];
                if *old >> 4 != 1 || *old == new {
                    continue;
                }
                *old = new;
                let xz = ((dz + ((key >> 4) & 15)) << 5) | (dx + (key & 15));
                if self.touched[xz] & (1 << (key >> 12)) == 0
                    || !self.edits.contains_key(&((((key >> 8) << 10) | xz) as u32))
                {
                    changes.push((index, new));
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worldgen::OverworldWorldType;

    #[test]
    fn cached_veins_match_live_terrain_and_preserve_random_stream() {
        for (seed, x, z) in [
            (0, 13, -16),
            (-448103281, 27062, -72554),
            (i64::MAX, -1523220, 1551219),
        ] {
            let g =
                OverworldGenerator::new_with_options(seed, OverworldWorldType::Default, "", false);
            let input = std::array::from_fn(|i| {
                g.before_population(x + (i & 1) as i32, z + (i >> 1) as i32)
            });
            for attempt in 0..4 {
                let mut live = Patch::new(&g, input.clone());
                let mut cached = Patch::new(&g, input.clone());
                cached.streaming = true;
                for patch in [&mut live, &mut cached] {
                    if attempt != 0 {
                        for i in 0..32 {
                            patch.set(i, 23, 16, gen_blocks::DIRT);
                            patch.set(16, 40, i, gen_blocks::GRANITE);
                            patch.set(i, 18, 19, gen_blocks::AIR);
                        }
                    }
                    // Newly added stone above the cached vertical extent.
                    if attempt == 2 {
                        patch.set(15, 225, 16, gen_blocks::STONE);
                    }
                }
                let mut a = if attempt == 3 {
                    WorldGenRng::new(1711)
                } else {
                    input[0].start
                };
                let mut b = a;
                for hills in [false, true] {
                    live.ore_pass(&mut a, hills);
                    cached.ore_pass(&mut b, hills);
                    assert_eq!(a, b);
                    assert_eq!(live.edits, cached.edits);
                    assert_eq!(live.ore_changes, cached.ore_changes);
                    for (left, right) in live
                        .after_ores
                        .as_ref()
                        .unwrap()
                        .iter()
                        .zip(cached.after_ores.as_ref().unwrap().iter())
                    {
                        for (a, b) in left.sections.iter().zip(&right.sections) {
                            assert!(a.as_ref().map(|s| &s.states) == b.as_ref().map(|s| &s.states));
                        }
                    }
                }
            }
        }
    }
}
