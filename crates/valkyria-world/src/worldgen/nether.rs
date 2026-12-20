//! Vanilla 1.8.9 Nether dimension (`ChunkProviderHell`, `MapGenCavesHell`, and `MapGenNetherBridge`).

use valkyria_core::{ChunkPos, jmath};

use crate::ChunkColumn;

use super::biomes;
use super::gen_blocks;
use super::lighting::{compute_chunk_blocklight, compute_chunk_skylight};
use super::noise::{NoiseGeneratorOctaves, WorldGenRng, denormalize_clamp};
mod fortress;
#[cfg(test)]
pub(super) use fortress::{NetherFortressLayout, NetherPieceKind};

// ============================================================================
// 6. Nether Dimension Generator (`ChunkProviderHell.java` + `MapGenCavesHell`)
// ============================================================================

/// Minecraft 1.8.9 Nether terrain & feature generator (`ChunkProviderHell.java`).
///
/// Generates authentic `y = 0..128` netherrack floor & ceiling cavities, bedrock floor/roof,
/// lava sea (`y <= 31`), soul sand & gravel beaches, Nether caves, quartz ore (`153`),
/// crystalline glowstone clusters (`89`), fire (`51`), and Nether mushrooms.
#[derive(Debug, Clone)]
pub struct NetherGenerator {
    seed: i64,
    nether_noise_gen1: NoiseGeneratorOctaves,
    nether_noise_gen2: NoiseGeneratorOctaves,
    nether_noise_gen3: NoiseGeneratorOctaves,
    slowsand_gravel_noise_gen: NoiseGeneratorOctaves,
    netherrack_exclusivity_noise_gen: NoiseGeneratorOctaves,
    // Retained from vanilla `ChunkProviderHell` constructor so RNG consumption stays 1:1.
    #[allow(dead_code)]
    nether_noise_gen6: NoiseGeneratorOctaves,
    #[allow(dead_code)]
    nether_noise_gen7: NoiseGeneratorOctaves,
}

impl NetherGenerator {
    /// Vanilla Nether lava sea level (`y < 32`, i.e., `y <= 31`).
    pub const LAVA_SEA_LEVEL: usize = 32;

    /// Creates a deterministic 1.8.9 Nether generator for `seed`.
    pub fn new(seed: i64) -> Self {
        let mut rng = WorldGenRng::new(seed);
        let nether_noise_gen1 = NoiseGeneratorOctaves::new(&mut rng, 16);
        let nether_noise_gen2 = NoiseGeneratorOctaves::new(&mut rng, 16);
        let nether_noise_gen3 = NoiseGeneratorOctaves::new(&mut rng, 8);
        let slowsand_gravel_noise_gen = NoiseGeneratorOctaves::new(&mut rng, 4);
        let netherrack_exclusivity_noise_gen = NoiseGeneratorOctaves::new(&mut rng, 4);
        let nether_noise_gen6 = NoiseGeneratorOctaves::new(&mut rng, 10);
        let nether_noise_gen7 = NoiseGeneratorOctaves::new(&mut rng, 16);
        Self {
            seed,
            nether_noise_gen1,
            nether_noise_gen2,
            nether_noise_gen3,
            slowsand_gravel_noise_gen,
            netherrack_exclusivity_noise_gen,
            nether_noise_gen6,
            nether_noise_gen7,
        }
    }

    /// Returns the world seed.
    #[inline]
    pub const fn seed(&self) -> i64 {
        self.seed
    }

