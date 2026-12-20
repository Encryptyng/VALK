//! Vanilla 1.8.9 End dimension (`ChunkProviderEnd`, `WorldGenSpikes`, and Exit Portal).

use valkyria_core::ChunkPos;

use crate::ChunkColumn;

use super::biomes;
use super::gen_blocks;
use super::lighting::{compute_chunk_blocklight, compute_chunk_skylight};
use super::noise::{NoiseGeneratorOctaves, WorldGenRng, denormalize_clamp};
use super::set_world_block_in_y_range;

#[cfg(test)]
mod population_tests;

// ============================================================================
// 7. End Dimension Generator (`ChunkProviderEnd.java` + Pillars)
// ============================================================================

/// Fixed-capacity `Copy` descriptor list of all generated 1.8.9 End obsidian pillars
/// `[wx, wz, radius, top_y]` (`WorldGenSpikes`), removing the legacy 10-pillar truncation while
/// remaining 100% compatible with `*end_gen.pillars()` callers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndPillars {
    items: [[i32; 4]; 169],
    len: usize,
}

impl EndPillars {
    const fn empty() -> Self {
        Self {
            items: [[0i32; 4]; 169],
            len: 0,
        }
    }

    fn push(&mut self, item: [i32; 4]) {
        if self.len < self.items.len() {
            self.items[self.len] = item;
            self.len += 1;
        }
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub fn as_slice(&self) -> &[[i32; 4]] {
        &self.items[..self.len]
    }

    #[inline]
    pub fn iter(&self) -> std::slice::Iter<'_, [i32; 4]> {
        self.as_slice().iter()
    }
}

impl std::ops::Deref for EndPillars {
    type Target = [[i32; 4]];

    #[inline]
    fn deref(&self) -> &Self::Target {
        self.as_slice()
    }
}

/// By-value iterator over [`EndPillars`].
#[derive(Debug, Clone)]
pub struct EndPillarsIntoIter {
    pillars: EndPillars,
    idx: usize,
}

impl Iterator for EndPillarsIntoIter {
    type Item = [i32; 4];

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.idx < self.pillars.len {
            let item = self.pillars.items[self.idx];
            self.idx += 1;
            Some(item)
        } else {
            None
        }
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let rem = self.pillars.len - self.idx;
        (rem, Some(rem))
    }
}

impl ExactSizeIterator for EndPillarsIntoIter {}

impl IntoIterator for EndPillars {
    type Item = [i32; 4];
    type IntoIter = EndPillarsIntoIter;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        EndPillarsIntoIter { pillars: self, idx: 0 }
    }
}

impl<'a> IntoIterator for &'a EndPillars {
    type Item = &'a [i32; 4];
    type IntoIter = std::slice::Iter<'a, [i32; 4]>;

    #[inline]
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Minecraft 1.8.9 End dimension generator (`ChunkProviderEnd.java`).
///
/// Generates the central End Stone (`121`) floating island around `(0, 0)`, deterministic
/// 1.8.9 `WorldGenSpikes` random Obsidian (`49`) pillars capped with Bedrock (`7`), and the
/// fixed `(100, 48, 0)` `5×5` Obsidian spawn platform. Per vanilla 1.8.9 (`EntityDragon.java:525`),
/// no Exit Portal is pre-generated during chunk generation — it is created when the Ender Dragon dies.
#[derive(Debug, Clone)]
pub struct EndGenerator {
    seed: i64,
    noise_gen1: NoiseGeneratorOctaves,
    noise_gen2: NoiseGeneratorOctaves,
    noise_gen3: NoiseGeneratorOctaves,
    // Retained from vanilla `ChunkProviderEnd` constructor so RNG consumption stays 1:1.
    #[allow(dead_code)]
    noise_gen4: NoiseGeneratorOctaves,
    #[allow(dead_code)]
    noise_gen5: NoiseGeneratorOctaves,
    /// Complete list of ALL generated 1.8.9 `WorldGenSpikes` pillar descriptors `[wx, wz, radius, top_y]`
    /// (no 10-pillar cap!) for Ender Crystal spawning and inspection.
    pillars: EndPillars,
    /// Complete deterministic list of 1.8.9 `WorldGenSpikes` random End pillars `[wx, wz, radius, top_y, base_y]`.
    spikes: Vec<[i32; 5]>,
    crystal_yaws: Vec<f32>,
    dragon_yaw: f32,
    /// EntityDragon generates its exit portal at Y=64.
    portal_y: i32,
}

impl EndGenerator {
    /// Fixed vanilla 1.8.9 End spawn coordinate (`WorldProviderEnd.getSpawnCoordinate`: `(100, 50, 0)`).
    pub const SPAWN_POS: [i32; 3] = [100, 50, 0];

