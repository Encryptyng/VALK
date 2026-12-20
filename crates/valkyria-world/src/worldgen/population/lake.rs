use super::*;

/// WorldGenLakes subtracts (8,0,8) from the supplied centre, then
/// descends at that corner and samples ellipsoids across a 16x8x16 box.
impl Patch<'_> {
    fn lake_sky(&self, x: i32, y: i32, z: i32, opened: &impl Fn(i32, i32, i32) -> bool) -> bool {
        if self.height(x, z) <= y {
            return true;
        }
        if !self.area_loaded(x, z, 17)
            && !self.area_loaded(x + 1, z, 17)
            && !self.area_loaded(x, z + 1, 17)
        {
            // The eastern and southern columns are still to be carved.
            // Their relight events can reach a ledge when the ledge's own
            // 17-block neighbourhood is incomplete. Earlier columns saw
            // solid ground there. A fresh 2x2 area has no lateral updates.
            return !(y..self.ceiling).any(|h| block_props(self.get(x, h, z)).opaque);
        }
        // Digging the cavity can expose an overhung dirt shelf to light
        // through a nearby opening. Trace back at most fourteen attenuating
        // steps: after the fifteenth no daylight can reach this position.
        use std::collections::VecDeque;
        let mut heights = [-1i16; 1024];
        let mut best = [0u8; 29 * 29 * 29];
        let mut queue = VecDeque::from([(x, y, z, 15u8)]);
        while let Some((u, h, w, left)) = queue.pop_front() {
            if !(0..32).contains(&u) || !(0..32).contains(&w) || !(0..256).contains(&h) {
                continue;
            }
            let key = (((h - y + 14) * 29 + (w - z + 14)) * 29 + (u - x + 14)) as usize;
            if best[key] >= left {
                continue;
            }
            best[key] = left;
            let block = block_props(self.get(u, h, w));
            let amount = if block.light_emission > 0 {
                1
            } else {
                block.light_opacity.max(1)
            };
            if amount >= left && block.light_opacity >= 15 {
                continue;
            }
            let top = &mut heights[(w * 32 + u) as usize];
            if *top < 0 {
                *top = self.height(u, w) as i16;
            }
            if h >= i32::from(*top) {
                return true;
            }
            // An already dark cave does not get a fresh propagation pass across its entire length.
            if left <= amount || !opened(u, h, w) {
                continue;
            }
            let next = left - amount;
            for (dx, dy, dz) in [
                (0, 1, 0),
                (1, 0, 0),
                (-1, 0, 0),
                (0, 0, 1),
                (0, 0, -1),
                (0, -1, 0),
            ] {
                queue.push_back((u + dx, h + dy, w + dz, next));
            }
        }
        false
    }

    pub(super) fn lake(
        &mut self,
        rng: &mut WorldGenRng,
        x: i32,
        mut y: i32,
        z: i32,
        liquid: u16,
    ) -> bool {
        while y > 5 && self.get(x, y, z) == 0 {
            y -= 1;
        }
        if y <= 4 {
            return false;
        }
        y -= 4;
        let mut mask = [false; 2048];
        let index = |i: i32, j: i32, k: i32| ((i * 16 + k) * 8 + j) as usize;
        for _ in 0..rng.next_int(4) + 4 {
            let rx = rng.next_f64() * 6.0 + 3.0;
            let ry = rng.next_f64() * 4.0 + 2.0;
            let rz = rng.next_f64() * 6.0 + 3.0;
            let cx = rng.next_f64() * (16.0 - rx - 2.0) + 1.0 + rx / 2.0;
            let cy = rng.next_f64() * (8.0 - ry - 4.0) + 2.0 + ry / 2.0;
            let cz = rng.next_f64() * (16.0 - rz - 2.0) + 1.0 + rz / 2.0;
            for i in 1..15 {
                let dx = (i as f64 - cx) / (rx / 2.0);
                if dx * dx >= 1.0 {
                    continue;
                }
                for k in 1..15 {
                    let dz = (k as f64 - cz) / (rz / 2.0);
                    if dx * dx + dz * dz >= 1.0 {
                        continue;
                    }
                    for j in 1..7 {
                        let dy = (j as f64 - cy) / (ry / 2.0);
                        if dx * dx + dy * dy + dz * dz < 1.0 {
                            mask[index(i, j, k)] = true;
                        }
                    }
                }
            }
        }
        let edge = |i, j, k| {
            !mask[index(i, j, k)]
                && ((i < 15 && mask[index(i + 1, j, k)])
                    || (i > 0 && mask[index(i - 1, j, k)])
                    || (k < 15 && mask[index(i, j, k + 1)])
                    || (k > 0 && mask[index(i, j, k - 1)])
                    || (j < 7 && mask[index(i, j + 1, k)])
                    || (j > 0 && mask[index(i, j - 1, k)]))
        };
        for i in 0..16 {
            for k in 0..16 {
                for j in 0..8 {
                    if !edge(i, j, k) {
                        continue;
                    }
                    let state = self.get(x + i, y + j, z + k);
                    if j >= 4 && OverworldGenerator::is_liquid_block(state)
                        || j < 4
                            && !crate::interactions::is_material_solid(state)
                            && state >> 4 != liquid >> 4
                    {
                        return false;
                    }
                }
            }
        }
        for i in 0..16 {
            for k in 0..16 {
                for j in 0..8 {
                    if mask[index(i, j, k)] {
                        self.forest_write(x + i, y + j, z + k, if j < 4 { liquid } else { 0 });
                    }
                }
            }
        }
        for i in 0..16 {
            for k in 0..16 {
                let (u, w) = (x + i, z + k);
                for j in 4..8 {
                    if !mask[index(i, j, k)] || self.get(u, y + j - 1, w) >> 4 != 3 {
                        continue;
                    }
                    // Chunk.relightBlock updates adjacent skylight when the
                    // requisite neighbouring columns are loaded.
                    if !self.lake_sky(u, y + j, w, &|a, b, c| {
                        (0..16).contains(&(a - x))
                            && (0..16).contains(&(c - z))
                            && (0..8).contains(&(b - y))
                            && mask[index(a - x, b - y, c - z)]
                    }) {
                        continue;
                    }
                    let biome = self.col(u, w).biomes[((w & 15) * 16 + (u & 15)) as usize];
                    let top = if biome_info(biome).top_block == gen_blocks::MYCELIUM {
                        gen_blocks::MYCELIUM
                    } else {
                        gen_blocks::GRASS
                    };
                    self.set(u, y + j - 1, w, top);
                }
            }
        }
        if liquid == gen_blocks::LAVA {
            for i in 0..16 {
                for k in 0..16 {
                    for j in 0..8 {
                        if edge(i, j, k)
                            && (j < 4 || rng.next_int(2) != 0)
                            && crate::interactions::is_material_solid(self.get(x + i, y + j, z + k))
                        {
                            self.set(x + i, y + j, z + k, gen_blocks::STONE);
                        }
                    }
                }
            }
        } else {
            // WorldGenLakes checks layer 4, including existing water outside
            // the mask. The world-wide snow/ice pass runs after decoration.
            let origin = self.input[0].chunk.pos;
            for u in x..x + 16 {
                for w in z..z + 16 {
                    if !matches!(self.get(u, y + 4, w), 128 | 144) {
                        continue;
                    }
                    let biome = self.col(u, w).biomes[((w & 15) * 16 + (u & 15)) as usize];
                    if self.g.float_temperature(
                        biome_info(biome),
                        origin.x * 16 + u,
                        (y + 4) as usize,
                        origin.z * 16 + w,
                    ) < 0.15
                    {
                        self.set(u, y + 4, w, gen_blocks::ICE);
                    }
                }
            }
        }
        true
    }
}