    /// Exact port of `ChunkProviderHell::initializeNoiseField` (`5x17x5 = 425` samples).
    fn compute_density_field(&self, chunk_x: i32, chunk_z: i32) -> [f64; 425] {
        let x_off = chunk_x * 4;
        let z_off = chunk_z * 4;
        let xz_scale = 684.412f64;
        let y_scale = 2053.236f64;

        // `by == 16` always blends with `fade = (16 - 13) / 3.0 = 1.0`, yielding exact `-10.0`
        // regardless of noise values, so only `by = 0..16` affect the density field.
        let main_masks = [(1u64 << 16) - 1; 25];
        let mut main_arr = [0.0f64; 425];
        self.nether_noise_gen3.generate_noise_octaves_into_masked(
            &mut main_arr,
            x_off,
            0,
            z_off,
            5,
            17,
            5,
            xz_scale / 80.0,
            y_scale / 60.0,
            xz_scale / 80.0,
            &main_masks,
        );

        let mut lower_masks = [0u64; 25];
        let mut upper_masks = [0u64; 25];
        for col in 0..25usize {
            let base = col * 17;
            let mut lm = 0u64;
            let mut um = 0u64;
            for by in 0..16usize {
                let main_t = (main_arr[base + by] / 10.0 + 1.0) / 2.0;
                if main_t <= 1.0 {
                    lm |= 1u64 << by;
                }
                if main_t >= 0.0 {
                    um |= 1u64 << by;
                }
            }
            lower_masks[col] = lm;
            upper_masks[col] = um;
        }

        let mut lower_arr = [0.0f64; 425];
        self.nether_noise_gen1.generate_noise_octaves_into_masked(
            &mut lower_arr,
            x_off,
            0,
            z_off,
            5,
            17,
            5,
            xz_scale,
            y_scale,
            xz_scale,
            &lower_masks,
        );
        let mut upper_arr = [0.0f64; 425];
        self.nether_noise_gen2.generate_noise_octaves_into_masked(
            &mut upper_arr,
            x_off,
            0,
            z_off,
            5,
            17,
            5,
            xz_scale,
            y_scale,
            xz_scale,
            &upper_masks,
        );

        let mut y_curve = [0.0f64; 17];
        for (i, slot) in y_curve.iter_mut().enumerate() {
            let mut val = ((i as f64) * std::f64::consts::PI * 6.0 / 17.0).cos() * 2.0;
            let mut edge = i as f64;
            if i > 8 {
                edge = (16 - i) as f64;
            }
            if edge < 4.0 {
                let d = 4.0 - edge;
                val -= d * d * d * 10.0;
            }
            *slot = val;
        }

        let mut field = [0.0f64; 425];
        for col in 0..25usize {
            let base = col * 17;
            for by in 0..16usize {
                let idx = base + by;
                let lower = lower_arr[idx] / 512.0;
                let upper = upper_arr[idx] / 512.0;
                let main_t = (main_arr[idx] / 10.0 + 1.0) / 2.0;
                let mut d = denormalize_clamp(lower, upper, main_t) - y_curve[by];
                if by > 13 {
                    let fade = ((by - 13) as f32 / 3.0f32) as f64;
                    d = d * (1.0 - fade) + -10.0 * fade;
                }
                field[idx] = d;
            }
            field[base + 16] = -10.0;
        }
        field
    }

