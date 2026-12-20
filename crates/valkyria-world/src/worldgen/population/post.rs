//! Operations in BiomeDecorator after the biome's own pre-decoration.
use super::*;

const ADJACENT: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];

impl Patch<'_> {
    /// Subsequent features must see new dirt/gravel and the three stone
    /// variants. Save only conditional stone replacements for other chunks.
    pub(super) fn ore_pass(&mut self, rng: &mut WorldGenRng, hills: bool) {
        let origin = self.input[0].chunk.pos;
        let mut cols = self.after_ores.take().unwrap_or_else(|| {
            Box::new(std::array::from_fn::<_, 4, _>(|i| {
                self.input[i].copy_without_light()
            }))
        });
        for (&key, &state) in &self.edits {
            let (x, y, z) = (key & 31, key >> 10, (key >> 5) & 31);
            let col = ((x >> 4) + 2 * (z >> 4)) as usize;
            cols[col].set_block((x & 15) as usize, y as usize, (z & 15) as usize, state);
        }
        if hills || !self.streaming || !self.try_veins(&mut cols, rng) {
            let start = *rng;
            for (i, col) in cols.iter_mut().enumerate() {
                *rng = start;
                if hills {
                    OverworldGenerator::hills_ores_at(col, rng, origin.x, origin.z);
                    self.ore_changes[i].clear();
                } else {
                    self.g.generate_ores_at(col, rng, origin.x, origin.z);
                }
                let base = &self.input[i].chunk;
                let (dx, dz) = ((i & 1) << 4, (i >> 1) << 4);
                let changes = &mut self.ore_changes[i];
                for (sy, section) in col.sections.iter().enumerate() {
                    let Some(sec) = section else {
                        continue;
                    };
                    let Some(old) = base.sections[sy].as_ref() else {
                        continue;
                    };
                    if old.states == sec.states {
                        continue;
                    }
                    let mut offset = sy << 12;
                    for (prior, after) in
                        old.states.chunks_exact(16).zip(sec.states.chunks_exact(16))
                    {
                        if prior != after {
                            for k in 0..16 {
                                if prior[k] != after[k] && prior[k] >> 4 == 1 {
                                    let index = offset + k;
                                    let xz = ((dz + ((index >> 4) & 15)) << 5) | (dx + k);
                                    if self.touched[xz] & (1 << sy) == 0
                                        || !self
                                            .edits
                                            .contains_key(&((((index >> 8) << 10) | xz) as u32))
                                    {
                                        changes.push((index as u16, after[k]));
                                    }
                                }
                            }
                        }
                        offset += 16;
                    }
                }
            }
        }
        // A lava rim can replace dirt with stone, then a dirt vein can
        // restore the original state. That is still an explicit edit.
        for (&key, value) in &mut self.edits {
            let (x, y, z) = (key & 31, key >> 10, (key >> 5) & 31);
            *value = cols[((x >> 4) + 2 * (z >> 4)) as usize].get_block(
                (x & 15) as usize,
                y as usize,
                (z & 15) as usize,
            );
        }
        self.after_ores = Some(cols);
    }

    pub(super) fn post_ores(&mut self, rng: &mut WorldGenRng, biome: u8) {
        self.disks(rng, biome);
        self.trees(rng, biome);
        self.flora(rng, biome);
        self.springs(rng);
    }

    fn block_top(&self, x: i32, z: i32) -> i32 {
        (0..self.ceiling)
            .rev()
            .find(|&y| {
                let s = self.get(x, y, z);
                crate::interactions::is_material_blocks_movement(s) && !matches!(s >> 4, 18 | 161)
            })
            .map_or(-1, |y| y + 1)
    }

    fn disks(&mut self, rng: &mut WorldGenRng, biome: u8) {
        // Swampland mutations use their base biome's decorator.
        let swamp = matches!(biome, biomes::SWAMPLAND | biomes::SWAMPLAND_M);
        if !swamp {
            for _ in 0..3 {
                self.disk(rng, gen_blocks::SAND, 7, 2);
            }
        }
        self.disk(rng, gen_blocks::CLAY, 4, 1);
        if !swamp {
            self.disk(rng, gen_blocks::GRAVEL, 6, 2);
        }
    }

    fn disk(&mut self, rng: &mut WorldGenRng, kind: u16, limit: i32, depth: i32) {
        let (x, z) = (rng.next_int(16) + 8, rng.next_int(16) + 8);
        let y = self.block_top(x, z);
        if !matches!(self.get(x, y, z) >> 4, 8 | 9) {
            return;
        }
        let r = rng.next_int(limit - 2) + 2;
        let other = if kind == gen_blocks::CLAY { 82 } else { 2 };
        for u in x - r..=x + r {
            for w in z - r..=z + r {
                if (u - x) * (u - x) + (w - z) * (w - z) > r * r {
                    continue;
                }
                for h in y - depth..=y + depth {
                    let id = self.get(u, h, w) >> 4;
                    if id == 3 || id == other {
                        self.set(u, h, w, kind);
                    }
                }
            }
        }
    }

    fn springs(&mut self, rng: &mut WorldGenRng) {
        for lava in [false, true] {
            for _ in 0..if lava { 20 } else { 50 } {
                let (x, z) = (rng.next_int(16) + 8, rng.next_int(16) + 8);
                let mut bound = rng.next_int(if lava { 240 } else { 248 }) + 8;
                if lava {
                    bound = rng.next_int(bound) + 8;
                }
                let y = rng.next_int(bound);
                if self.get(x, y + 1, z) >> 4 != 1
                    || self.get(x, y - 1, z) >> 4 != 1
                    || !matches!(self.get(x, y, z) >> 4, 0 | 1)
                {
                    continue;
                }
                let mut adjacent = None;
                let mut stone = 0;
                for (dx, dz) in ADJACENT {
                    match self.get(x + dx, y, z + dz) >> 4 {
                        1 => stone += 1,
                        0 => adjacent = Some((x + dx, z + dz)),
                        _ => {}
                    }
                }
                if stone != 3 {
                    continue;
                }
                if let Some((u, w)) = adjacent {
                    // WorldGenLiquids runs one forced tick. Flow out to the
                    // only opening also wakes the source through a neighbour
                    // notification. Lava spreads two levels per step.
                    let source = if lava {
                        gen_blocks::FLOWING_LAVA
                    } else {
                        8 << 4
                    };
                    self.set(x, y, z, source);
                    self.set(u, y, w, source | if lava { 2 } else { 1 });
                    self.mix_lava(u, y, w);
                    self.notify_fluid_neighbors(u, y, w);
                }
            }
        }
    }

    fn notify_fluid_neighbors(&mut self, x: i32, y: i32, z: i32) {
        for (u, h, w) in [
            (x - 1, y, z),
            (x + 1, y, z),
            (x, y - 1, z),
            (x, y + 1, z),
            (x, y, z - 1),
            (x, y, z + 1),
        ] {
            let state = self.get(u, h, w);
            if !self.mix_lava(u, h, w) && matches!(state >> 4, 9 | 11) {
                self.set(u, h, w, state - 16);
            } else if matches!(state >> 4, 39 | 40) {
                self.check_mushroom_neighbor(u, h, w);
            }
        }
    }

    /// BlockLiquid.checkForMixing excludes water below a lava block.
    /// Solidifying a cell sends a second wave of neighbour notifications.
    fn mix_lava(&mut self, x: i32, y: i32, z: i32) -> bool {
        let state = self.get(x, y, z);
        if !matches!(state >> 4, 10 | 11) || state & 15 > 4 {
            return false;
        }
        if matches!(self.get(x, y + 1, z) >> 4, 8 | 9)
            || ADJACENT
                .iter()
                .any(|&(dx, dz)| matches!(self.get(x + dx, y, z + dz) >> 4, 8 | 9))
        {
            self.set(
                x,
                y,
                z,
                if state & 15 == 0 {
                    gen_blocks::OBSIDIAN
                } else {
                    gen_blocks::COBBLESTONE
                },
            );
            self.notify_fluid_neighbors(x, y, z);
            return true;
        }
        false
    }
}
