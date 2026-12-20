//! Ice Plains Spikes and the pre-fern pass of Mega Taiga decoration.
use super::*;

#[cfg(test)]
mod parity;

impl Patch<'_> {
    /// BiomeGenSnow.decorate performs three spike and then two path attempts.
    /// Each attempt sees the heights left by the preceding ones.
    pub(super) fn ice_spikes(&mut self, rng: &mut WorldGenRng) {
        for attempt in 0..5 {
            let x = rng.next_int(16) + 8;
            let z = rng.next_int(16) + 8;
            let mut y = self.height(x, z);
            while y > 2 && self.get(x, y, z) == gen_blocks::AIR {
                y -= 1;
            }
            if self.get(x, y, z) != gen_blocks::SNOW_BLOCK {
                continue;
            }
            if attempt < 3 {
                self.ice_spike(rng, x, y, z);
            } else {
                self.ice_path(rng, x, y, z);
            }
        }
    }

    fn ice_spike(&mut self, rng: &mut WorldGenRng, x: i32, mut y: i32, z: i32) {
        y += rng.next_int(4);
        let height = rng.next_int(4) + 7;
        let width = height / 4 + rng.next_int(2);
        if width > 1 && rng.next_int(60) == 0 {
            y += 10 + rng.next_int(30);
        }

        for layer in 0..height {
            let radius = (1.0 - layer as f32 / height as f32) * width as f32;
            let bound = radius.ceil() as i32;
            for dx in -bound..=bound {
                let u = dx.abs() as f32 - 0.25;
                for dz in -bound..=bound {
                    let v = dz.abs() as f32 - 0.25;
                    if (dx != 0 || dz != 0) && u * u + v * v > radius * radius {
                        continue;
                    }
                    // Both halves share one draw at the outer edge.
                    if (dx.abs() == bound || dz.abs() == bound) && rng.next_f32() > 0.75 {
                        continue;
                    }
                    self.spike_block(x + dx, y + layer, z + dz);
                    if layer != 0 && bound > 1 {
                        self.spike_block(x + dx, y - layer, z + dz);
                    }
                }
            }
        }

        // Roots can continue through packed ice. A run that expires leaves
        // a random gap of one to five blocks before the next segment.
        let root = (width - 1).clamp(0, 1);
        for dx in -root..=root {
            for dz in -root..=root {
                let mut h = y - 1;
                let mut run = if dx.abs() == 1 && dz.abs() == 1 {
                    rng.next_int(5)
                } else {
                    50
                };
                while h > 50 {
                    if !matches!(
                        blocks::block_id(self.get(x + dx, h, z + dz)),
                        0 | 3 | 79 | 80 | 174
                    ) {
                        break;
                    }
                    self.set(x + dx, h, z + dz, gen_blocks::PACKED_ICE);
                    h -= 1;
                    run -= 1;
                    if run <= 0 {
                        h -= rng.next_int(5) + 1;
                        run = rng.next_int(5);
                    }
                }
            }
        }
    }

    fn spike_block(&mut self, x: i32, y: i32, z: i32) {
        if matches!(blocks::block_id(self.get(x, y, z)), 0 | 3 | 79 | 80) {
            self.set(x, y, z, gen_blocks::PACKED_ICE);
        }
    }

    fn ice_path(&mut self, rng: &mut WorldGenRng, x: i32, y: i32, z: i32) {
        let radius = rng.next_int(4 - 2) + 2;
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz > radius * radius {
                    continue;
                }
                for h in y - 1..=y + 1 {
                    if matches!(blocks::block_id(self.get(x + dx, h, z + dz)), 3 | 79 | 80) {
                        self.set(x + dx, h, z + dz, gen_blocks::PACKED_ICE);
                    }
                }
            }
        }
    }

    /// BiomeGenTaiga uses WorldGenBlockBlob(mossy_cobblestone, 0). The
    /// subsequent seven double-fern attempts use the same random stream.
    pub(super) fn taiga_boulders(&mut self, rng: &mut WorldGenRng) {
        for _ in 0..rng.next_int(3) {
            let mut x = rng.next_int(16) + 8;
            let mut z = rng.next_int(16) + 8;
            let mut y = self.height(x, z);
            while y > 3 && !matches!(blocks::block_id(self.get(x, y - 1, z)), 1..=3) {
                y -= 1;
            }
            if y <= 3 {
                continue;
            }
            for _ in 0..3 {
                let rx = rng.next_int(2);
                let ry = rng.next_int(2);
                let rz = rng.next_int(2);
                let radius = (rx + ry + rz) as f32 * 0.333 + 0.5;
                // BlockPos.getAllInBox increments X first, then Y, then Z.
                for dz in -rz..=rz {
                    for dy in -ry..=ry {
                        for dx in -rx..=rx {
                            if (dx * dx + dy * dy + dz * dz) as f32 <= radius * radius {
                                self.forest_write(
                                    x + dx,
                                    y + dy,
                                    z + dz,
                                    gen_blocks::MOSSY_COBBLESTONE,
                                );
                            }
                        }
                    }
                }
                // Vanilla advances all three offsets even after the last blob.
                x += rng.next_int(2) - 1;
                y -= rng.next_int(2);
                z += rng.next_int(2) - 1;
            }
        }
    }
}
