//! Jungle shrubs, climbing vines, cocoa and the tall 2x2 jungle tree.
use super::*;
use gen_blocks::{AIR, COCOA, JUNGLE_LEAVES, JUNGLE_LOG, OAK_LEAVES};
use valkyria_core::jmath::{cos, sin};

impl Patch<'_> {
    pub(super) fn jungle_shrub(&mut self, rng: &mut WorldGenRng, x: i32, mut y: i32, z: i32) {
        while y > 0 && air_or_leaves(self.get(x, y, z)) {
            y -= 1;
        }
        if !matches!(self.get(x, y, z) >> 4, 2 | 3) {
            return;
        }
        y += 1;
        self.forest_write(x, y, z, JUNGLE_LOG);
        for layer in 0i32..=2 {
            let r = 2 - layer;
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx.abs() == r && dz.abs() == r && rng.next_int(2) == 0 {
                        continue;
                    }
                    if !full_block(self.get(x + dx, y + layer, z + dz)) {
                        self.forest_write(x + dx, y + layer, z + dz, OAK_LEAVES);
                    }
                }
            }
        }
    }

    fn trunk_vine(&mut self, rng: &mut WorldGenRng, x: i32, y: i32, z: i32, side: usize) {
        let (dx, dz, state) = VINES[side];
        if rng.next_int(3) > 0 && self.get(x + dx, y, z + dz) == AIR {
            self.set(x + dx, y, z + dz, state);
        }
    }

    pub(super) fn jungle_tree(&mut self, rng: &mut WorldGenRng, x: i32, y: i32, z: i32, base: i32) {
        let h = rng.next_int(3) + base;
        if !self.forest_clear(x, y, z, h) || !matches!(self.get(x, y - 1, z) >> 4, 2 | 3 | 60) {
            return;
        }
        self.forest_soil(x, y - 1, z);
        self.broadleaf_crown(rng, x, y + h, z, JUNGLE_LEAVES);
        for yy in y..y + h {
            let state = self.get(x, yy, z);
            if air_or_leaves(state) || matches!(state >> 4, 31 | 32 | 106 | 175) {
                self.forest_write(x, yy, z, JUNGLE_LOG);
                if yy > y {
                    for side in 0..4 {
                        self.trunk_vine(rng, x, yy, z, side);
                    }
                }
            }
        }
        self.hanging_vines(rng, x, y + h, z);
        if rng.next_int(5) == 0 && h > 5 {
            for layer in 0..2 {
                for ((dx, dz), facing) in HORIZONTAL.into_iter().zip([2, 3, 0, 1]) {
                    if rng.next_int(4 - layer) == 0 {
                        let age = rng.next_int(3) as u16;
                        self.forest_write(
                            x - dx,
                            y + h - 5 + layer,
                            z - dz,
                            COCOA | facing | (age << 2),
                        );
                    }
                }
            }
        }
    }

    pub(super) fn mega_jungle(&mut self, rng: &mut WorldGenRng, x: i32, y: i32, z: i32) {
        let h = rng.next_int(3) + 10 + rng.next_int(20);
        if !self.huge_tree_base(x, y, z, h) {
            return;
        }
        let top = y + h;
        for layer in -2..=0 {
            self.huge_crown([x, top + layer, z], 3 - layer, true, JUNGLE_LEAVES);
        }
        let mut branch = top - 2 - rng.next_int(4);
        while branch > y + h / 2 {
            let angle = rng.next_f32() * std::f32::consts::PI * 2.0;
            let (mut bx, mut bz) = (x, z);
            for step in 0..5 {
                // Java casts the offset to int before adding the base, so
                // negative offsets truncate toward zero rather than flooring.
                bx = x + (1.5 + cos(angle) * step as f32) as i32;
                bz = z + (1.5 + sin(angle) * step as f32) as i32;
                self.forest_write(bx, branch - 3 + step / 2, bz, JUNGLE_LOG);
            }
            let depth = 1 + rng.next_int(2);
            for layer in -depth..=0 {
                self.huge_crown([bx, branch + layer, bz], 1 - layer, false, JUNGLE_LEAVES);
            }
            branch -= 2 + rng.next_int(4);
        }
        for layer in 0..h {
            for ((dx, dz), sides) in TRUNK.into_iter().zip([[0, 2], [1, 2], [1, 3], [0, 3]]) {
                if layer == h - 1 && (dx, dz) != (0, 0) {
                    continue;
                }
                let (tx, ty, tz) = (x + dx, y + layer, z + dz);
                if tree_clearance(self.get(tx, ty, tz)) {
                    self.forest_write(tx, ty, tz, JUNGLE_LOG);
                    if layer > 0 {
                        for side in sides {
                            self.trunk_vine(rng, tx, ty, tz, side);
                        }
                    }
                }
            }
        }
    }
}