    /// Reproducible End population for the integrated server. Unlike the
    /// Overworld, ChunkProviderEnd.populate never reseeds the world's Random
    /// per chunk. Keep a single stream and a stable row order over the island.
    pub fn new(seed: i64) -> Self {
        let chunks = (-6..=6).flat_map(|z| (-6..=6).map(move |x| (x, z)));
        Self::with_population(seed, &mut WorldGenRng::new(seed), chunks)
    }

    fn with_population(seed: i64, random: &mut WorldGenRng, chunks: impl IntoIterator<Item = (i32, i32)>) -> Self {
        let mut terrain = WorldGenRng::new(seed);
        let mut end = Self {
            seed,
            noise_gen1: NoiseGeneratorOctaves::new(&mut terrain, 16),
            noise_gen2: NoiseGeneratorOctaves::new(&mut terrain, 16),
            noise_gen3: NoiseGeneratorOctaves::new(&mut terrain, 8),
            noise_gen4: NoiseGeneratorOctaves::new(&mut terrain, 10),
            noise_gen5: NoiseGeneratorOctaves::new(&mut terrain, 16),
            pillars: EndPillars::empty(),
            spikes: Vec::new(),
            crystal_yaws: Vec::new(),
            dragon_yaw: 0.0,
            portal_y: 64,
        };
        let mut density = std::collections::HashMap::new();
        for (cx, cz) in chunks {
            Self::advance_ore_rng(random);
            if random.next_int(5) == 0 {
                let x = cx * 16 + random.next_int(16) + 8;
                let z = cz * 16 + random.next_int(16) + 8;
                end.try_spike(x, z, random, &mut density);
            }
            if (cx, cz) == (0, 0) {
                end.dragon_yaw = random.next_f32() * 360.0;
            }
        }
        end
    }

    /// BiomeEndDecorator.generateOres still runs in The End. WorldGenMinable
    /// replaces only ordinary stone, so these calls have no block writes. Keep
    /// bounded draws (including rare rejections) and skip only the fixed count
    /// of nextDouble calls, one per vein step.
    fn advance_ore_rng(rng: &mut WorldGenRng) {
        let s = super::ChunkProviderSettings::vanilla_189();
        let ores = [
            (s.dirt_count, s.dirt_size, s.dirt_max_height - s.dirt_min_height),
            (s.gravel_count, s.gravel_size, s.gravel_max_height - s.gravel_min_height),
            (
                s.diorite_count,
                s.diorite_size,
                s.diorite_max_height - s.diorite_min_height,
            ),
            (
                s.granite_count,
                s.granite_size,
                s.granite_max_height - s.granite_min_height,
            ),
            (
                s.andesite_count,
                s.andesite_size,
                s.andesite_max_height - s.andesite_min_height,
            ),
            (s.coal_count, s.coal_size, s.coal_max_height - s.coal_min_height),
            (s.iron_count, s.iron_size, s.iron_max_height - s.iron_min_height),
            (s.gold_count, s.gold_size, s.gold_max_height - s.gold_min_height),
            (
                s.redstone_count,
                s.redstone_size,
                s.redstone_max_height - s.redstone_min_height,
            ),
            (
                s.diamond_count,
                s.diamond_size,
                s.diamond_max_height - s.diamond_min_height,
            ),
            (s.lapis_count, s.lapis_size, s.lapis_spread),
        ];
        for (i, (count, size, span)) in ores.iter().copied().enumerate() {
            for _ in 0..count {
                rng.next_int(16);
                rng.next_int(span);
                if i == ores.len() - 1 {
                    // Lapis uses genStandardOre2 with a triangular Y distribution.
                    rng.next_int(span);
                }
                rng.next_int(16);
                rng.next_f32();
                rng.next_int(3);
                rng.next_int(3);
                rng.skip_next_f64_n(size);
            }
        }
    }

