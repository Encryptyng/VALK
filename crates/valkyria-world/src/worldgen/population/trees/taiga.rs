//! WorldGenTaiga1, WorldGenTaiga2 and WorldGenMegaPineTree.
use super::*;
use gen_blocks::{PODZOL, SPRUCE_LEAVES, SPRUCE_LOG};

impl Patch<'_> {
    pub(super) fn conifer(&mut self, rng: &mut WorldGenRng, x: i32, y: i32, z: i32, spruce: bool) {
        let (height, stem, limit) = if spruce {
            (
                rng.next_int(4) + 6,
                1 + rng.next_int(2),
                2 + rng.next_int(2),
            )
        } else {
            let h = rng.next_int(5) + 7;
            let stem = h - rng.next_int(2) - 3;
            (h, stem, 1 + rng.next_int(h - stem + 1))
        };
        let ground = self.get(x, y - 1, z) >> 4;
        if y < 1 || y + height + 1 >= 256 || !(matches!(ground, 2 | 3) || (spruce && ground == 60))
        {
            return;
        }
        for layer in 0..=height + 1 {
            let r = if layer < stem { 0 } else { limit };
            for xx in x - r..=x + r {
                for zz in z - r..=z + r {
                    let state = self.get(xx, y + layer, zz);
                    let ok = if spruce {
                        air_or_leaves(state)
                    } else {
                        tree_clearance(state)
                    };
                    if !ok {
                        return;
                    }
                }
            }
        }
        self.forest_soil(x, y - 1, z);
        let mut r = if spruce { rng.next_int(2) } else { 0 };
        let (mut width, mut reset) = (1, 0);
        for layer in (stem..=height).rev() {
            for dx in -r..=r {
                for dz in -r..=r {
                    if r > 0 && dx.abs() == r && dz.abs() == r {
                        continue;
                    }
                    if !full_block(self.get(x + dx, y + layer, z + dz)) {
                        self.forest_write(x + dx, y + layer, z + dz, SPRUCE_LEAVES);
                    }
                }
            }
            if spruce {
                if r >= width {
                    r = reset;
                    reset = 1;
                    width = (width + 1).min(limit);
                } else {
                    r += 1;
                }
            } else if r >= 1 && layer == stem + 1 {
                r -= 1;
            } else if r < limit {
                r += 1;
            }
        }
        let length = height - if spruce { rng.next_int(3) } else { 1 };
        for yy in y..y + length {
            if air_or_leaves(self.get(x, yy, z)) {
                self.forest_write(x, yy, z, SPRUCE_LOG);
            }
        }
    }

    pub(super) fn mega_pine(
        &mut self,
        rng: &mut WorldGenRng,
        x: i32,
        y: i32,
        z: i32,
        spruce: bool,
    ) {
        let height = rng.next_int(3) + 13 + rng.next_int(15);
        if !self.huge_tree_base(x, y, z, height) {
            return;
        }
        let depth = rng.next_int(5) + if spruce { 13 } else { 3 };
        let mut previous = 0;
        for yy in y + height - depth..=y + height {
            let distance = y + height - yy;
            let radius = (distance as f32 / depth as f32 * 3.5).floor() as i32;
            let extra = i32::from(distance > 0 && radius == previous && yy & 1 == 0);
            self.huge_crown([x, yy, z], radius + extra, true, SPRUCE_LEAVES);
            previous = radius;
        }
        for layer in 0..height {
            for (dx, dz) in TRUNK {
                if layer == height - 1 && (dx, dz) != (0, 0) {
                    continue;
                }
                if air_or_leaves(self.get(x + dx, y + layer, z + dz)) {
                    self.forest_write(x + dx, y + layer, z + dz, SPRUCE_LOG);
                }
            }
        }

        // WorldGenMegaPineTree.func_180711_a is called only after success.
        for (dx, dz) in [(-1, -1), (2, -1), (-1, 2), (2, 2)] {
            self.podzol_patch(x + dx, y, z + dz);
        }
        for _ in 0..5 {
            let n = rng.next_int(64);
            let (dx, dz) = (n % 8, n / 8);
            if dx == 0 || dx == 7 || dz == 0 || dz == 7 {
                self.podzol_patch(x - 3 + dx, y, z - 3 + dz);
            }
        }
    }

    fn podzol_patch(&mut self, x: i32, y: i32, z: i32) {
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                if dx.abs() == 2 && dz.abs() == 2 {
                    continue;
                }
                for dy in (-3..=2).rev() {
                    let ground = self.get(x + dx, y + dy, z + dz) >> 4;
                    if matches!(ground, 2 | 3) {
                        self.forest_write(x + dx, y + dy, z + dz, PODZOL);
                        break;
                    }
                    if ground != 0 && dy < 0 {
                        break;
                    }
                }
            }
        }
    }
}
