//! Swamp oaks and forked savanna acacias.
use super::*;
use gen_blocks::{ACACIA_LEAVES, ACACIA_LOG, OAK_LEAVES, OAK_LOG};

impl Patch<'_> {
    pub(super) fn swamp_oak(&mut self, rng: &mut WorldGenRng, x: i32, mut y: i32, z: i32) {
        let h = rng.next_int(4) + 5;
        while matches!(self.get(x, y - 1, z) >> 4, 8 | 9) {
            y -= 1;
        }
        if y < 1 || y + h + 1 >= 256 || !matches!(self.get(x, y - 1, z) >> 4, 2 | 3) {
            return;
        }
        for layer in 0..=h + 1 {
            let r = if layer == 0 {
                0
            } else if layer >= h - 1 {
                3
            } else {
                1
            };
            for xx in x - r..=x + r {
                for zz in z - r..=z + r {
                    let state = self.get(xx, y + layer, zz);
                    if !(air_or_leaves(state) || (layer == 0 && matches!(state >> 4, 8 | 9))) {
                        return;
                    }
                }
            }
        }
        self.forest_soil(x, y - 1, z);
        for layer in -3i32..=0 {
            let r = 2 - layer / 2;
            let yy = y + h + layer;
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx.abs() == r && dz.abs() == r && (rng.next_int(2) == 0 || layer == 0) {
                        continue;
                    }
                    if !full_block(self.get(x + dx, yy, z + dz)) {
                        self.forest_write(x + dx, yy, z + dz, OAK_LEAVES);
                    }
                }
            }
        }
        for yy in y..y + h {
            let state = self.get(x, yy, z);
            if air_or_leaves(state) || matches!(state >> 4, 8 | 9) {
                self.forest_write(x, yy, z, OAK_LOG);
            }
        }
        self.hanging_vines(rng, x, y + h, z);
    }

    pub(super) fn acacia(&mut self, rng: &mut WorldGenRng, x: i32, y: i32, z: i32) {
        let h = rng.next_int(3) + rng.next_int(3) + 5;
        if !self.forest_clear(x, y, z, h) || !matches!(self.get(x, y - 1, z) >> 4, 2 | 3) {
            return;
        }
        self.forest_soil(x, y - 1, z);
        let (sx, sz) = HORIZONTAL[rng.next_int(4) as usize];
        let bend = h - rng.next_int(4) - 1;
        let mut steps = 3 - rng.next_int(3);
        let (mut tx, mut tz, mut top) = (x, z, 0);
        for layer in 0..h {
            if layer >= bend && steps > 0 {
                tx += sx;
                tz += sz;
                steps -= 1;
            }
            if air_or_leaves(self.get(tx, y + layer, tz)) {
                top = y + layer;
                self.forest_write(tx, top, tz, ACACIA_LOG);
            }
        }
        self.acacia_crown(tx, top, tz, 3);
        let (dx, dz) = HORIZONTAL[rng.next_int(4) as usize];
        if (dx, dz) == (sx, sz) {
            return;
        }
        let start = bend - rng.next_int(2) - 1;
        let length = 1 + rng.next_int(3);
        (tx, tz, top) = (x, z, 0);
        for layer in start..h.min(start + length) {
            if layer < 1 {
                continue;
            }
            tx += dx;
            tz += dz;
            if air_or_leaves(self.get(tx, y + layer, tz)) {
                top = y + layer;
                self.forest_write(tx, top, tz, ACACIA_LOG);
            }
        }
        if top > 0 {
            self.acacia_crown(tx, top, tz, 2);
        }
    }

    fn acacia_crown(&mut self, x: i32, y: i32, z: i32, r: i32) {
        let mut leaf = |xx, yy, zz| {
            if air_or_leaves(self.get(xx, yy, zz)) {
                self.forest_write(xx, yy, zz, ACACIA_LEAVES);
            }
        };
        for dx in -r..=r {
            for dz in -r..=r {
                if dx.abs() != r || dz.abs() != r {
                    leaf(x + dx, y, z + dz);
                }
            }
        }
        for dx in -1..=1 {
            for dz in -1..=1 {
                leaf(x + dx, y + 1, z + dz);
            }
        }
        if r == 3 {
            for (dx, dz) in [(2, 0), (-2, 0), (0, 2), (0, -2)] {
                leaf(x + dx, y + 1, z + dz);
            }
        }
    }
}