    /// Exact port of `ChunkProviderHell::func_180515_a` (netherrack ceiling/floor + lava sea `y <= 31`).
    pub(super) fn set_blocks_in_chunk(&self, chunk_x: i32, chunk_z: i32, chunk: &mut ChunkColumn) {
        let field = self.compute_density_field(chunk_x, chunk_z);

        for cell_x in 0..4usize {
            let x0 = cell_x * 5;
            let x1 = (cell_x + 1) * 5;
            for cell_z in 0..4usize {
                let i00 = (x0 + cell_z) * 17;
                let i01 = (x0 + cell_z + 1) * 17;
                let i10 = (x1 + cell_z) * 17;
                let i11 = (x1 + cell_z + 1) * 17;

                for cell_y in 0..16usize {
                    let mut d00 = field[i00 + cell_y];
                    let mut d01 = field[i01 + cell_y];
                    let mut d10 = field[i10 + cell_y];
                    let mut d11 = field[i11 + cell_y];

                    let dy00 = (field[i00 + cell_y + 1] - d00) * 0.125;
                    let dy01 = (field[i01 + cell_y + 1] - d01) * 0.125;
                    let dy10 = (field[i10 + cell_y + 1] - d10) * 0.125;
                    let dy11 = (field[i11 + cell_y + 1] - d11) * 0.125;

                    for sub_y in 0..8usize {
                        let y = cell_y * 8 + sub_y;
                        let mut dx0 = d00;
                        let mut dx1 = d01;
                        let ddx0 = (d10 - d00) * 0.25;
                        let ddx1 = (d11 - d01) * 0.25;

                        for sub_x in 0..4usize {
                            let lx = cell_x * 4 + sub_x;
                            let ddz = (dx1 - dx0) * 0.25;
                            let mut val = dx0 - ddz;

                            for sub_z in 0..4usize {
                                val += ddz;
                                let lz = cell_z * 4 + sub_z;
                                if val > 0.0 {
                                    chunk.set_block(lx, y, lz, gen_blocks::NETHERRACK);
                                } else if y < Self::LAVA_SEA_LEVEL {
                                    chunk.set_block(lx, y, lz, gen_blocks::LAVA);
                                }
                            }
                            dx0 += ddx0;
                            dx1 += ddx1;
                        }
                        d00 += dy00;
                        d01 += dy01;
                        d10 += dy10;
                        d11 += dy11;
                    }
                }
            }
        }
    }

    /// Exact port of `ChunkProviderHell::func_180516_b`: bedrock floor/ceiling (`y=0..=4` and
    /// `y=123..=127`) + soul sand & gravel beaches bordering the lava sea.
    pub(super) fn build_surfaces(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        rng: &mut WorldGenRng,
        chunk: &mut ChunkColumn,
    ) {
        let scale = 0.03125f64;
        let mut slowsand_noise = [0.0f64; 256];
        self.slowsand_gravel_noise_gen.generate_noise_octaves_into(
            &mut slowsand_noise,
            chunk_x * 16,
            chunk_z * 16,
            0,
            16,
            16,
            1,
            scale,
            scale,
            1.0,
        );
        let mut gravel_noise = [0.0f64; 256];
        self.slowsand_gravel_noise_gen.generate_noise_octaves_into(
            &mut gravel_noise,
            chunk_x * 16,
            109,
            chunk_z * 16,
            16,
            1,
            16,
            scale,
            1.0,
            scale,
        );
        let mut depth_noise = [0.0f64; 256];
        self.netherrack_exclusivity_noise_gen.generate_noise_octaves_into(
            &mut depth_noise,
            chunk_x * 16,
            chunk_z * 16,
            0,
            16,
            16,
            1,
            scale * 2.0,
            scale * 2.0,
            scale * 2.0,
        );

        let sea_plus_one = 64i32; // ChunkProviderHell.java:138 (`worldObj.getSeaLevel() + 1` = 64)
        for lz in 0..16usize {
            for lx in 0..16usize {
                let idx = lz + lx * 16;
                let has_soul_sand = slowsand_noise[idx] + rng.next_f64() * 0.2 > 0.0;
                let has_gravel = gravel_noise[idx] + rng.next_f64() * 0.2 > 0.0;
                let depth = (depth_noise[idx] / 3.0 + 3.0 + rng.next_f64() * 0.25) as i32;
                let mut rem = -1i32;
                let mut top = gen_blocks::NETHERRACK;
                let mut filler = gen_blocks::NETHERRACK;

                for y in (0..=127usize).rev() {
                    let yi = y as i32;
                    if yi >= 127 - rng.next_int(5) || yi <= rng.next_int(5) {
                        chunk.set_block(lx, y, lz, gen_blocks::BEDROCK);
                    } else {
                        let existing = chunk.get_block(lx, y, lz);
                        if existing == gen_blocks::AIR {
                            rem = -1;
                        } else if existing == gen_blocks::NETHERRACK {
                            if rem == -1 {
                                if depth <= 0 {
                                    top = gen_blocks::AIR;
                                    filler = gen_blocks::NETHERRACK;
                                } else if (60..=65).contains(&yi) {
                                    top = gen_blocks::NETHERRACK;
                                    filler = gen_blocks::NETHERRACK;
                                    if has_gravel {
                                        top = gen_blocks::GRAVEL;
                                        filler = gen_blocks::NETHERRACK;
                                    }
                                    if has_soul_sand {
                                        top = gen_blocks::SOUL_SAND;
                                        filler = gen_blocks::SOUL_SAND;
                                    }
                                }

                                if yi < sea_plus_one && top == gen_blocks::AIR {
                                    top = gen_blocks::LAVA;
                                }

                                rem = depth;
                                if yi >= sea_plus_one - 1 {
                                    chunk.set_block(lx, y, lz, top);
                                } else {
                                    chunk.set_block(lx, y, lz, filler);
                                }
                            } else if rem > 0 {
                                rem -= 1;
                                chunk.set_block(lx, y, lz, filler);
                            }
                        }
                    }
                }
            }
        }
    }