    fn try_spike(
        &mut self,
        x: i32,
        z: i32,
        rng: &mut WorldGenRng,
        cache: &mut std::collections::HashMap<(i32, i32), [f64; 297]>,
    ) {
        let chunk = (x.div_euclid(16), z.div_euclid(16));
        let field = cache
            .entry(chunk)
            .or_insert_with(|| self.compute_density_field(chunk.0, chunk.1));
        let Some(base) = Self::surface_y_from_field(field, x.rem_euclid(16) as usize, z.rem_euclid(16) as usize) else {
            // WorldGenSpikes checks for End Stone before drawing height/radius.
            return;
        };
        // Account for writes from earlier decorators, including neighboring
        // chunks whose footprints cross the current chunk boundary.
        let occupied = |wx: i32, wz: i32, wy: i32, surface: bool| {
            self.spikes.iter().any(|&[px, pz, r, top, bottom]| {
                let dx = wx - px;
                let dz = wz - pz;
                let last = if dx == 0 && dz == 0 { top } else { top - 1 };
                dx * dx + dz * dz <= r * r + 1 && last >= wy && (surface || bottom <= wy)
            })
        };
        if occupied(x, z, base - 1, true) {
            return;
        }
        let top = base + rng.next_int(32) + 6;
        let radius = rng.next_int(4) + 1;
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz > radius * radius + 1 {
                    continue;
                }
                let (wx, wz) = (x + dx, z + dz);
                let key = (wx.div_euclid(16), wz.div_euclid(16));
                let field = cache
                    .entry(key)
                    .or_insert_with(|| self.compute_density_field(key.0, key.1));
                if occupied(wx, wz, base - 1, false)
                    || Self::density_at_local(
                        field,
                        wx.rem_euclid(16) as usize,
                        (base - 1) as usize,
                        wz.rem_euclid(16) as usize,
                    ) <= 0.0
                {
                    return;
                }
            }
        }
        self.crystal_yaws.push(rng.next_f32() * 360.0);
        self.pillars.push([x, z, radius, top]);
        self.spikes.push([x, z, radius, top, base]);
    }

    /// Yaw from the origin decorator, after its optional spike attempt.
    pub const fn dragon_yaw(&self) -> f32 {
        self.dragon_yaw
    }

    /// Crystal spawn rotations in the same order as `pillars()`.
    pub fn crystal_yaws(&self) -> &[f32] {
        &self.crystal_yaws
    }

    /// Returns the world seed.
    #[inline]
    pub const fn seed(&self) -> i64 {
        self.seed
    }

    /// Returns ALL generated Obsidian pillar descriptors `[wx, wz, radius, top_y]` (no 10-pillar cap!)
    /// so every End spike receives an Ender Crystal on the server.
    #[inline]
    pub const fn pillars(&self) -> &EndPillars {
        &self.pillars
    }

    /// Returns all deterministic 1.8.9 `WorldGenSpikes` End pillars `[wx, wz, radius, top_y, base_y]`.
    #[inline]
    pub fn spikes(&self) -> &[[i32; 5]] {
        &self.spikes
    }

    /// Returns the deterministic surface Y for the central Exit Portal Frame at `(0, portal_y, 0)`.
    #[inline]
    pub const fn portal_y(&self) -> i32 {
        self.portal_y
    }

    /// Returns the central Exit Portal Frame origin `[0, portal_y, 0]`.
    #[inline]
    pub const fn exit_portal_origin(&self) -> [i32; 3] {
        [0, self.portal_y, 0]
    }

    /// Exact port of `ChunkProviderEnd::initializeNoiseField` (`3x33x3 = 297` samples).
    fn compute_density_field(&self, chunk_x: i32, chunk_z: i32) -> [f64; 297] {
        let x_off = chunk_x * 2;
        let z_off = chunk_z * 2;
        let xz_scale = 684.412f64 * 2.0;
        let y_scale = 684.412f64;

        // Provable-sign bound: `|lower/512|, |upper/512| <= 1.5 * 65535 / 512 < 192.0`,
        // `island <= 80.0`, so `d_raw <= 264.0`. For `by >= 20`, `top_fade >= 6/64`, so
        // `d <= 264 * (58/64) - 3000 * (6/64) = -42.0 < 0.0` strictly. Thus all cells
        // `cell_y >= 20` have all 8 corners `< 0.0` (always air), and only `by = 0..=20`
        // can affect any sign or surface interpolation (`cell_y <= 19` uses `by <= 20`).
        let main_masks = [(1u64 << 21) - 1; 9];
        let mut main_arr = [0.0f64; 297];
        self.noise_gen3.generate_noise_octaves_into_masked(
            &mut main_arr,
            x_off,
            0,
            z_off,
            3,
            33,
            3,
            xz_scale / 80.0,
            y_scale / 160.0,
            xz_scale / 80.0,
            &main_masks,
        );

        let mut lower_masks = [0u64; 9];
        let mut upper_masks = [0u64; 9];
        for col in 0..9usize {
            let base = col * 33;
            let mut lm = 0u64;
            let mut um = 0u64;
            for by in 0..=20usize {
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

        let mut lower_arr = [0.0f64; 297];
        self.noise_gen1.generate_noise_octaves_into_masked(
            &mut lower_arr,
            x_off,
            0,
            z_off,
            3,
            33,
            3,
            xz_scale,
            y_scale,
            xz_scale,
            &lower_masks,
        );
        let mut upper_arr = [0.0f64; 297];
        self.noise_gen2.generate_noise_octaves_into_masked(
            &mut upper_arr,
            x_off,
            0,
            z_off,
            3,
            33,
            3,
            xz_scale,
            y_scale,
            xz_scale,
            &upper_masks,
        );

        let mut field = [-1000.0f64; 297];
        for bx in 0..3usize {
            for bz in 0..3usize {
                let base = (bx * 3 + bz) * 33;
                let fx = (bx as i32 + x_off) as f32;
                let fz = (bz as i32 + z_off) as f32;
                let mut island = 100.0f32 - (fx * fx + fz * fz).sqrt() * 8.0f32;
                island = island.clamp(-100.0, 80.0);

                for by in 0..=20usize {
                    let idx = base + by;
                    let lower = lower_arr[idx] / 512.0;
                    let upper = upper_arr[idx] / 512.0;
                    let main_t = (main_arr[idx] / 10.0 + 1.0) / 2.0;
                    let mut d = denormalize_clamp(lower, upper, main_t) - 8.0 + (island as f64);

                    if by > 14 {
                        let top_fade = (((by - 14) as f32) / 64.0f32).clamp(0.0, 1.0) as f64;
                        d = d * (1.0 - top_fade) + -3000.0 * top_fade;
                    }
                    if by < 8 {
                        let bot_fade = ((8 - by) as f32 / 7.0f32) as f64;
                        d = d * (1.0 - bot_fade) + -30.0 * bot_fade;
                    }
                    field[idx] = d;
                }
            }
        }
        field
    }

    /// Evaluates the exact trilinear End density at chunk-local `(lx, wy, lz)` from a cached
    /// `compute_density_field` array (matching `set_blocks_in_chunk`: `val > 0.0` => `END_STONE`).
    #[inline]
    fn density_at_local(field: &[f64; 297], lx: usize, wy: usize, lz: usize) -> f64 {
        let cell_x = lx / 8;
        let cell_z = lz / 8;
        let cell_y = wy / 4;
        let sub_x = (lx % 8) as f64 * 0.125;
        let sub_z = (lz % 8) as f64 * 0.125;
        let sub_y = (wy % 4) as f64;

        let i00 = (cell_x * 3 + cell_z) * 33;
        let i01 = (cell_x * 3 + cell_z + 1) * 33;
        let i10 = ((cell_x + 1) * 3 + cell_z) * 33;
        let i11 = ((cell_x + 1) * 3 + cell_z + 1) * 33;

        let d00 = field[i00 + cell_y];
        let d01 = field[i01 + cell_y];
        let d10 = field[i10 + cell_y];
        let d11 = field[i11 + cell_y];
        let dy00 = (field[i00 + cell_y + 1] - d00) * 0.25;
        let dy01 = (field[i01 + cell_y + 1] - d01) * 0.25;
        let dy10 = (field[i10 + cell_y + 1] - d10) * 0.25;
        let dy11 = (field[i11 + cell_y + 1] - d11) * 0.25;

        let v00 = d00 + dy00 * sub_y;
        let v01 = d01 + dy01 * sub_y;
        let v10 = d10 + dy10 * sub_y;
        let v11 = d11 + dy11 * sub_y;
        let vx0 = v00 + (v10 - v00) * sub_x;
        let vx1 = v01 + (v11 - v01) * sub_x;
        vx0 + (vx1 - vx0) * sub_z
    }

    /// Computes exact End Stone surface Y (`top solid block + 1`) from a cached density field.
    fn surface_y_from_field(field: &[f64; 297], lx: usize, lz: usize) -> Option<i32> {
        let cell_x = lx / 8;
        let cell_z = lz / 8;
        let sub_x = (lx % 8) as f64 * 0.125;
        let sub_z = (lz % 8) as f64 * 0.125;

        let i00 = (cell_x * 3 + cell_z) * 33;
        let i01 = (cell_x * 3 + cell_z + 1) * 33;
        let i10 = ((cell_x + 1) * 3 + cell_z) * 33;
        let i11 = ((cell_x + 1) * 3 + cell_z + 1) * 33;

        for cell_y in (0..32usize).rev() {
            let d00 = field[i00 + cell_y];
            let d01 = field[i01 + cell_y];
            let d10 = field[i10 + cell_y];
            let d11 = field[i11 + cell_y];
            let dy00 = (field[i00 + cell_y + 1] - d00) * 0.25;
            let dy01 = (field[i01 + cell_y + 1] - d01) * 0.25;
            let dy10 = (field[i10 + cell_y + 1] - d10) * 0.25;
            let dy11 = (field[i11 + cell_y + 1] - d11) * 0.25;
            for sub_y in (0..4usize).rev() {
                let sf = sub_y as f64;
                let v00 = d00 + dy00 * sf;
                let v01 = d01 + dy01 * sf;
                let v10 = d10 + dy10 * sf;
                let v11 = d11 + dy11 * sf;
                let vx0 = v00 + (v10 - v00) * sub_x;
                let vx1 = v01 + (v11 - v01) * sub_x;
                let val = vx0 + (vx1 - vx0) * sub_z;
                if val > 0.0 {
                    return Some((cell_y * 4 + sub_y) as i32 + 1);
                }
            }
        }
        None
    }

    /// Exact port of `ChunkProviderEnd::func_180520_a` (`16x128x16` End Stone island).
    fn set_blocks_in_chunk(&self, chunk_x: i32, chunk_z: i32, chunk: &mut ChunkColumn) {
        let field = self.compute_density_field(chunk_x, chunk_z);

        for cell_x in 0..2usize {
            let x0 = cell_x * 3;
            let x1 = (cell_x + 1) * 3;
            for cell_z in 0..2usize {
                let i00 = (x0 + cell_z) * 33;
                let i01 = (x0 + cell_z + 1) * 33;
                let i10 = (x1 + cell_z) * 33;
                let i11 = (x1 + cell_z + 1) * 33;

                for cell_y in 0..32usize {
                    let mut d00 = field[i00 + cell_y];
                    let mut d01 = field[i01 + cell_y];
                    let mut d10 = field[i10 + cell_y];
                    let mut d11 = field[i11 + cell_y];

                    let dy00 = (field[i00 + cell_y + 1] - d00) * 0.25;
                    let dy01 = (field[i01 + cell_y + 1] - d01) * 0.25;
                    let dy10 = (field[i10 + cell_y + 1] - d10) * 0.25;
                    let dy11 = (field[i11 + cell_y + 1] - d11) * 0.25;

                    for sub_y in 0..4usize {
                        let y = cell_y * 4 + sub_y;
                        let mut dx0 = d00;
                        let mut dx1 = d01;
                        let ddx0 = (d10 - d00) * 0.125;
                        let ddx1 = (d11 - d01) * 0.125;

                        for sub_x in 0..8usize {
                            let lx = cell_x * 8 + sub_x;
                            let mut val = dx0;
                            let ddz = (dx1 - dx0) * 0.125;

                            for sub_z in 0..8usize {
                                let lz = cell_z * 8 + sub_z;
                                if val > 0.0 {
                                    chunk.set_block(lx, y, lz, gen_blocks::END_STONE);
                                }
                                val += ddz;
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

    #[inline]
    fn set_end_world_block(chunk: &mut ChunkColumn, chunk_x: i32, chunk_z: i32, wx: i32, wy: i32, wz: i32, state: u16) {
        set_world_block_in_y_range(chunk, chunk_x, chunk_z, wx, wy, wz, 0, 256, state);
    }

    /// Places any 1.8.9 `WorldGenSpikes` Obsidian (`49`) pillars with Bedrock (`7`) cap overlapping `(chunk_x, chunk_z)`.
    fn place_obsidian_pillars(&self, chunk_x: i32, chunk_z: i32, chunk: &mut ChunkColumn) {
        let c_x0 = chunk_x * 16;
        let c_x1 = c_x0 + 15;
        let c_z0 = chunk_z * 16;
        let c_z1 = c_z0 + 15;

        for &[px, pz, radius, top_y, base_y] in &self.spikes {
            if px + radius < c_x0 || px - radius > c_x1 || pz + radius < c_z0 || pz - radius > c_z1 {
                continue;
            }
            let r2 = radius * radius + 1;
            let min_x = (px - radius).max(c_x0);
            let max_x = (px + radius).min(c_x1);
            let min_z = (pz - radius).max(c_z0);
            let max_z = (pz + radius).min(c_z1);

            for wx in min_x..=max_x {
                let dx = wx - px;
                for wz in min_z..=max_z {
                    let dz = wz - pz;
                    if dx * dx + dz * dz <= r2 {
                        let lx = (wx - c_x0) as usize;
                        let lz = (wz - c_z0) as usize;
                        let start_y = base_y.min(top_y).max(0);
                        for y in start_y..top_y {
                            chunk.set_block(lx, y as usize, lz, gen_blocks::OBSIDIAN);
                        }
                    }
                }
            }
            // WorldGenSpikes writes the bedrock at the crystal's own Y.
            // The first EntityEnderCrystal.onUpdate replaces it with fire.
            Self::set_end_world_block(chunk, chunk_x, chunk_z, px, top_y, pz, gen_blocks::BEDROCK);
        }
    }

    /// Places the fixed vanilla 1.8.9 `5×5` Obsidian spawn platform at `x in 98..=102, y = 48, z in -2..=2`
    /// with 3 blocks of cleared air above (`y = 49..=51`), matching `Teleporter.placeInPortal` / `WorldProviderEnd`.
    fn place_spawn_platform(&self, chunk_x: i32, chunk_z: i32, chunk: &mut ChunkColumn) {
        let c_x0 = chunk_x * 16;
        let c_x1 = c_x0 + 15;
        let c_z0 = chunk_z * 16;
        let c_z1 = c_z0 + 15;
        if c_x1 < 98 || c_x0 > 102 || c_z1 < -2 || c_z0 > 2 {
            return;
        }
        for wx in 98..=102i32 {
            for wz in -2..=2i32 {
                Self::set_end_world_block(chunk, chunk_x, chunk_z, wx, 48, wz, gen_blocks::OBSIDIAN);
                for wy in 49..=51i32 {
                    Self::set_end_world_block(chunk, chunk_x, chunk_z, wx, wy, wz, gen_blocks::AIR);
                }
            }
        }
    }

    /// Returns the complete vanilla 1.8.9 End Exit Portal fountain block updates
    /// (`([x, y, z], block_state)`) created when the Ender Dragon dies (`EntityDragon.java:525-580`):
    /// - Bedrock (`7`) base (`y = portal_y - 1`, `dist^2 <= 6`, 21 blocks)
    /// - Bedrock (`7`) rim (`y = portal_y`, `6 < dist^2 <= 12`, 16 blocks)
    /// - 20 `END_PORTAL` (`119`) tiles (`y = portal_y`, `0 < dist^2 <= 6`)
    /// - Central 4-high Bedrock pillar (`(0, portal_y..=portal_y + 3, 0)`)
    /// - 4 Wall Torches (`50`) attached around `(0, portal_y + 2, 0)`
    /// - Cleared air above the fountain (`y = portal_y + 1..=portal_y + 32`, `dist^2 <= 12`)
    /// - `DRAGON_EGG` (`122`) atop the central pillar at `(0, portal_y + 4, 0)`.
    pub fn activate_exit_portal_blocks(&self) -> Vec<([i32; 3], u16)> {
        let py = self.portal_y;
        let mut updates = Vec::with_capacity(1242);

        // 1. Base (`y = py - 1`, `dist^2 <= 6`) -> 21 Bedrock blocks.
        for wx in -4..=4i32 {
            for wz in -4..=4i32 {
                let dist2 = wx * wx + wz * wz;
                if dist2 <= 6 {
                    updates.push(([wx, py - 1, wz], gen_blocks::BEDROCK));
                }
            }
        }

        // 2. Portal plane (`y = py`): center pillar base, 20 END_PORTAL tiles, 16 rim Bedrock blocks.
        for wx in -4..=4i32 {
            for wz in -4..=4i32 {
                let dist2 = wx * wx + wz * wz;
                if dist2 > 12 {
                    continue;
                }
                if wx == 0 && wz == 0 {
                    updates.push(([0, py, 0], gen_blocks::BEDROCK));
                } else if dist2 <= 6 {
                    updates.push(([wx, py, wz], gen_blocks::END_PORTAL));
                } else {
                    updates.push(([wx, py, wz], gen_blocks::BEDROCK));
                }
            }
        }

        // 3. Clear air above the fountain, reserving central pillar,
        //    4 wall torches at `y = py + 2`, and the Dragon Egg at `(0, py + 4, 0)`.
        for dy in 1..=32i32 {
            let wy = py + dy;
            for wx in -4..=4i32 {
                for wz in -4..=4i32 {
                    if wx * wx + wz * wz > 12 {
                        continue;
                    }
                    if wx == 0 && wz == 0 && dy <= 4 {
                        continue;
                    }
                    if dy == 2 && ((wx.abs() == 1 && wz == 0) || (wx == 0 && wz.abs() == 1)) {
                        continue;
                    }
                    updates.push(([wx, wy, wz], gen_blocks::AIR));
                }
            }
        }

        // 4. Central Bedrock pillar (`py + 1..=py + 3`), 4 wall torches at `py + 2`, Dragon Egg at `py + 4`.
        updates.push(([0, py + 1, 0], gen_blocks::BEDROCK));
        updates.push(([0, py + 2, 0], gen_blocks::BEDROCK));
        updates.push(([0, py + 3, 0], gen_blocks::BEDROCK));
        updates.push(([-1, py + 2, 0], gen_blocks::TORCH_EAST));
        updates.push(([1, py + 2, 0], gen_blocks::TORCH_WEST));
        updates.push(([0, py + 2, -1], gen_blocks::TORCH_SOUTH));
        updates.push(([0, py + 2, 1], gen_blocks::TORCH_NORTH));
        updates.push(([0, py + 4, 0], gen_blocks::DRAGON_EGG));

        updates
    }

    /// Generates the raw unpopulated Minecraft 1.8.9 End `ChunkColumn` matching
    /// `ChunkProviderEnd::provideChunk` (`set_blocks_in_chunk` only, skipping obsidian pillars
    /// and the `(100, 48, 0)` spawn platform).
    pub fn generate_raw_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumn {
        let mut chunk = ChunkColumn::new(ChunkPos::new(chunk_x, chunk_z));
        chunk.has_sky = false;
        chunk.biomes.fill(biomes::SKY);

        self.set_blocks_in_chunk(chunk_x, chunk_z, &mut chunk);
        chunk
    }

    /// State after the decorator, before Teleporter.placeInPortal builds the arrival platform.
    fn generate_populated_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumn {
        let mut chunk = self.generate_raw_chunk(chunk_x, chunk_z);
        self.place_obsidian_pillars(chunk_x, chunk_z, &mut chunk);
        chunk
    }

    /// Generates a deterministic Minecraft 1.8.9 End `ChunkColumn` (`has_sky = false`, biome `9`,
    /// matching `WorldProviderEnd.hasNoSky = true`).
    ///
    /// Matches vanilla 1.8.9 `ChunkProviderEnd.java` + `BiomeEndDecorator.java`:
    /// generates the central End Stone island, Obsidian pillars, and `(100, 48, 0)` spawn platform
    /// without pre-generating an Exit Portal (`EntityDragon.java:525`).
    pub fn generate_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumn {
        let mut chunk = self.generate_populated_chunk(chunk_x, chunk_z);
        self.place_spawn_platform(chunk_x, chunk_z, &mut chunk);
        compute_chunk_skylight(&mut chunk);
        compute_chunk_blocklight(&mut chunk);

        chunk.dirty = true;
        chunk
    }

    /// Returns the exact vanilla 1.8.9 End spawn coordinate `[100, 50, 0]`
    /// (`WorldProviderEnd.getSpawnCoordinate`, standing above the `5×5` Obsidian platform at `y = 48`).
    pub fn find_spawn_point(&self) -> [i32; 3] {
        Self::SPAWN_POS
    }
}
