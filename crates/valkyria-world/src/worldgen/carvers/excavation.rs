//! Excavate one cross-section. Caves and ravines share clipping, the liquid
//! guard and traversal order, but their material and surface rules differ.

use super::{Dimension, Path, Target};
use crate::worldgen::{biome_info, gen_blocks};
use crate::{ChunkColumn, blocks};
use valkyria_core::jmath;

#[derive(Clone, Copy)]
pub(super) enum Section<'a> {
    Cave(Dimension),
    Ravine(&'a [f32; 256]),
}

impl Section<'_> {
    #[inline]
    fn in_nether(self) -> bool {
        matches!(self, Self::Cave(Dimension::Nether))
    }

    #[inline]
    fn clear_block(self, chunk: &mut ChunkColumn, x: usize, y: usize, z: usize, found_surface: &mut bool, tops: &super::SurfaceTops) {
        let current = chunk.get_block(x, y, z);
        if current == 0 {
            return;
        }
        let id = blocks::block_id(current);
        let (lava, check_sand_above) = match self {
            Self::Cave(Dimension::Nether) => {
                if matches!(id, 87 | 3 | 2) {
                    chunk.set_block(x, y, z, gen_blocks::AIR);
                }
                return;
            }
            Self::Cave(Dimension::Overworld) => {
                match id {
                    1 | 3 | 24 | 78 | 159 | 172 | 179 => {}
                    2 | 110 => {
                        *found_surface |= matches!(current, gen_blocks::GRASS | gen_blocks::MYCELIUM);
                    }
                    12 | 13 => {
                        let above = chunk.get_block(x, y + 1, z);
                        if (above & 0xFFE0) == 0x0080 {
                            return;
                        }
                    }
                    _ => return,
                }
                (gen_blocks::LAVA, true)
            }
            Self::Ravine(_) => {
                *found_surface |= id == 2;
                if !matches!(id, 1..=3) {
                    return;
                }
                (gen_blocks::FLOWING_LAVA, false)
            }
        };
        if y <= 10 {
            chunk.set_block(x, y, z, lava);
            return;
        }
        chunk.set_block(x, y, z, gen_blocks::AIR);
        if check_sand_above {
            let above = chunk.get_block(x, y + 1, z);
            if blocks::block_id(above) == 12 {
                let stone = if above == gen_blocks::RED_SAND {
                    gen_blocks::RED_SANDSTONE
                } else {
                    gen_blocks::SANDSTONE
                };
                chunk.set_block(x, y + 1, z, stone);
            }
        }
        if *found_surface && blocks::block_id(chunk.get_block(x, y - 1, z)) == 3 {
            let biome = chunk.biomes[(z << 4) | x];
            let top = tops[biome as usize].unwrap_or_else(|| biome_info(biome).top_block);
            // Ravines preserve the biome's top block metadata. Caves use its default state.
            let restored = match self {
                Self::Ravine(_) => top,
                Self::Cave(_) => blocks::block_id(top) << 4,
            };
            chunk.set_block(x, y - 1, z, restored);
        }
    }
}

struct Bounds {
    min_x: i32,
    max_x: i32,
    min_y: i32,
    max_y: i32,
    min_z: i32,
    max_z: i32,
}

impl Bounds {
    /// Only the outside faces matter. Interior columns check the top and
    /// bottom once each. Height limits keep both probes in the dimension.
    fn touches_liquid(&self, chunk: &ChunkColumn, nether: bool) -> bool {
        let target: u16 = if nether { 0x00A0 } else { 0x0080 };
        let bottom_i = self.min_y - 1;
        let top_i = self.max_y + 1;
        if bottom_i > top_i || top_i < 0 {
            return false;
        }
        let bottom = bottom_i.max(0) as usize;
        let top = top_i.min(255) as usize;
        let top_sec = chunk.sections[top >> 4].as_ref();
        let top_y_off = (top & 15) << 8;
        let bot_sec = chunk.sections[bottom >> 4].as_ref();
        let bot_y_off = (bottom & 15) << 8;
        let min_sy = bottom >> 4;
        let max_sy = top >> 4;

        for x in self.min_x..self.max_x {
            let x_side = x == self.min_x || x == self.max_x - 1;
            let xu = x as usize;
            for z in self.min_z..self.max_z {
                let xz = ((z as usize) << 4) | xu;
                if x_side || z == self.min_z || z == self.max_z - 1 {
                    for sy in (min_sy..=max_sy).rev() {
                        let Some(sec) = chunk.sections[sy].as_ref() else {
                            continue;
                        };
                        let y_hi = if sy == max_sy { top & 15 } else { 15 };
                        let y_lo = if sy == min_sy { bottom & 15 } else { 0 };
                        for ly in (y_lo..=y_hi).rev() {
                            if (sec.states[(ly << 8) | xz] & 0xFFE0) == target {
                                return true;
                            }
                        }
                    }
                } else {
                    if let Some(sec) = top_sec
                        && (sec.states[top_y_off | xz] & 0xFFE0) == target
                    {
                        return true;
                    }
                    if let Some(sec) = bot_sec
                        && (sec.states[bot_y_off | xz] & 0xFFE0) == target
                    {
                        return true;
                    }
                }
            }
        }
        false
    }
}