    fn carve_nether_caves(&self, chunk_x: i32, chunk_z: i32, chunk: &mut ChunkColumn) {
        super::carvers::caves(self.seed, chunk_x, chunk_z, chunk, super::carvers::Dimension::Nether, &[None; 256]);
    }

    /// Generates one Quartz Ore (`153`) vein replacing Netherrack (`87`).
    fn generate_quartz_vein(
        chunk: &mut ChunkColumn,
        rng: &mut WorldGenRng,
        vein_size: usize,
        origin_x: i32,
        origin_y: i32,
        origin_z: i32,
    ) {
        let angle = rng.next_f32() * std::f32::consts::PI;
        let sin_a = jmath::sin(angle) as f64;
        let cos_a = jmath::cos(angle) as f64;
        let half_len = (vein_size as f64) / 8.0;

        let x0 = (origin_x as f64) + sin_a * half_len;
        let x1 = (origin_x as f64) - sin_a * half_len;
        let z0 = (origin_z as f64) + cos_a * half_len;
        let z1 = (origin_z as f64) - cos_a * half_len;
        let y0 = (origin_y + rng.next_int(3) - 2) as f64;
        let y1 = (origin_y + rng.next_int(3) - 2) as f64;

        for i in 0..vein_size {
            let t = (i as f32) / (vein_size as f32);
            let tf = t as f64;
            let cx = x0 + (x1 - x0) * tf;
            let cy = y0 + (y1 - y0) * tf;
            let cz = z0 + (z1 - z0) * tf;
            let rand_scale = rng.next_f64() * (vein_size as f64) / 16.0;
            let radius = ((jmath::sin(std::f32::consts::PI * t) + 1.0) as f64) * rand_scale + 1.0;

            let min_x = jmath::floor_double(cx - radius / 2.0).max(0);
            let min_y = jmath::floor_double(cy - radius / 2.0).max(5);
            let min_z = jmath::floor_double(cz - radius / 2.0).max(0);
            let max_x = jmath::floor_double(cx + radius / 2.0).min(15);
            let max_y = jmath::floor_double(cy + radius / 2.0).min(122);
            let max_z = jmath::floor_double(cz + radius / 2.0).min(15);

            for bx in min_x..=max_x {
                let dx = ((bx as f64) + 0.5 - cx) / (radius / 2.0);
                if dx * dx < 1.0 {
                    for by in min_y..=max_y {
                        let dy = ((by as f64) + 0.5 - cy) / (radius / 2.0);
                        if dx * dx + dy * dy < 1.0 {
                            for bz in min_z..=max_z {
                                let dz = ((bz as f64) + 0.5 - cz) / (radius / 2.0);
                                if dx * dx + dy * dy + dz * dz < 1.0 {
                                    let (ux, uy, uz) = (bx as usize, by as usize, bz as usize);
                                    if chunk.get_block(ux, uy, uz) == gen_blocks::NETHERRACK {
                                        chunk.set_block(ux, uy, uz, gen_blocks::QUARTZ_ORE);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// Port of `WorldGenGlowStone1.java`: crystalline glowstone (`89`) cluster hanging from
    /// an exposed netherrack ceiling.
    pub(super) fn place_glowstone_cluster(
        chunk: &mut ChunkColumn,
        rng: &mut WorldGenRng,
        lx: usize,
        ly: usize,
        lz: usize,
    ) -> bool {
        if !(1..=14).contains(&lx) || !(1..=14).contains(&lz) || !(15..=120).contains(&ly) {
            return false;
        }
        if chunk.get_block(lx, ly, lz) != gen_blocks::AIR
            || chunk.get_block(lx, ly + 1, lz) != gen_blocks::NETHERRACK
        {
            return false;
        }

        chunk.set_block(lx, ly, lz, gen_blocks::GLOWSTONE);
        const DIRS: [(i32, i32, i32); 6] = [
            (-1, 0, 0),
            (1, 0, 0),
            (0, -1, 0),
            (0, 1, 0),
            (0, 0, -1),
            (0, 0, 1),
        ];
        // Exact `WorldGenGlowStone1.java:24-41` & `WorldGenGlowStone2.java:24-41`:
        // 1500 attempts with triangular `nextInt(8) - nextInt(8)` horizontally and `-nextInt(12)` vertically.
        for _ in 0..1500 {
            let nx = lx as i32 + rng.next_int(8) - rng.next_int(8);
            let ny = ly as i32 - rng.next_int(12);
            let nz = lz as i32 + rng.next_int(8) - rng.next_int(8);
            if !(1..=14).contains(&nx) || !(1..=14).contains(&nz) || !(6..=121).contains(&ny) {
                continue;
            }
            let (ux, uy, uz) = (nx as usize, ny as usize, nz as usize);
            if chunk.get_block(ux, uy, uz) != gen_blocks::AIR {
                continue;
            }
            let mut adj = 0;
            for (dx, dy, dz) in DIRS {
                if chunk.get_block(
                    (nx + dx) as usize,
                    (ny + dy) as usize,
                    (nz + dz) as usize,
                ) == gen_blocks::GLOWSTONE
                {
                    adj += 1;
                    if adj > 1 {
                        break;
                    }
                }
            }
            if adj == 1 {
                chunk.set_block(ux, uy, uz, gen_blocks::GLOWSTONE);
            }
        }
        true
    }

    /// Port of `WorldGenHellLava.java`: places an open (`hidden == false`) or hidden
    /// (`hidden == true`) Nether lava spring inside netherrack.
    fn place_hell_lava_spring(chunk: &mut ChunkColumn, lx: usize, ly: usize, lz: usize, hidden: bool) {
        if !(1..=14).contains(&lx) || !(1..=14).contains(&lz) || !(4..=125).contains(&ly) {
            return;
        }
        if chunk.get_block(lx, ly + 1, lz) != gen_blocks::NETHERRACK {
            return;
        }
        let cur = chunk.get_block(lx, ly, lz);
        if cur != gen_blocks::AIR && cur != gen_blocks::NETHERRACK {
            return;
        }
        let neighbors = [
            chunk.get_block(lx - 1, ly, lz),
            chunk.get_block(lx + 1, ly, lz),
            chunk.get_block(lx, ly, lz - 1),
            chunk.get_block(lx, ly, lz + 1),
            chunk.get_block(lx, ly - 1, lz),
        ];
        let mut netherrack_cnt = 0;
        let mut air_cnt = 0;
        for nb in neighbors {
            if nb == gen_blocks::NETHERRACK {
                netherrack_cnt += 1;
            } else if nb == gen_blocks::AIR {
                air_cnt += 1;
            }
        }
        if (!hidden && netherrack_cnt == 4 && air_cnt == 1) || netherrack_cnt == 5 {
            chunk.set_block(lx, ly, lz, gen_blocks::FLOWING_LAVA);
        }
    }

    /// Decorates a Nether chunk with Lava Springs (`8` open + `16` hidden), Quartz Ore (`153`),
    /// Glowstone clusters (`89`), Fire (`51`), and Nether mushrooms (`39`, `40`).
    fn decorate_chunk(&self, chunk_x: i32, chunk_z: i32, chunk: &mut ChunkColumn) {
        let mut rng = WorldGenRng::new(self.seed);
        let x_mul = (rng.next_long() / 2).wrapping_mul(2).wrapping_add(1);
        let z_mul = (rng.next_long() / 2).wrapping_mul(2).wrapping_add(1);
        let pop_seed = (chunk_x as i64)
            .wrapping_mul(x_mul)
            .wrapping_add((chunk_z as i64).wrapping_mul(z_mul))
            ^ self.seed;
        rng.set_seed(pop_seed);

        // 0. Open Nether Lava Springs (`ChunkProviderHell.java:303-306`: 8 attempts at Y = 4..124).
        for _ in 0..8 {
            let lx = (rng.next_int(14) + 1) as usize;
            let ly = (rng.next_int(120) + 4) as usize;
            let lz = (rng.next_int(14) + 1) as usize;
            Self::place_hell_lava_spring(chunk, lx, ly, lz, false);
        }

        // 1. Fire patches (`WorldGenFire.java:12-18`: 64 triangular tries per cluster, no edge clamping).
        let fire_bound = rng.next_int(10) + 1;
        let fire_patches = rng.next_int(fire_bound) + 2;
        for _ in 0..fire_patches {
            let cx = rng.next_int(16);
            let cy = rng.next_int(120) + 4;
            let cz = rng.next_int(16);
            for _ in 0..64 {
                let tx = cx + rng.next_int(8) - rng.next_int(8);
                let ty = cy + rng.next_int(4) - rng.next_int(4);
                let tz = cz + rng.next_int(8) - rng.next_int(8);
                if !(0..16).contains(&tx) || !(0..16).contains(&tz) || !(2..126).contains(&ty) {
                    continue;
                }
                let (lx, ly, lz) = (tx as usize, ty as usize, tz as usize);
                if chunk.get_block(lx, ly, lz) == gen_blocks::AIR
                    && chunk.get_block(lx, ly - 1, lz) == gen_blocks::NETHERRACK
                {
                    chunk.set_block(lx, ly, lz, gen_blocks::FIRE);
                }
            }
        }

        // 2. Hanging Glowstone Clusters (`WorldGenGlowStone1` & `WorldGenGlowStone2`).
        let glow_bound = rng.next_int(10) + 1;
        let mut glow_attempts = rng.next_int(glow_bound) + 12;
        let mut placed_glow = 0;
        while glow_attempts > 0 && placed_glow < 4 {
            glow_attempts -= 1;
            let lx = (rng.next_int(12) + 2) as usize;
            let lz = (rng.next_int(12) + 2) as usize;
            let start_y = (rng.next_int(80) + 38) as usize;
            // Walk up to find a ceiling air block directly below netherrack.
            for y in start_y..=120 {
                if chunk.get_block(lx, y, lz) == gen_blocks::AIR
                    && chunk.get_block(lx, y + 1, lz) == gen_blocks::NETHERRACK
                {
                    if Self::place_glowstone_cluster(chunk, &mut rng, lx, y, lz) {
                        placed_glow += 1;
                    }
                    break;
                }
            }
        }

        // 3. Nether Quartz Ore (`16` veins of size `14` at Y = 10..118).
        for _ in 0..16 {
            let lx = rng.next_int(16);
            let ly = rng.next_int(108) + 10;
            let lz = rng.next_int(16);
            Self::generate_quartz_vein(chunk, &mut rng, 14, lx, ly, lz);
        }

        // 4. Hidden Nether Lava Springs (`ChunkProviderHell.java:338-341`: 16 attempts at Y = 10..118).
        for _ in 0..16 {
            let lx = (rng.next_int(14) + 1) as usize;
            let ly = (rng.next_int(108) + 10) as usize;
            let lz = (rng.next_int(14) + 1) as usize;
            Self::place_hell_lava_spring(chunk, lx, ly, lz, true);
        }

        // 5. Brown & Red Mushrooms on Netherrack ledges.
        for mush in [gen_blocks::BROWN_MUSHROOM, gen_blocks::RED_MUSHROOM] {
            if rng.next_bool() {
                for _ in 0..4 {
                    let lx = rng.next_int(16) as usize;
                    let ly = (rng.next_int(110) + 8) as usize;
                    let lz = rng.next_int(16) as usize;
                    if chunk.get_block(lx, ly, lz) == gen_blocks::AIR
                        && chunk.get_block(lx, ly - 1, lz) == gen_blocks::NETHERRACK
                    {
                        chunk.set_block(lx, ly, lz, mush);
                    }
                }
            }
        }
    }

    /// Returns `Some("Blaze")` when `(wx, wy, wz)` lies inside a generated Nether Fortress
    /// (`is_in_nether_fortress`), or `None` outside Nether Fortresses.
    pub fn spawner_entity_at(&self, wx: i32, wy: i32, wz: i32) -> Option<&'static str> {
        if self.is_in_nether_fortress(wx, wy, wz) {
            Some("Blaze")
        } else {
            None
        }
    }

    /// Generates the raw unpopulated Minecraft 1.8.9 Nether `ChunkColumn` matching
    /// `ChunkProviderHell::provideChunk` (`set_blocks_in_chunk` + `build_surfaces` +
    /// `carve_nether_caves`, skipping decoration and fortress bridges).
    pub fn generate_raw_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumn {
        let mut chunk = ChunkColumn::new(ChunkPos::new(chunk_x, chunk_z));
        chunk.has_sky = false;
        chunk.biomes.fill(biomes::HELL);

        let mut rng = WorldGenRng::new(
            (chunk_x as i64)
                .wrapping_mul(341_873_128_712)
                .wrapping_add((chunk_z as i64).wrapping_mul(132_897_987_541)),
        );

        self.set_blocks_in_chunk(chunk_x, chunk_z, &mut chunk);
        self.build_surfaces(chunk_x, chunk_z, &mut rng, &mut chunk);
        self.carve_nether_caves(chunk_x, chunk_z, &mut chunk);
        chunk
    }

    /// Generates a deterministic Minecraft 1.8.9 Nether `ChunkColumn` (`has_sky = false`, biome `8`).
    pub fn generate_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumn {
        let mut chunk = self.generate_raw_chunk(chunk_x, chunk_z);
        self.generate_nether_bridges(chunk_x, chunk_z, &mut chunk);
        self.decorate_chunk(chunk_x, chunk_z, &mut chunk);
        compute_chunk_skylight(&mut chunk);
        compute_chunk_blocklight(&mut chunk);

        chunk.dirty = true;
        chunk
    }

    /// Finds a safe dry ledge `[x, y, z]` above the lava sea (`y >= 33`) near `(0, 0)`.
    pub fn find_spawn_point(&self) -> [i32; 3] {
        for r in 0..=8i32 {
            for cx in -r..=r {
                for cz in -r..=r {
                    if cx.abs() != r && cz.abs() != r {
                        continue;
                    }
                    let chunk = self.generate_chunk(cx, cz);
                    for lx in [8usize, 4, 12, 2, 14] {
                        for lz in [8usize, 4, 12, 2, 14] {
                            for y in 33..=110usize {
                                let below = chunk.get_block(lx, y - 1, lz);
                                let feet = chunk.get_block(lx, y, lz);
                                let head = chunk.get_block(lx, y + 1, lz);
                                if matches!(
                                    below,
                                    gen_blocks::NETHERRACK
                                        | gen_blocks::SOUL_SAND
                                        | gen_blocks::GRAVEL
                                ) && feet == gen_blocks::AIR
                                    && head == gen_blocks::AIR
                                {
                                    return [cx * 16 + lx as i32, y as i32, cz * 16 + lz as i32];
                                }
                            }
                        }
                    }
                }
            }
        }
        [0, 64, 0]
    }
}

