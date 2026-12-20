//! Features that run after BiomeDecorator, then the precipitation pass.
use super::*;
use crate::interactions::{is_material_blocks_movement, is_replaceable};

impl Patch<'_> {
    pub(super) fn extras(&mut self, rng: &mut WorldGenRng, biome: u8) {
        use biomes::*;
        match biome {
            EXTREME_HILLS | EXTREME_HILLS_PLUS | EXTREME_HILLS_EDGE | EXTREME_HILLS_M
            | EXTREME_HILLS_PLUS_M => self.ore_pass(rng, true),
            DESERT | DESERT_HILLS if rng.next_int(1000) == 0 => {
                let x = rng.next_int(16) + 8;
                let z = rng.next_int(16) + 8;
                self.desert_well(x, z);
            }
            JUNGLE | JUNGLE_HILLS | JUNGLE_EDGE => {
                let x = rng.next_int(16) + 8;
                let z = rng.next_int(16) + 8;
                let y = rng.next_int((self.height(x, z) * 2).max(1));
                for _ in 0..64 {
                    let u = x + rng.next_int(8) - rng.next_int(8);
                    let h = y + rng.next_int(4) - rng.next_int(4);
                    let w = z + rng.next_int(8) - rng.next_int(8);
                    if self.get(u, h - 1, w) == gen_blocks::GRASS
                        && is_replaceable(self.get(u, h, w))
                    {
                        self.set(u, h, w, gen_blocks::MELON_BLOCK);
                    }
                }
                // Fifty WorldGenVines attempts draw X and Z and start at 128.
                // The generator only visits positions strictly below 128.
                rng.skip_next_f64_n(50);
            }
            _ => {}
        }
        self.precipitation();
    }

    pub(super) fn desert_well(&mut self, x: i32, z: i32) -> bool {
        use gen_blocks::*;
        let mut y = self.height(x, z) + 1;
        while y > 2 && self.get(x, y, z) == 0 {
            y -= 1;
        }
        if self.get(x, y, z) != SAND {
            return false;
        }
        for u in x - 2..=x + 2 {
            for w in z - 2..=z + 2 {
                if self.get(u, y - 1, w) == 0 && self.get(u, y - 2, w) == 0 {
                    return false;
                }
            }
        }
        for u in -2i32..=2 {
            for w in -2i32..=2 {
                let (a, b) = (x + u, z + w);
                let r = u.abs().max(w.abs());
                self.set(a, y - 1, b, SANDSTONE);
                self.set(
                    a,
                    y,
                    b,
                    if u.abs() + w.abs() <= 1 {
                        8 << 4
                    } else {
                        SANDSTONE
                    },
                );
                if r == 2 {
                    self.set(
                        a,
                        y + 1,
                        b,
                        if u == 0 || w == 0 {
                            SANDSTONE_SLAB
                        } else {
                            SANDSTONE
                        },
                    );
                } else {
                    if u != 0 && w != 0 {
                        for i in 1..=3 {
                            self.set(a, y + i, b, SANDSTONE);
                        }
                    }
                    self.set(a, y + 4, b, if r == 0 { SANDSTONE } else { SANDSTONE_SLAB });
                }
            }
        }
        true
    }

    /// Only sources with block light >=10 can suppress precipitation.
    /// Search the five-block fringe around the surface once for the whole
    /// population area. Most cold regions contain no light sources there.
    fn surface_light(&self, lo: i32, hi: i32) -> Vec<u8> {
        let mut queue = VecDeque::new();
        let mut light = Vec::<u8>::new();
        let index = |x: i32, y: i32, z: i32| (((y - lo) << 10) | (z << 5) | x) as usize;
        let size = ((hi - lo + 1) << 10) as usize;
        for x in 3..29 {
            for z in 3..29 {
                let col = self.col(x, z);
                for y in lo..=hi {
                    let state = col.get_block((x & 15) as usize, y as usize, (z & 15) as usize);
                    if block_props(state).light_emission >= 10 {
                        let value = block_props(self.get(x, y, z)).light_emission;
                        if value >= 10 && self.area_loaded(x, z, 17) {
                            if light.is_empty() {
                                light.resize(size, 0);
                            }
                            light[index(x, y, z)] = value;
                            queue.push_back((x, y, z, value));
                        }
                    }
                }
            }
        }
        // Springs were placed after the ore snapshot.
        for (&key, &state) in &self.edits {
            let value = block_props(state).light_emission;
            if value < 10 {
                continue;
            }
            let (x, y, z) = (
                (key & 31) as i32,
                (key >> 10) as i32,
                ((key >> 5) & 31) as i32,
            );
            if !(lo..=hi).contains(&y) || !self.area_loaded(x, z, 17) {
                continue;
            }
            if light.is_empty() {
                light.resize(size, 0);
            }
            let slot = &mut light[index(x, y, z)];
            if *slot < value {
                *slot = value;
                queue.push_back((x, y, z, value));
            }
        }
        while let Some((x, y, z, value)) = queue.pop_front() {
            if value <= 10 {
                continue;
            }
            for (u, h, w) in [
                (x - 1, y, z),
                (x + 1, y, z),
                (x, y - 1, z),
                (x, y + 1, z),
                (x, y, z - 1),
                (x, y, z + 1),
            ] {
                if !(3..29).contains(&u) || !(3..29).contains(&w) || !(lo..=hi).contains(&h) {
                    continue;
                }
                let target = &mut light[index(u, h, w)];
                if *target >= value - 1 {
                    continue;
                }
                let next =
                    value.saturating_sub(block_props(self.get(u, h, w)).light_opacity.max(1));
                if next >= 10 && *target < next {
                    *target = next;
                    queue.push_back((u, h, w, next));
                }
            }
        }
        light
    }

    pub(super) fn precipitation(&mut self) {
        let origin = self.input[0].chunk.pos;
        let max_temperature = 0.15 + (((self.ceiling - 64).max(0) + 6) as f32) * (0.05 / 30.0);
        let mut targets = Vec::new();
        for x in 8..24 {
            for z in 8..24 {
                let c = self.col(x, z);
                let biome = biome_info(c.biomes[((z & 15) * 16 + (x & 15)) as usize]);
                if biome.temperature > max_temperature {
                    continue;
                }
                let Some(y) = (1..self.ceiling).rev().find(|&y| {
                    let s = self.get(x, y, z);
                    is_material_blocks_movement(s) || matches!(s >> 4, 8..=11)
                }) else {
                    continue;
                };
                let top = self.get(x, y, z);
                let id = top >> 4;
                let cold = |h: i32| {
                    (0..256).contains(&h)
                        && self.g.float_temperature(
                            biome,
                            origin.x * 16 + x,
                            h as usize,
                            origin.z * 16 + z,
                        ) <= 0.15
                        && c.get_block_light((x & 15) as usize, h as usize, (z & 15) as usize) < 10
                };
                if matches!(id, 8 | 9) && top & 15 == 0 && cold(y) {
                    targets.push((x, y, z, gen_blocks::ICE));
                } else if self.get(x, y + 1, z) == 0
                    && cold(y + 1)
                    && !matches!(id, 79 | 174)
                    && (matches!(id, 18 | 161)
                        || (id == 78 && top & 7 >= 6)
                        || (block_props(top).opaque && is_material_blocks_movement(top)))
                {
                    targets.push((x, y + 1, z, gen_blocks::SNOW_LAYER));
                }
            }
        }
        let Some(lower) = targets.iter().map(|t| t.1).min() else {
            return;
        };
        let upper = targets.iter().map(|t| t.1).max().unwrap();
        let lo = (lower - 5).max(0);
        let light = if self.area_loaded(16, 16, 17) {
            self.surface_light(lo, (upper + 5).min(255))
        } else {
            Vec::new()
        };
        for (x, y, z, state) in targets {
            if light.is_empty() || light[(((y - lo) << 10) | (z << 5) | x) as usize] < 10 {
                self.set(x, y, z, state);
            }
        }
    }
}
