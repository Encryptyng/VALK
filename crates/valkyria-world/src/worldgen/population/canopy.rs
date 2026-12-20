//! BiomeGenForest.decorate, roofed forest pass before double plants and ores.
//! The whole 4x4 grid shares a random stream and a live height map.
use super::*;

#[cfg(test)]
mod parity;

pub(super) fn air_or_leaves(state: u16) -> bool {
    matches!(state >> 4, 0 | 18 | 161)
}

/// WorldGenAbstractTree.func_150523_a tests specific blocks for clearance.
/// The later leaf and trunk writes have narrower, species-specific conditions.
pub(super) fn tree_clearance(state: u16) -> bool {
    matches!(state >> 4, 0 | 2 | 3 | 6 | 17 | 18 | 106 | 161 | 162)
}

impl Patch<'_> {
    pub(super) fn roofed_forest(&mut self, rng: &mut WorldGenRng) {
        for gx in 0..4 {
            for gz in 0..4 {
                let x = gx * 4 + 9 + rng.next_int(3);
                let z = gz * 4 + 9 + rng.next_int(3);
                let y = self.height(x, z);
                if rng.next_int(20) == 0 {
                    self.roofed_mushroom(rng, x, y, z);
                } else if rng.next_int(3) > 0 {
                    self.dark_oak(rng, x, y, z);
                } else {
                    let birch = rng.next_int(5) == 0;
                    self.forest_tree(rng, x, y, z, birch, false);
                }
            }
        }
    }

    /// Chunk.setBlockState replaces the block before calling breakBlock.
    /// Replacing leaves or a log with a different block marks nearby leaves
    /// CHECK_DECAY, even for WorldGenerator writes with update flag 2.
    pub(super) fn forest_write(&mut self, x: i32, y: i32, z: i32, state: u16) {
        let old = self.get(x, y, z);
        if old == state {
            return;
        }
        self.set(x, y, z, state);
        if old >> 4 == state >> 4 {
            return;
        }
        let radius = match old >> 4 {
            18 | 161 => 1,
            17 | 162 => 4,
            _ => return,
        };
        // breakBlock first checks that the surrounding area is loaded.
        let margin = radius + 1;
        if !self.area_loaded(x, z, margin) {
            return;
        }
        for xx in x - radius..=x + radius {
            for yy in y - radius..=y + radius {
                for zz in z - radius..=z + radius {
                    let leaf = self.get(xx, yy, zz);
                    if matches!(leaf >> 4, 18 | 161) && leaf & 8 == 0 {
                        self.set(xx, yy, zz, leaf | 8);
                    }
                }
            }
        }
    }

    pub(super) fn forest_soil(&mut self, x: i32, y: i32, z: i32) {
        // Do not turn coarse dirt or podzol into plain dirt.
        if self.get(x, y, z) >> 4 != 3 {
            self.forest_write(x, y, z, gen_blocks::DIRT);
        }
    }

    pub(super) fn forest_clear(&self, x: i32, y: i32, z: i32, h: i32) -> bool {
        if y < 1 || y + h + 1 >= 256 {
            return false;
        }
        for layer in 0..=h + 1 {
            let r = if layer == 0 {
                0
            } else if layer >= h - 1 {
                2
            } else {
                1
            };
            for xx in x - r..=x + r {
                for zz in z - r..=z + r {
                    if !tree_clearance(self.get(xx, y + layer, zz)) {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// WorldGenTrees(false) and WorldGenForest(false,false) have the same
    /// four canopy layers. Oak can additionally replace Material.vine.
    pub(super) fn forest_tree(
        &mut self,
        rng: &mut WorldGenRng,
        x: i32,
        y: i32,
        z: i32,
        birch: bool,
        tall: bool,
    ) {
        let mut h = rng.next_int(3) + if birch { 5 } else { 4 };
        if tall {
            h += rng.next_int(7);
        }
        if !self.forest_clear(x, y, z, h) || !matches!(self.get(x, y - 1, z) >> 4, 2 | 3 | 60) {
            return;
        }
        self.forest_soil(x, y - 1, z);
        let (log, leaves) = if birch {
            (gen_blocks::BIRCH_LOG, gen_blocks::BIRCH_LEAVES)
        } else {
            (gen_blocks::OAK_LOG, gen_blocks::OAK_LEAVES)
        };
        self.broadleaf_crown(rng, x, y + h, z, leaves);
        for yy in y..y + h {
            let s = self.get(x, yy, z);
            if air_or_leaves(s) || (!birch && matches!(s >> 4, 31 | 32 | 106 | 175)) {
                self.forest_write(x, yy, z, log);
            }
        }
    }

    pub(super) fn broadleaf_crown(
        &mut self,
        rng: &mut WorldGenRng,
        x: i32,
        top: i32,
        z: i32,
        leaves: u16,
    ) {
        let replace = |s: u16| {
            air_or_leaves(s)
                || (leaves != gen_blocks::BIRCH_LEAVES && matches!(s >> 4, 31 | 32 | 106 | 175))
        };
        for layer in -3i32..=0 {
            let r = 1 - layer / 2;
            for dx in -r..=r {
                for dz in -r..=r {
                    // Top corners still consume the random draw before failing.
                    if dx.abs() == r && dz.abs() == r && (rng.next_int(2) == 0 || layer == 0) {
                        continue;
                    }
                    let yy = top + layer;
                    if replace(self.get(x + dx, yy, z + dz)) {
                        self.forest_write(x + dx, yy, z + dz, leaves);
                    }
                }
            }
        }
    }

    fn dark_log(&mut self, x: i32, y: i32, z: i32) {
        if tree_clearance(self.get(x, y, z)) {
            self.forest_write(x, y, z, gen_blocks::DARK_OAK_LOG);
        }
    }

    fn dark_leaf(&mut self, x: i32, y: i32, z: i32) {
        if self.get(x, y, z) == gen_blocks::AIR {
            self.set(x, y, z, gen_blocks::DARK_OAK_LEAVES);
        }
    }

    fn mirrored_leaves(&mut self, x: i32, y: i32, z: i32, dx: i32, dz: i32) {
        for xx in [x + dx, x + 1 - dx] {
            for zz in [z + dz, z + 1 - dz] {
                self.dark_leaf(xx, y, zz);
            }
        }
    }

    pub(super) fn dark_oak(&mut self, rng: &mut WorldGenRng, x: i32, y: i32, z: i32) {
        let h = rng.next_int(3) + rng.next_int(2) + 6;
        if !matches!(self.get(x, y - 1, z) >> 4, 2 | 3) || !self.forest_clear(x, y, z, h) {
            return;
        }
        for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            self.forest_soil(x + dx, y - 1, z + dz);
        }
        let (sx, sz) = [(0, -1), (1, 0), (0, 1), (-1, 0)][rng.next_int(4) as usize];
        let bend = h - rng.next_int(4);
        let mut steps = 2 - rng.next_int(3);
        let (mut cx, mut cz) = (x, z);
        let top = y + h - 1;
        for layer in 0..h {
            if layer >= bend && steps > 0 {
                cx += sx;
                cz += sz;
                steps -= 1;
            }
            if air_or_leaves(self.get(cx, y + layer, cz)) {
                for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    self.dark_log(cx + dx, y + layer, cz + dz);
                }
            }
        }
        for dx in -2..=0 {
            for dz in -2..=0 {
                self.mirrored_leaves(cx, top - 1, cz, dx, dz);
                if (dx > -2 || dz > -1) && (dx != -1 || dz != -2) {
                    self.mirrored_leaves(cx, top + 1, cz, dx, dz);
                }
            }
        }
        if rng.next_bool() {
            self.mirrored_leaves(cx, top + 2, cz, 0, 0);
        }
        for dx in -3i32..=4 {
            for dz in -3i32..=4 {
                if dx.abs() < 3 || dz.abs() < 3 {
                    self.dark_leaf(cx + dx, top, cz + dz);
                }
            }
        }

        // Branch logs hang around the original stem. Their leaves follow
        // the shifted crown, which can be two blocks away.
        for dx in -1..=2 {
            for dz in -1..=2 {
                if (0..=1).contains(&dx) && (0..=1).contains(&dz) {
                    continue;
                }
                if rng.next_int(3) != 0 {
                    continue;
                }
                let length = rng.next_int(3) + 2;
                for i in 0..length {
                    self.dark_log(x + dx, top - i - 1, z + dz);
                }
                for u in -1..=1 {
                    for v in -1..=1 {
                        self.dark_leaf(cx + dx + u, top, cz + dz + v);
                    }
                }
                for u in -2i32..=2 {
                    for v in -2i32..=2 {
                        if u.abs() != 2 || v.abs() != 2 {
                            self.dark_leaf(cx + dx + u, top - 1, cz + dz + v);
                        }
                    }
                }
            }
        }
    }

    pub(super) fn roofed_mushroom(&mut self, rng: &mut WorldGenRng, x: i32, y: i32, z: i32) {
        // Roofed forests construct a new generator for each attempt.
        let brown = rng.next_bool();
        self.huge_mushroom(rng, x, y, z, brown);
    }

    pub(super) fn huge_mushroom(
        &mut self,
        rng: &mut WorldGenRng,
        x: i32,
        y: i32,
        z: i32,
        brown: bool,
    ) {
        let kind = if brown {
            gen_blocks::BROWN_MUSHROOM_BLOCK
        } else {
            gen_blocks::RED_MUSHROOM_BLOCK
        };
        let h = rng.next_int(3) + 4;
        if y < 1 || y + h + 1 >= 256 {
            return;
        }
        for layer in 0..=h + 1 {
            let r = if layer <= 3 { 0 } else { 3 };
            for xx in x - r..=x + r {
                for zz in z - r..=z + r {
                    if !air_or_leaves(self.get(xx, y + layer, zz)) {
                        return;
                    }
                }
            }
        }
        if !matches!(self.get(x, y - 1, z) >> 4, 2 | 3 | 110) {
            return;
        }
        let top = y + h;
        let bottom = if brown { top } else { top - 3 };
        for yy in bottom..=top {
            let r: i32 = if brown {
                3
            } else if yy < top {
                2
            } else {
                1
            };
            let round = brown || yy < top;
            for dx in -r..=r {
                for dz in -r..=r {
                    let border_x = dx.abs() == r;
                    let border_z = dz.abs() == r;
                    if round && border_x && border_z {
                        continue;
                    }
                    // Rim metadata points diagonally one cell before each
                    // missing corner. Lower red layers have hollow centers.
                    let corner = round && dx.abs() + dz.abs() == 2 * r - 1;
                    let sx = if border_x || corner { dx.signum() } else { 0 };
                    let sz = if border_z || corner { dz.signum() } else { 0 };
                    let meta = (5 + sx + 3 * sz) as u16;
                    if meta == 5 && yy < top {
                        continue;
                    }
                    if !full_block(self.get(x + dx, yy, z + dz)) {
                        self.forest_write(x + dx, yy, z + dz, kind | meta);
                    }
                }
            }
        }
        for yy in y..top {
            if !full_block(self.get(x, yy, z)) {
                self.forest_write(x, yy, z, kind | 10);
            }
        }
    }
}
