//! WorldGenMinable and terrain helpers. Multi-chunk decoration lives in population/.

use valkyria_core::jmath;

#[cfg(test)]
use crate::block_props;
use crate::{ChunkColumn, SECTIONS_PER_CHUNK, blocks};

#[cfg(test)]
use super::biomes;
use super::gen_blocks;
use super::noise::WorldGenRng;
use super::overworld::OverworldGenerator;

impl OverworldGenerator {
    // ------------------------------------------------------------------------
    // WorldGenMinable and surface decoration
    // ------------------------------------------------------------------------

    #[inline]
    pub(super) fn is_liquid_block(state: u16) -> bool {
        matches!(blocks::block_id(state), 8..=11)
    }

    /// Generates one vanilla `WorldGenMinable` ellipsoid ore vein inside `col` (`WorldGenMinable.java`).
    pub(super) fn generate_ore_vein(
        chunk: &mut ChunkColumn,
        rng: &mut WorldGenRng,
        ore_state: u16,
        vein_size: usize,
        origin_x: i32,
        origin_y: i32,
        origin_z: i32,
        max_solid_y: i32,
    ) {
        let angle = rng.next_f32() * std::f32::consts::PI;
        let y0 = (origin_y + rng.next_int(3) - 2) as f64;
        let y1 = (origin_y + rng.next_int(3) - 2) as f64;
        // Fast skip entire sky-bound ore veins (e.g. Dirt/Gravel/Coal spawned above terrain):
        // `half_r <= vein_size/16 + 0.5`, so if `min(y0,y1) - half_r >= max_solid_y + 1`, every
        // voxel falls in empty air sections. Still advance RNG bit-identically in O(log vein_size).
        let max_half_r = (vein_size as f64) * 0.0625 + 1.0;
        let max_solid_y_next = (max_solid_y + 1) as f64;
        if y0.min(y1) - max_half_r >= max_solid_y_next {
            rng.skip_next_f64_n(vein_size);
            return;
        }
        // WorldGenMinable computes its endpoints in world coordinates
        // using float arithmetic, then widens to double for interpolation.
        // Narrowing local coordinates instead changes veins far from spawn.
        let base_x = chunk.pos.x * 16;
        let base_z = chunk.pos.z * 16;
        let x = (base_x + origin_x) as f32;
        let z = (base_z + origin_z) as f32;
        let dx = jmath::sin(angle) * vein_size as f32 / 8.0;
        let dz = jmath::cos(angle) * vein_size as f32 / 8.0;
        let x0 = (x + dx) as f64 - base_x as f64;
        let x1 = (x - dx) as f64 - base_x as f64;
        let z0 = (z + dz) as f64 - base_z as f64;
        let z1 = (z - dz) as f64 - base_z as f64;
        if x0.max(x1) + max_half_r < 0.0
            || x0.min(x1) - max_half_r >= 16.0
            || z0.max(z1) + max_half_r < 0.0
            || z0.min(z1) - max_half_r >= 16.0
        {
            rng.skip_next_f64_n(vein_size);
            return;
        }

        let vein_size_f32 = vein_size as f32;
        let vein_scale_div16 = (vein_size as f64) * (1.0 / 16.0);
        let dx_tot = x1 - x0;
        let dy_tot = y1 - y0;
        let dz_tot = z1 - z0;
        let max_y_clamp = max_solid_y.min(255);

        // Precomputed `(t as f64, (jmath::sin(PI * t) + 1.0) as f64)` tables for the 5 vanilla
        // ore vein sizes (`7, 8, 9, 17, 33`) -> zero `vdivss` and zero `jmath::sin` per sphere!
        static ORE_SIN_TABLES: std::sync::OnceLock<([[(f64, f64); 33]; 5],)> =
            std::sync::OnceLock::new();
        let (tables,) = ORE_SIN_TABLES.get_or_init(|| {
            const SIZES: [usize; 5] = [7, 8, 9, 17, 33];
            let mut arr = [[(0.0f64, 0.0f64); 33]; 5];
            for (ti, &sz) in SIZES.iter().enumerate() {
                let sz_f = sz as f32;
                for i in 0..sz {
                    let t = (i as f32) / sz_f;
                    arr[ti][i] = (
                        t as f64,
                        (jmath::sin(std::f32::consts::PI * t) + 1.0) as f64,
                    );
                }
            }
            (arr,)
        });
        let precomp: Option<&[(f64, f64)]> = match vein_size {
            7 => Some(&tables[0][..7]),
            8 => Some(&tables[1][..8]),
            9 => Some(&tables[2][..9]),
            17 => Some(&tables[3][..17]),
            33 => Some(&tables[4][..33]),
            _ => None,
        };

        let mut tfs = [0.0f64; 36];
        let mut radii = [0.0f64; 36];
        let mut keep = [true; 36];
        let use_envelope = (1..=36).contains(&vein_size);
        if use_envelope {
            let mut max_r = 0.0f64;
            for i in 0..vein_size {
                let (tf, sin_p1) = if let Some(tab) = precomp {
                    tab[i]
                } else {
                    let t = (i as f32) / vein_size_f32;
                    (
                        t as f64,
                        (jmath::sin(std::f32::consts::PI * t) + 1.0) as f64,
                    )
                };
                tfs[i] = tf;
                let rand_scale = rng.next_f64() * vein_scale_div16;
                let r = (sin_p1 * rand_scale + 1.0) * 0.5;
                radii[i] = r;
                if r > max_r {
                    max_r = r;
                }
            }
            if y0.min(y1) - max_r >= max_solid_y_next {
                return;
            }
            let seg_len = (dx_tot * dx_tot + dy_tot * dy_tot + dz_tot * dz_tot).sqrt();
            const EPS: f64 = 1.0e-5;
            let mut reach_fwd = -1.0e9_f64;
            let mut prev_t = tfs[0];
            for i in 0..vein_size {
                let t = tfs[i];
                reach_fwd -= (t - prev_t).abs() * seg_len;
                prev_t = t;
                let r = radii[i];
                if r + EPS < reach_fwd {
                    keep[i] = false;
                } else if r > reach_fwd {
                    reach_fwd = r;
                }
            }
            let mut reach_bwd = -1.0e9_f64;
            let mut next_t = tfs[vein_size - 1];
            for i in (0..vein_size).rev() {
                let t = tfs[i];
                reach_bwd -= (next_t - t).abs() * seg_len;
                next_t = t;
                let r = radii[i];
                if r + EPS < reach_bwd {
                    keep[i] = false;
                } else if r > reach_bwd {
                    reach_bwd = r;
                }
            }
        }

        for i in 0..vein_size {
            let (tf, half_r) = if use_envelope {
                if !keep[i] {
                    continue;
                }
                (tfs[i], radii[i])
            } else {
                let t = (i as f32) / vein_size_f32;
                let sin_p1 = (jmath::sin(std::f32::consts::PI * t) + 1.0) as f64;
                let rand_scale = rng.next_f64() * vein_scale_div16;
                (t as f64, (sin_p1 * rand_scale + 1.0) * 0.5)
            };
            let cx = x0 + dx_tot * tf;
            let cy = y0 + dy_tot * tf;
            let cz = z0 + dz_tot * tf;

            if cy - half_r >= max_solid_y_next
                || cx + half_r < 0.0
                || cx - half_r >= 16.0
                || cz + half_r < 0.0
                || cz - half_r >= 16.0
            {
                continue;
            }

            let min_x = jmath::floor_double(cx - half_r).max(0);
            let min_y = jmath::floor_double(cy - half_r).max(0);
            let min_z = jmath::floor_double(cz - half_r).max(0);
            let max_x = jmath::floor_double(cx + half_r).min(15);
            let max_y = jmath::floor_double(cy + half_r).min(max_y_clamp);
            let max_z = jmath::floor_double(cz + half_r).min(15);
            if min_x > max_x || min_y > max_y || min_z > max_z {
                continue;
            }
            let min_sy = (min_y as usize) >> 4;
            let max_sy = (max_y as usize) >> 4;
            if chunk.sections[min_sy].is_none()
                && (min_sy == max_sy || chunk.sections[max_sy].is_none())
            {
                continue;
            }

            // Division-free + branchless `cmov` sphere rasterizer with cold exact IEEE-754
            // tie-breaker (`1e-12` band) -> zero `vdivsd` and zero sphere/stone branch mispredicts!
            let hr2 = half_r * half_r;
            let lo_r2 = hr2 * (1.0 - 1.0e-12);
            let hi_r2 = hr2 * (1.0 + 1.0e-12);
            let len_x = (max_x - min_x + 1) as usize;
            let len_z = (max_z - min_z + 1) as usize;

            if len_x <= 8 && len_z <= 8 {
                let mut dx2_arr = [0.0f64; 8];
                let mut min_dx2 = f64::INFINITY;
                for (k, slot) in dx2_arr[..len_x].iter_mut().enumerate() {
                    let dx = ((min_x + k as i32) as f64) + 0.5 - cx;
                    let d2 = dx * dx;
                    *slot = d2;
                    if d2 < min_dx2 {
                        min_dx2 = d2;
                    }
                }
                let mut dz2_arr = [0.0f64; 8];
                let mut min_dz2 = f64::INFINITY;
                for (k, slot) in dz2_arr[..len_z].iter_mut().enumerate() {
                    let dz = ((min_z + k as i32) as f64) + 0.5 - cz;
                    let d2 = dz * dz;
                    *slot = d2;
                    if d2 < min_dz2 {
                        min_dz2 = d2;
                    }
                }
                let dx2_slice = &dx2_arr[..len_x];
                let dz2_slice = &dz2_arr[..len_z];
                let min_ux = min_x as usize;
                let min_uz = min_z as usize;
                let max_dy2 = hi_r2 - min_dz2 - min_dx2;
                let max_dy2_dz2 = hi_r2 - min_dx2;
                if max_dy2 < 0.0 {
                    continue;
                }

                for sy in min_sy..=max_sy {
                    let Some(sec) = chunk.sections[sy].as_mut() else {
                        continue;
                    };
                    let states = &mut *sec.states;
                    let y_lo = min_y.max((sy << 4) as i32);
                    let y_hi = max_y.min(((sy << 4) | 15) as i32);
                    for by in y_lo..=y_hi {
                        let dy = (by as f64) + 0.5 - cy;
                        let dy2 = dy * dy;
                        if dy2 > max_dy2 {
                            continue;
                        }
                        let y_off = ((by as usize) & 15) << 8;
                        for (kz, &dz2) in dz2_slice.iter().enumerate() {
                            let dy2_dz2 = dy2 + dz2;
                            if dy2_dz2 > max_dy2_dz2 {
                                continue;
                            }
                            let rem_lo = lo_r2 - dy2_dz2;
                            let rem_hi = hi_r2 - dy2_dz2;
                            let row =
                                &mut states[(y_off | ((min_uz + kz) << 4) | min_ux)..][..len_x];
                            let mut any_edge = false;
                            for (kx, &dx2) in dx2_slice.iter().enumerate() {
                                let cur = row[kx];
                                let in_lo = dx2 < rem_lo;
                                row[kx] = if in_lo & ((cur >> 4) == 1) {
                                    ore_state
                                } else {
                                    cur
                                };
                                any_edge |= (!in_lo) & (dx2 <= rem_hi);
                            }
                            if any_edge {
                                let ey = dy / half_r;
                                let ez = (((min_z + kz as i32) as f64) + 0.5 - cz) / half_r;
                                let ey2_ez2 = ey * ey + ez * ez;
                                for (kx, &dx2) in dx2_slice.iter().enumerate() {
                                    if dx2 >= rem_lo && dx2 <= rem_hi {
                                        let ex = (((min_x + kx as i32) as f64) + 0.5 - cx) / half_r;
                                        if ex * ex + ey2_ez2 < 1.0 && (row[kx] >> 4) == 1 {
                                            row[kx] = ore_state;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
                for by in min_y..=max_y {
                    let dy = (by as f64) + 0.5 - cy;
                    let dy2 = dy * dy;
                    if dy2 >= hi_r2 {
                        continue;
                    }
                    let uy = by as usize;
                    let Some(sec) = chunk.sections[uy >> 4].as_mut() else {
                        continue;
                    };
                    let y_off = (uy & 15) << 8;
                    let states = &mut *sec.states;
                    for bz in min_z..=max_z {
                        let dz = (bz as f64) + 0.5 - cz;
                        let dy2_dz2 = dy2 + dz * dz;
                        if dy2_dz2 >= hi_r2 {
                            continue;
                        }
                        let yz = y_off | ((bz as usize) << 4);
                        for bx in min_x..=max_x {
                            let dx = (bx as f64) + 0.5 - cx;
                            let sum = dx * dx + dy2_dz2;
                            let inside = if sum < lo_r2 {
                                true
                            } else if sum > hi_r2 {
                                false
                            } else {
                                let ex = dx / half_r;
                                let ey = dy / half_r;
                                let ez = dz / half_r;
                                ex * ex + ey * ey + ez * ez < 1.0
                            };
                            if inside {
                                let idx = yz | (bx as usize);
                                if (states[idx] >> 4) == 1 {
                                    states[idx] = ore_state;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// Generates all vanilla 1.8.9 ore veins matching `BiomeDecorator::generateOres` and
    /// `ChunkProviderSettings` counts, sizes, and Y-ranges.
    pub(super) fn generate_ores_at(
        &self,
        chunk: &mut ChunkColumn,
        rng: &mut WorldGenRng,
        px: i32,
        pz: i32,
    ) {
        let start_x = (px - chunk.pos.x) * 16 + 8;
        let start_z = (pz - chunk.pos.z) * 16 + 8;
        let s = &self.settings;
        // Exact highest Y containing any stone/granite/diorite/andesite (`state >> 4 == 1`).
        // Since `generate_ore_vein` ONLY replaces blocks with `(cur >> 4) == 1` and never creates
        // stone above `max_stone_y`, skipping veins/spheres strictly above `max_stone_y` is 100%
        // bit-exact while eliminating wasted rasterization in water/dirt/air layers above stone!
        let mut max_solid_y = -1i32;
        'find_stone: for sy in (0..SECTIONS_PER_CHUNK).rev() {
            let Some(sec) = chunk.sections[sy].as_ref() else {
                continue;
            };
            let states = &*sec.states;
            for ly in (0..16usize).rev() {
                let row = &states[(ly << 8)..((ly + 1) << 8)];
                if row.iter().any(|&st| (st >> 4) == 1) {
                    max_solid_y = ((sy << 4) | ly) as i32;
                    break 'find_stone;
                }
            }
        }

        let mut gen_standard_ore1 =
            |count: usize, ore: u16, size: usize, min_y: i32, max_y: i32| {
                let (lo, hi) = if max_y < min_y {
                    (max_y, min_y)
                } else if max_y == min_y {
                    if min_y < 255 {
                        (min_y, max_y + 1)
                    } else {
                        (min_y - 1, max_y)
                    }
                } else {
                    (min_y, max_y)
                };
                let span = (hi - lo).max(1);
                for _ in 0..count {
                    let lx = start_x + rng.next_int(16);
                    let ly = rng.next_int(span) + lo;
                    let lz = start_z + rng.next_int(16);
                    Self::generate_ore_vein(chunk, rng, ore, size, lx, ly, lz, max_solid_y);
                }
            };

        gen_standard_ore1(
            s.dirt_count,
            blocks::DIRT,
            s.dirt_size,
            s.dirt_min_height,
            s.dirt_max_height,
        );
        gen_standard_ore1(
            s.gravel_count,
            gen_blocks::GRAVEL,
            s.gravel_size,
            s.gravel_min_height,
            s.gravel_max_height,
        );
        gen_standard_ore1(
            s.diorite_count,
            gen_blocks::DIORITE,
            s.diorite_size,
            s.diorite_min_height,
            s.diorite_max_height,
        );
        gen_standard_ore1(
            s.granite_count,
            gen_blocks::GRANITE,
            s.granite_size,
            s.granite_min_height,
            s.granite_max_height,
        );
        gen_standard_ore1(
            s.andesite_count,
            gen_blocks::ANDESITE,
            s.andesite_size,
            s.andesite_min_height,
            s.andesite_max_height,
        );
        gen_standard_ore1(
            s.coal_count,
            gen_blocks::COAL_ORE,
            s.coal_size,
            s.coal_min_height,
            s.coal_max_height,
        );
        gen_standard_ore1(
            s.iron_count,
            gen_blocks::IRON_ORE,
            s.iron_size,
            s.iron_min_height,
            s.iron_max_height,
        );
        gen_standard_ore1(
            s.gold_count,
            gen_blocks::GOLD_ORE,
            s.gold_size,
            s.gold_min_height,
            s.gold_max_height,
        );
        gen_standard_ore1(
            s.redstone_count,
            gen_blocks::REDSTONE_ORE,
            s.redstone_size,
            s.redstone_min_height,
            s.redstone_max_height,
        );
        gen_standard_ore1(
            s.diamond_count,
            gen_blocks::DIAMOND_ORE,
            s.diamond_size,
            s.diamond_min_height,
            s.diamond_max_height,
        );

        // Exact `genStandardOre2`: triangular distribution for Lapis Lazuli (`center = 16, spread = 16`).
        // (Note: extra surface Gold Ore in Mesa was added in Minecraft 1.10, NOT 1.8.9.)
        for _ in 0..s.lapis_count {
            let lx = start_x + rng.next_int(16);
            let ly =
                rng.next_int(s.lapis_spread) + rng.next_int(s.lapis_spread) + s.lapis_center_height
                    - s.lapis_spread;
            let lz = start_z + rng.next_int(16);
            Self::generate_ore_vein(
                chunk,
                rng,
                gen_blocks::LAPIS_ORE,
                s.lapis_size,
                lx,
                ly,
                lz,
                max_solid_y,
            );
        }
    }

    #[cfg(test)]
    pub(super) fn generate_ores(
        &self,
        chunk: &mut ChunkColumn,
        rng: &mut WorldGenRng,
        center_biome: u8,
    ) {
        self.generate_ores_at(chunk, rng, chunk.pos.x, chunk.pos.z);
        Self::generate_hills_ores(chunk, rng, center_biome);
    }

    #[cfg(test)]
    fn generate_hills_ores(chunk: &mut ChunkColumn, rng: &mut WorldGenRng, center_biome: u8) {
        // Exact `BiomeGenHills` Emerald Ore (`3..=8` single-block veins at Y = 4..32) +
        // Silverfish Monster Egg (`7` veins of size `9` at Y = 0..64), including mutated IDs `131, 162`.
        if matches!(
            center_biome,
            biomes::EXTREME_HILLS
                | biomes::EXTREME_HILLS_PLUS
                | biomes::EXTREME_HILLS_EDGE
                | biomes::EXTREME_HILLS_M
                | biomes::EXTREME_HILLS_PLUS_M
        ) {
            Self::hills_ores_at(chunk, rng, chunk.pos.x, chunk.pos.z);
        }
    }

    pub(super) fn hills_ores_at(chunk: &mut ChunkColumn, rng: &mut WorldGenRng, px: i32, pz: i32) {
        let emerald_count = 3 + rng.next_int(6);
        for _ in 0..emerald_count {
            let lx = rng.next_int(16) as usize;
            let ly = (rng.next_int(28) + 4) as usize;
            let lz = rng.next_int(16) as usize;
            if (px, pz) == (chunk.pos.x, chunk.pos.z)
                && blocks::block_id(chunk.get_block(lx, ly, lz)) == 1
            {
                chunk.set_block(lx, ly, lz, gen_blocks::EMERALD_ORE);
            }
        }
        for _ in 0..7 {
            let lx = rng.next_int(16);
            let ly = rng.next_int(64);
            let lz = rng.next_int(16);
            Self::generate_ore_vein(
                chunk,
                rng,
                gen_blocks::MONSTER_EGG_STONE,
                9,
                lx + 8 + (px - chunk.pos.x) * 16,
                ly,
                lz + 8 + (pz - chunk.pos.z) * 16,
                255,
            );
        }
    }

    /// Returns the highest non-air Y coordinate (`0..256`) at `(lx, lz)`, or `None` if all air.
    #[inline]
    pub(super) fn surface_y(chunk: &ChunkColumn, lx: usize, lz: usize) -> Option<usize> {
        let xz = (lz << 4) | lx;
        for sec_idx in (0..SECTIONS_PER_CHUNK).rev() {
            let Some(sec) = chunk.sections[sec_idx].as_ref() else {
                continue;
            };
            if sec.non_air_count == 0 {
                continue;
            }
            let base_y = sec_idx << 4;
            for ly in (0..16usize).rev() {
                if sec.states[(ly << 8) | xz] != blocks::AIR {
                    return Some(base_y | ly);
                }
            }
        }
        None
    }

    #[inline]
    pub(super) fn is_tree_replaceable(state: u16) -> bool {
        let id = blocks::block_id(state);
        // Exact `WorldGenAbstractTree.func_150523_a` (`WorldGenAbstractTree.java:15-25`):
        // air, leaves, leaves2, sapling, tallgrass, deadbush, flowers, snow layer, vine.
        matches!(id, 0 | 6 | 18 | 31 | 32 | 37 | 38 | 78 | 106 | 161)
    }

    #[cfg(test)]
    pub(super) fn cactus_neighbors_clear(
        chunk: &ChunkColumn,
        lx: usize,
        y: usize,
        lz: usize,
    ) -> bool {
        let ok = |x: usize, z: usize| !block_props(chunk.get_block(x, y, z)).solid_collision;
        (lx == 0 || ok(lx - 1, lz))
            && (lx == 15 || ok(lx + 1, lz))
            && (lz == 0 || ok(lx, lz - 1))
            && (lz == 15 || ok(lx, lz + 1))
    }
}