impl Target<'_> {
    /// A room stops after the first section in range that passes the liquid
    /// check, even if none of its blocks can be replaced.
    pub(super) fn excavate(&mut self, path: &Path, horizontal: f64, vertical: f64, section: Section<'_>) -> bool {
        let origin_x = self.x * 16;
        let origin_z = self.z * 16;
        let center_x = (origin_x + 8) as f64;
        let center_z = (origin_z + 8) as f64;
        if !(path.x >= center_x - 16.0 - horizontal * 2.0
            && path.z >= center_z - 16.0 - horizontal * 2.0
            && path.x <= center_x + 16.0 + horizontal * 2.0
            && path.z <= center_z + 16.0 + horizontal * 2.0)
        {
            return false;
        }

        let nether = section.in_nether();
        let bounds = Bounds {
            min_x: (jmath::floor_double(path.x - horizontal) - origin_x - 1).clamp(0, 16),
            max_x: (jmath::floor_double(path.x + horizontal) - origin_x + 1).clamp(0, 16),
            min_z: (jmath::floor_double(path.z - horizontal) - origin_z - 1).clamp(0, 16),
            max_z: (jmath::floor_double(path.z + horizontal) - origin_z + 1).clamp(0, 16),
            min_y: (jmath::floor_double(path.y - vertical) - 1).max(1),
            max_y: (jmath::floor_double(path.y + vertical) + 1).min(if nether { 120 } else { 248 }),
        };
        if bounds.min_x >= bounds.max_x || bounds.min_z >= bounds.max_z {
            return true;
        }
        if bounds.touches_liquid(self.chunk, nether) {
            return false;
        }

        if bounds.min_y + 1 > bounds.max_y || bounds.max_y < 1 {
            return true;
        }
        let y_start = (bounds.min_y + 1) as usize;
        let y_end = bounds.max_y as usize;

        // Precompute exact per-Z squared normalized offsets and per-Y vertical terms ONCE
        // outside the (x, z) loops, eliminating O(dx*dz*dy) redundant `vdivsd` divisions
        // while preserving bit-for-bit identical IEEE-754 comparisons.
        let mut nz_sq = [0.0f64; 16];
        for z in bounds.min_z..bounds.max_z {
            let nz = ((z + origin_z) as f64 + 0.5 - path.z) / horizontal;
            nz_sq[z as usize] = nz * nz;
        }

        let mut ny_term = [0.0f64; 256];
        let mut eff_min_y = usize::MAX;
        let mut eff_max_y = 0usize;
        match section {
            Section::Cave(_) => {
                for y in y_start..=y_end {
                    let ny = ((y - 1) as f64 + 0.5 - path.y) / vertical;
                    if ny > -0.7 {
                        let sq = ny * ny;
                        if sq < 1.0 {
                            ny_term[y] = sq;
                            if eff_min_y == usize::MAX {
                                eff_min_y = y;
                            }
                            eff_max_y = y;
                        }
                    }
                }
            }
            Section::Ravine(_) => {
                for y in y_start..=y_end {
                    let ny = ((y - 1) as f64 + 0.5 - path.y) / vertical;
                    let term = ny * ny / 6.0;
                    if term < 1.0 {
                        ny_term[y] = term;
                        if eff_min_y == usize::MAX {
                            eff_min_y = y;
                        }
                        eff_max_y = y;
                    }
                }
            }
        }
        if eff_min_y == usize::MAX {
            return true;
        }

        let min_sy = eff_min_y >> 4;
        let max_sy = eff_max_y >> 4;
        for x in bounds.min_x..bounds.max_x {
            let nx = ((x + origin_x) as f64 + 0.5 - path.x) / horizontal;
            let nx_sq = nx * nx;
            if nx_sq >= 1.0 {
                continue;
            }
            let xu = x as usize;
            for z in bounds.min_z..bounds.max_z {
                let horizontal_sq = nx_sq + nz_sq[z as usize];
                if horizontal_sq >= 1.0 {
                    continue;
                }
                let zu = z as usize;
                let mut found_surface = false;
                for sy in (min_sy..=max_sy).rev() {
                    if self.chunk.sections[sy].is_none() {
                        continue;
                    }
                    let y_hi = if sy == max_sy { eff_max_y } else { (sy << 4) + 15 };
                    let y_lo = if sy == min_sy { eff_min_y } else { sy << 4 };
                    match section {
                        Section::Cave(_) => {
                            for y in (y_lo..=y_hi).rev() {
                                if horizontal_sq + ny_term[y] < 1.0 {
                                    section.clear_block(self.chunk, xu, y, zu, &mut found_surface, self.tops);
                                }
                            }
                        }
                        Section::Ravine(ledges) => {
                            for y in (y_lo..=y_hi).rev() {
                                if horizontal_sq * (ledges[y - 1] as f64) + ny_term[y] < 1.0 {
                                    section.clear_block(self.chunk, xu, y, zu, &mut found_surface, self.tops);
                                }
                            }
                        }
                    }
                }
            }
        }
        true
    }
}
