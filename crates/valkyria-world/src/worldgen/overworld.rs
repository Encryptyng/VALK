//! Vanilla 1.8.9 Overworld terrain, biome surface, cave, ravine, and spawn generator (`ChunkProviderGenerate`).

use valkyria_core::ChunkPos;

use super::biomes::layers::BiomeGenLayers;
use crate::{ChunkColumn, ChunkSection, SECTIONS_PER_CHUNK, block_props, blocks};

use super::biomes::{self, BiomeInfo, biome_info};
use super::settings::{ChunkProviderSettings, OverworldWorldType};
#[cfg(test)]
use super::end::EndGenerator;
#[cfg(test)]
use super::flat::{FlatGeneratorInfo, parse_flat_preset};
use super::gen_blocks;
use super::lighting::{compute_chunk_blocklight, compute_chunk_skylight};
#[cfg(test)]
use super::nether::NetherGenerator;
use super::noise::{
    NoiseGeneratorOctaves, NoiseGeneratorPerlin, WorldGenRng, denormalize_clamp,
};

/// Minecraft 1.8.9 Overworld terrain, biome, ore, and flora generator (`ChunkProviderGenerate.java`).
#[derive(Debug, Clone)]
pub struct OverworldGenerator {
    pub(super) villages: super::village::SharedVillages,
    pub(super) population: std::sync::Arc<super::population::Cache>,
    pub(super) seed: i64,
    pub(super) world_type: OverworldWorldType,
    pub(super) map_features: bool,
    pub(super) settings: ChunkProviderSettings,
    /// `field_147431_j`: 16-octave lower terrain limit noise.
    pub(super) min_limit_perlin_noise: NoiseGeneratorOctaves,
    /// `field_147432_k`: 16-octave upper terrain limit noise.
    pub(super) max_limit_perlin_noise: NoiseGeneratorOctaves,
    /// `field_147429_l`: 8-octave main selector noise.
    pub(super) main_perlin_noise: NoiseGeneratorOctaves,
    /// `field_147430_m`: 4-octave Simplex surface depth noise.
    pub(super) surface_noise: NoiseGeneratorPerlin,
    /// `noiseGen5`: 10-octave scale noise (constructed in exact vanilla RNG order).
    pub(super) _scale_noise: NoiseGeneratorOctaves,
    /// `noiseGen6`: 16-octave depth variation noise.
    pub(super) depth_noise: NoiseGeneratorOctaves,
    /// `mobSpawnerNoise`: 8-octave noise (constructed in exact vanilla RNG order).
    pub(super) _forest_noise: NoiseGeneratorOctaves,
    /// Exact 5x5 parabolic biome height/variation blending kernel (`ChunkProviderGenerate.parabolicField`).
    pub(super) parabolic_field: [f32; 25],
    /// Exact `BiomeGenBase.temperatureNoise` (`new Random(1234L), 1`).
    pub(super) temperature_noise: NoiseGeneratorPerlin,
    /// Exact `BiomeGenBase.GRASS_COLOR_NOISE` (`new Random(2345L), 1`).
    pub(super) grass_color_noise: NoiseGeneratorPerlin,
    /// Exact 1-to-1 vanilla 1.8.9 `GenLayer` biome generation stack (`WorldType.DEFAULT`).
    pub(super) biome_layers: BiomeGenLayers,
    /// Vanilla 1.8.9 `BiomeGenMesa` 64-layer terracotta/hardened clay band palette.
    pub(super) mesa_clay_bands: [u16; 64],
    /// Vanilla 1.8.9 `BiomeGenMesa` band Y-offset noise (`field_150625_aG`).
    pub(super) mesa_clay_offset_noise: NoiseGeneratorPerlin,
    /// Vanilla 1.8.9 `BiomeGenMesa` Bryce spire pillar noise (`field_150623_aE`, 4 octaves).
    pub(super) mesa_pillar_noise: NoiseGeneratorPerlin,
    /// Vanilla 1.8.9 `BiomeGenMesa` Bryce spire roof height noise (`field_150624_aF`, 1 octave).
    pub(super) mesa_pillar_roof_noise: NoiseGeneratorPerlin,
    /// Vanilla 1.8.9 3-stronghold ring origins `(world_x, world_z)` (`MapGenStronghold`,
    /// unsnapped radius `640..1152` blocks snapped within `112` blocks to `minHeight > 0.0` land).
    pub(super) strongholds: [(i32, i32); 3],
}

impl OverworldGenerator {
    /// Creates a deterministic 1.8.9 Overworld generator for `seed` (`WorldType.DEFAULT`, `mapFeatures = true`).
    pub fn new(seed: i64) -> Self {
        Self::new_with_options(seed, OverworldWorldType::Default, "", true)
    }

    /// Creates a deterministic 1.8.9 Overworld generator with full vanilla `WorldType`,
    /// `ChunkProviderSettings` Customized JSON, and `mapFeaturesEnabled` support
    /// (`ChunkProviderGenerate.java:58-85`, `GenLayer.java:37-48`).
    pub fn new_with_options(
        seed: i64,
        world_type: OverworldWorldType,
        generator_options: &str,
        map_features: bool,
    ) -> Self {
        let settings = if world_type == OverworldWorldType::Customized {
            ChunkProviderSettings::from_json(generator_options)
        } else {
            ChunkProviderSettings::vanilla_189()
        };
        let mut rand = WorldGenRng::new(seed);
        let min_limit_perlin_noise = NoiseGeneratorOctaves::new(&mut rand, 16);
        let max_limit_perlin_noise = NoiseGeneratorOctaves::new(&mut rand, 16);
        let main_perlin_noise = NoiseGeneratorOctaves::new(&mut rand, 8);
        let surface_noise = NoiseGeneratorPerlin::new(&mut rand, 4);
        let scale_noise = NoiseGeneratorOctaves::new(&mut rand, 10);
        let depth_noise = NoiseGeneratorOctaves::new(&mut rand, 16);
        let forest_noise = NoiseGeneratorOctaves::new(&mut rand, 8);

        let mut parabolic_field = [0.0f32; 25];
        for dx in -2i32..=2 {
            for dz in -2i32..=2 {
                let weight = 10.0f32 / (((dx * dx + dz * dz) as f32 + 0.2f32) as f64).sqrt() as f32;
                parabolic_field[(dx + 2 + (dz + 2) * 5) as usize] = weight;
            }
        }

        let mut temp_rng = WorldGenRng::new(1234);
        let temperature_noise = NoiseGeneratorPerlin::new(&mut temp_rng, 1);
        let mut grass_rng = WorldGenRng::new(2345);
        let grass_color_noise = NoiseGeneratorPerlin::new(&mut grass_rng, 1);

        let (biome_size, river_size, fixed_biome, default_1_1) = match world_type {
            OverworldWorldType::LargeBiomes => (6, 4, -1, false),
            OverworldWorldType::Customized => (
                settings.biome_size,
                settings.river_size,
                settings.fixed_biome,
                false,
            ),
            OverworldWorldType::Default11 => (4, 4, -1, true),
            OverworldWorldType::Default | OverworldWorldType::Amplified => (4, 4, -1, false),
        };
        let biome_layers = BiomeGenLayers::new_with_config(
            seed,
            biome_size,
            river_size,
            fixed_biome,
            default_1_1,
        );

        // Exact vanilla `BiomeGenMesa.func_150619_a(seed)` 64-band terracotta table.
        let mut mesa_clay_bands = [gen_blocks::HARDENED_CLAY; 64];
        let mut mesa_rng = WorldGenRng::new(seed);
        let mesa_clay_offset_noise = NoiseGeneratorPerlin::new(&mut mesa_rng, 1);
        {
            let mut idx = 0usize;
            while idx < 64 {
                idx += (mesa_rng.next_int(5) + 1) as usize;
                if idx < 64 {
                    mesa_clay_bands[idx] = gen_blocks::STAINED_CLAY_ORANGE;
                }
                idx += 1;
            }
            let yellow_count = mesa_rng.next_int(4) + 2;
            for _ in 0..yellow_count {
                let thick = (mesa_rng.next_int(3) + 1) as usize;
                let start = mesa_rng.next_int(64) as usize;
                for j in 0..thick {
                    if start + j < 64 {
                        mesa_clay_bands[start + j] = gen_blocks::STAINED_CLAY_YELLOW;
                    }
                }
            }
            let brown_count = mesa_rng.next_int(4) + 2;
            for _ in 0..brown_count {
                let thick = (mesa_rng.next_int(3) + 2) as usize;
                let start = mesa_rng.next_int(64) as usize;
                for j in 0..thick {
                    if start + j < 64 {
                        mesa_clay_bands[start + j] = gen_blocks::STAINED_CLAY_BROWN;
                    }
                }
            }
            let red_count = mesa_rng.next_int(4) + 2;
            for _ in 0..red_count {
                let thick = (mesa_rng.next_int(3) + 1) as usize;
                let start = mesa_rng.next_int(64) as usize;
                for j in 0..thick {
                    if start + j < 64 {
                        mesa_clay_bands[start + j] = gen_blocks::STAINED_CLAY_RED;
                    }
                }
            }
            let white_count = mesa_rng.next_int(3) + 3;
            let mut pos = 0usize;
            for _ in 0..white_count {
                pos += (mesa_rng.next_int(16) + 4) as usize;
                if pos < 64 {
                    mesa_clay_bands[pos] = gen_blocks::STAINED_CLAY_WHITE;
                    if pos > 1 && mesa_rng.next_bool() {
                        mesa_clay_bands[pos - 1] = gen_blocks::STAINED_CLAY_SILVER;
                    }
                    if pos < 63 && mesa_rng.next_bool() {
                        mesa_clay_bands[pos + 1] = gen_blocks::STAINED_CLAY_SILVER;
                    }
                }
            }
        }

        // BiomeGenMesa.genTerrainBlocks seeds the two pillar generators from
        // field_150622_aD *before* assigning the current world seed. A fresh
        // server sees zero here. Keep results independent of previously
        // visited saves and of the order in which terrain workers run.
        let mut bryce_rng = WorldGenRng::new(0);
        let mesa_pillar_noise = NoiseGeneratorPerlin::new(&mut bryce_rng, 4);
        let mesa_pillar_roof_noise = NoiseGeneratorPerlin::new(&mut bryce_rng, 1);

        // Exact vanilla 1.8.9 3-Stronghold ring (`MapGenStronghold.java:53-76`):
        // Seed `java.util.Random(worldSeed)` directly, step 3 strongholds by 120° at
        // `dist = (1.25 + nextDouble()) * 32.0` chunks, then snap `(cx * 16 + 8, cz * 16 + 8)`
        // within radius 112 blocks via `WorldChunkManager.findBiomePosition` to a valid land biome
        // (`biome.minHeight > 0.0F`).
        let mut sh_rng = WorldGenRng::new(seed);
        let mut angle = sh_rng.next_f64() * std::f64::consts::PI * 2.0;
        let mut strongholds = [(0i32, 0i32); 3];
        for slot in &mut strongholds {
            let dist = (1.25 + sh_rng.next_f64()) * 32.0;
            let mut cx = Self::java_round_f64_to_i32(angle.cos() * dist);
            let mut cz = Self::java_round_f64_to_i32(angle.sin() * dist);
            if let Some((bx, bz)) = Self::find_biome_position(
                &biome_layers,
                (cx << 4) + 8,
                (cz << 4) + 8,
                112,
                Self::is_valid_stronghold_biome,
                &mut sh_rng,
            ) {
                cx = bx >> 4;
                cz = bz >> 4;
            }
            *slot = ((cx << 4) + 8, (cz << 4) + 8);
            angle += std::f64::consts::TAU / 3.0;
        }

        Self {
            villages: Default::default(),
            population: Default::default(),
            seed,
            world_type,
            map_features,
            settings,
            min_limit_perlin_noise,
            max_limit_perlin_noise,
            main_perlin_noise,
            surface_noise,
            _scale_noise: scale_noise,
            depth_noise,
            _forest_noise: forest_noise,
            parabolic_field,
            temperature_noise,
            grass_color_noise,
            biome_layers,
            mesa_clay_bands,
            mesa_clay_offset_noise,
            mesa_pillar_noise,
            mesa_pillar_roof_noise,
            strongholds,
        }
    }

    /// Returns the world seed.
    #[inline]
    pub const fn seed(&self) -> i64 {
        self.seed
    }

    /// Returns the active terrain & ore settings.
    #[inline]
    pub const fn settings(&self) -> &ChunkProviderSettings {
        &self.settings
    }

    /// Returns the underlying 1.8.9 `GenLayer` biome generation stack.
    #[inline]
    pub const fn biome_layers(&self) -> &BiomeGenLayers {
        &self.biome_layers
    }

    /// Selects the exact Minecraft 1.8.9 biome ID at world block coordinates `(world_x, world_z)`
    /// via the vanilla `GenLayer` (`WorldType.DEFAULT`, `biomeSize = 4`) pipeline.
    #[inline]
    pub fn select_biome(&self, world_x: i32, world_z: i32) -> u8 {
        self.biome_layers.biome_at(world_x, world_z)
    }

    /// Samples the deterministic biome ID at world block coordinates `(world_x, world_z)`.
    /// Alias of [`Self::select_biome`] retained for backwards compatibility.
    #[inline]
    pub fn sample_biome(&self, world_x: i32, world_z: i32) -> u8 {
        self.select_biome(world_x, world_z)
    }

    /// Samples the deterministic biome ID at world block coordinates `(world_x, world_z)`.
    /// Alias of [`Self::select_biome`].
    #[inline]
    pub fn biome_at(&self, world_x: i32, world_z: i32) -> u8 {
        self.select_biome(world_x, world_z)
    }

    /// Returns the deterministic terracotta band block for Mesa biomes at `(arg_x, y, arg_z)`
    /// (`BiomeGenMesa.java:235-238` passes `(var4 * 1.0 / 512.0, var4 * 1.0 / 512.0)` and uses
    /// Java `Math.round(x) == floor(x + 0.5)`).
    #[inline]
    pub(super) fn mesa_clay_band_at(&self, arg_x: i32, y: usize, _arg_z: i32) -> u16 {
        let offset = (self
            .mesa_clay_offset_noise
            .sample_2d((arg_x as f64) / 512.0, (arg_x as f64) / 512.0)
            * 2.0
            + 0.5)
            .floor() as i32;
        let idx = (y as i32 + offset).rem_euclid(64) as usize;
        self.mesa_clay_bands[idx]
    }

    /// Computes elevation-adjusted biome temperature matching `BiomeGenBase.getFloatTemperature`.
    #[inline]
    pub(super) fn float_temperature(&self, biome: BiomeInfo, world_x: i32, y: usize, world_z: i32) -> f32 {
        if y > 64 {
            let n = (self
                .temperature_noise
                .sample_2d((world_x as f64) / 8.0, (world_z as f64) / 8.0)
                * 4.0) as f32;
            valkyria_core::biomes::temperature_with_noise(biome.temperature, y as i32, n)
        } else {
            biome.temperature
        }
    }

    /// Computes the `5x33x5` (`825`-element) 3D density field matching
    /// `ChunkProviderGenerate::func_147423_a(chunk_x * 4, 0, chunk_z * 4)`.
    pub(super) fn compute_density_field(&self, chunk_x: i32, chunk_z: i32, biomes_10x10: &[u8; 100]) -> [f64; 825] {
        let x_off = chunk_x * 4;
        let z_off = chunk_z * 4;

        struct DensityScratch {
            depth: [f64; 25],
            main: [f64; 825],
            lower: [f64; 825],
            upper: [f64; 825],
        }
        thread_local! {
            static DENSITY_SCRATCH: std::cell::RefCell<Box<DensityScratch>> =
                std::cell::RefCell::new(Box::new(DensityScratch {
                    depth: [0.0; 25],
                    main: [0.0; 825],
                    lower: [0.0; 825],
                    upper: [0.0; 825],
                }));
        }
        DENSITY_SCRATCH.with(|cell| {
            let mut scr = cell.borrow_mut();
            let s = &self.settings;
            self.depth_noise.generate_noise_octaves_into(
                &mut scr.depth,
                x_off,
                10,
                z_off,
                5,
                1,
                5,
                s.depth_noise_scale_x as f64,
                1.0,
                s.depth_noise_scale_z as f64,
            );

            let coord = s.coordinate_scale as f64;
            let height = s.height_scale as f64;
            let depth_arr = &scr.depth;

            // Step 1: Compute per-grid-point `y_offset` and provable sign BEFORE 3D Perlin noise!
            // Mathematical theorem: each `NoiseGeneratorImproved` octave lies strictly in `[-1.5, 1.5]`
            // (even accounting for Mojang's `prev_py` carryover quirk), so a `K`-octave sum divided by
            // `limit_scale` is strictly bounded by `1.5 * (2^K - 1) / limit_scale`, and
            // `denormalize_clamp(lower, upper, main_t)` always lies between `lower` and `upper`.
            // Any 4×8×4 trilinear cell whose 8 corners are all provably `< -1.0` or all `> +1.0`
            // produces identical uniform air/water/stone regardless of exact noise magnitude,
            // letting us skip ~65–80% of all 40 3D Perlin octaves with 100% bit-exactness!
            let max_octs = self
                .min_limit_perlin_noise
                .octaves()
                .max(self.max_limit_perlin_noise.octaves())
                .min(30);
            let min_limit_scale =
                (s.lower_limit_scale.abs().min(s.upper_limit_scale.abs())) as f64;
            let noise_bound = if min_limit_scale > 1e-6 {
                1.5 * (((1u64 << max_octs) - 1) as f64) / min_limit_scale + 1.0
            } else {
                f64::INFINITY
            };

            let mut y_offsets = [0.0f64; 825];
            let mut neg_masks = [0u64; 25];
            let mut pos_masks = [0u64; 25];
            let mut idx3d = 0usize;
            let mut idx2d = 0usize;

            for bx in 0..5usize {
                for bz in 0..5usize {
                    let mut total_scale = 0.0f32;
                    let mut total_depth = 0.0f32;
                    let mut total_weight = 0.0f32;
                    let center_biome = biome_info(biomes_10x10[bx + 2 + (bz + 2) * 10]);

                    for ox in -2i32..=2 {
                        for oz in -2i32..=2 {
                            let nx = (bx as i32 + ox + 2) as usize;
                            let nz = (bz as i32 + oz + 2) as usize;
                            let neighbor = biome_info(biomes_10x10[nx + nz * 10]);
                            let mut depth =
                                s.biome_depth_offset + neighbor.min_height * s.biome_depth_weight;
                            let mut scale =
                                s.biome_scale_offset + neighbor.max_height * s.biome_scale_weight;
                            if self.world_type == OverworldWorldType::Amplified && depth > 0.0 {
                                depth = 1.0 + depth * 2.0;
                                scale = 1.0 + scale * 4.0;
                            }

                            let mut weight = self.parabolic_field[(ox + 2 + (oz + 2) * 5) as usize]
                                / (depth + 2.0);
                            if neighbor.min_height > center_biome.min_height {
                                weight /= 2.0;
                            }

                            total_scale += scale * weight;
                            total_depth += depth * weight;
                            total_weight += weight;
                        }
                    }

                    total_scale /= total_weight;
                    total_depth /= total_weight;
                    total_scale = total_scale * 0.9 + 0.1;
                    total_depth = (total_depth * 4.0 - 1.0) / 8.0;

                    let mut depth_val = depth_arr[idx2d] / 8000.0;
                    if depth_val < 0.0 {
                        depth_val = -depth_val * 0.3;
                    }
                    depth_val = depth_val * 3.0 - 2.0;
                    if depth_val < 0.0 {
                        depth_val /= 2.0;
                        if depth_val < -1.0 {
                            depth_val = -1.0;
                        }
                        depth_val /= 1.4;
                        depth_val /= 2.0;
                    } else {
                        if depth_val > 1.0 {
                            depth_val = 1.0;
                        }
                        depth_val /= 8.0;
                    }
                    let col_idx = idx2d;
                    idx2d += 1;

                    let mut base_depth = total_depth as f64;
                    let base_scale = total_scale as f64;
                    base_depth += depth_val * 0.2;
                    base_depth = base_depth * (s.base_size as f64) / 8.0;
                    let base_y = (s.base_size as f64) + base_depth * 4.0;

                    let mut nm = 0u64;
                    let mut pm = 0u64;
                    for by in 0..33usize {
                        let mut y_offset = ((by as f64) - base_y) * (s.stretch_y as f64) * 128.0
                            / 256.0
                            / base_scale;
                        if y_offset < 0.0 {
                            y_offset *= 4.0;
                        }
                        y_offsets[idx3d] = y_offset;
                        let bit = 1u64 << by;
                        if y_offset > noise_bound {
                            nm |= bit;
                        } else if by <= 29 && y_offset < -noise_bound {
                            pm |= bit;
                        }
                        idx3d += 1;
                    }
                    neg_masks[col_idx] = nm;
                    pos_masks[col_idx] = pm;
                }
            }

            // Step 2: Determine which grid points touch at least one non-uniform 4×8×4 cell.
            let mut need_main = [0u64; 25];
            const ALL_32_CELLS: u64 = (1u64 << 32) - 1;
            for cx in 0..4usize {
                for cz in 0..4usize {
                    let c00 = cx * 5 + cz;
                    let c01 = c00 + 1;
                    let c10 = c00 + 5;
                    let c11 = c10 + 1;
                    let all_neg_lo = neg_masks[c00] & neg_masks[c01] & neg_masks[c10] & neg_masks[c11];
                    let all_neg_cells = all_neg_lo & (all_neg_lo >> 1);
                    let all_pos_lo = pos_masks[c00] & pos_masks[c01] & pos_masks[c10] & pos_masks[c11];
                    let all_pos_cells = all_pos_lo & (all_pos_lo >> 1);
                    let active_cells = ALL_32_CELLS & !(all_neg_cells | all_pos_cells);
                    if active_cells != 0 {
                        let active_verts = active_cells | (active_cells << 1);
                        need_main[c00] |= active_verts;
                        need_main[c01] |= active_verts;
                        need_main[c10] |= active_verts;
                        need_main[c11] |= active_verts;
                    }
                }
            }

            // Step 3: Evaluate ONLY active `main` points, then mask `lower` & `upper` by `denormalize_clamp`!
            self.main_perlin_noise.generate_noise_octaves_into_masked(
                &mut scr.main,
                x_off,
                0,
                z_off,
                5,
                33,
                5,
                (s.coordinate_scale / s.main_noise_scale_x) as f64,
                (s.height_scale / s.main_noise_scale_y) as f64,
                (s.coordinate_scale / s.main_noise_scale_z) as f64,
                &need_main,
            );
            let mut lower_masks = [0u64; 25];
            let mut upper_masks = [0u64; 25];
            for col in 0..25usize {
                let mut m = need_main[col];
                if m == 0 {
                    continue;
                }
                let base = col * 33;
                let mut lm = 0u64;
                let mut um = 0u64;
                while m != 0 {
                    let by = m.trailing_zeros() as usize;
                    m &= m - 1;
                    let main_t = (scr.main[base + by] / 10.0 + 1.0) / 2.0;
                    let bit = 1u64 << by;
                    if main_t <= 1.0 {
                        lm |= bit;
                    }
                    if main_t >= 0.0 {
                        um |= bit;
                    }
                }
                lower_masks[col] = lm;
                upper_masks[col] = um;
            }
            self.min_limit_perlin_noise.generate_noise_octaves_into_masked(
                &mut scr.lower, x_off, 0, z_off, 5, 33, 5, coord, height, coord, &lower_masks,
            );
            self.max_limit_perlin_noise.generate_noise_octaves_into_masked(
                &mut scr.upper, x_off, 0, z_off, 5, 33, 5, coord, height, coord, &upper_masks,
            );

            let main_arr = &scr.main;
            let lower_arr = &scr.lower;
            let upper_arr = &scr.upper;

            let mut density_field = [0.0f64; 825];
            for col in 0..25usize {
                let base = col * 33;
                let nm = need_main[col];
                let pm = pos_masks[col];
                for by in 0..33usize {
                    let idx = base + by;
                    let bit = 1u64 << by;
                    if (nm & bit) == 0 {
                        density_field[idx] = if (pm & bit) != 0 { 1.0 } else { -1.0 };
                        continue;
                    }
                    let lower = lower_arr[idx] / (s.lower_limit_scale as f64);
                    let upper = upper_arr[idx] / (s.upper_limit_scale as f64);
                    let main_t = (main_arr[idx] / 10.0 + 1.0) / 2.0;
                    let mut density = denormalize_clamp(lower, upper, main_t) - y_offsets[idx];
                    if by > 29 {
                        let top_fade = ((by - 29) as f32 / 3.0f32) as f64;
                        density = density * (1.0 - top_fade) + -10.0 * top_fade;
                    }
                    density_field[idx] = density;
                }
            }

            density_field
        })
    }

    /// Samples the exact deterministic Overworld terrain surface Y at world coordinates `(wx, wz)`
    /// directly from the 3D density field (exact match to `set_blocks_in_chunk`, evaluating only
    /// the local `2x33x2` grid cell containing `(wx, wz)`).
    pub fn surface_height_at(&self, wx: i32, wz: i32) -> i32 {
        let cell_gx = wx.div_euclid(4);
        let cell_gz = wz.div_euclid(4);
        let sx = wx.rem_euclid(4) as f64 * 0.25;
        let sz = wz.rem_euclid(4) as f64 * 0.25;
        let s = &self.settings;

        let mut biomes_6x6 = [biomes::PLAINS; 36];
        let base_gx = cell_gx - 2;
        let base_gz = cell_gz - 2;
        self.biome_layers
            .fill_biomes_for_generation(base_gx, base_gz, 6, 6, &mut biomes_6x6);

        let depth_arr = self.depth_noise.generate_noise_octaves_2d(
            None,
            cell_gx,
            cell_gz,
            2,
            2,
            s.depth_noise_scale_x as f64,
            s.depth_noise_scale_z as f64,
            s.depth_noise_scale_exponent as f64,
        );
        let coord = s.coordinate_scale as f64;
        let height = s.height_scale as f64;
        let mut main_arr = [0.0f64; 132];
        let mut lower_arr = [0.0f64; 132];
        let mut upper_arr = [0.0f64; 132];
        self.main_perlin_noise.generate_noise_octaves_into(
            &mut main_arr,
            cell_gx,
            0,
            cell_gz,
            2,
            33,
            2,
            (s.coordinate_scale / s.main_noise_scale_x) as f64,
            (s.height_scale / s.main_noise_scale_y) as f64,
            (s.coordinate_scale / s.main_noise_scale_z) as f64,
        );
        let mut lower_masks = [0u64; 4];
        let mut upper_masks = [0u64; 4];
        for col in 0..4usize {
            let base = col * 33;
            let mut lm = 0u64;
            let mut um = 0u64;
            for by in 0..33usize {
                let main_t = (main_arr[base + by] / 10.0 + 1.0) / 2.0;
                let bit = 1u64 << by;
                if main_t <= 1.0 {
                    lm |= bit;
                }
                if main_t >= 0.0 {
                    um |= bit;
                }
            }
            lower_masks[col] = lm;
            upper_masks[col] = um;
        }
        self.min_limit_perlin_noise.generate_noise_octaves_into_masked(
            &mut lower_arr, cell_gx, 0, cell_gz, 2, 33, 2, coord, height, coord, &lower_masks,
        );
        self.max_limit_perlin_noise.generate_noise_octaves_into_masked(
            &mut upper_arr, cell_gx, 0, cell_gz, 2, 33, 2, coord, height, coord, &upper_masks,
        );

        let mut field = [0.0f64; 132]; // 2 * 2 * 33
        let mut idx3d = 0usize;
        let mut idx2d = 0usize;
        for bx in 0..2usize {
            for bz in 0..2usize {
                let mut total_scale = 0.0f32;
                let mut total_depth = 0.0f32;
                let mut total_weight = 0.0f32;
                let center_biome = biome_info(biomes_6x6[bx + 2 + (bz + 2) * 6]);

                for ox in -2i32..=2 {
                    for oz in -2i32..=2 {
                        let nx = (bx as i32 + ox + 2) as usize;
                        let nz = (bz as i32 + oz + 2) as usize;
                        let neighbor = biome_info(biomes_6x6[nx + nz * 6]);
                        let mut depth =
                            s.biome_depth_offset + neighbor.min_height * s.biome_depth_weight;
                        let mut scale =
                            s.biome_scale_offset + neighbor.max_height * s.biome_scale_weight;
                        if self.world_type == OverworldWorldType::Amplified && depth > 0.0 {
                            depth = 1.0 + depth * 2.0;
                            scale = 1.0 + scale * 4.0;
                        }

                        let mut weight =
                            self.parabolic_field[(ox + 2 + (oz + 2) * 5) as usize] / (depth + 2.0);
                        if neighbor.min_height > center_biome.min_height {
                            weight /= 2.0;
                        }

                        total_scale += scale * weight;
                        total_depth += depth * weight;
                        total_weight += weight;
                    }
                }

                total_scale /= total_weight;
                total_depth /= total_weight;
                total_scale = total_scale * 0.9 + 0.1;
                total_depth = (total_depth * 4.0 - 1.0) / 8.0;

                let mut depth_val = depth_arr[idx2d] / 8000.0;
                if depth_val < 0.0 {
                    depth_val = -depth_val * 0.3;
                }
                depth_val = depth_val * 3.0 - 2.0;
                if depth_val < 0.0 {
                    depth_val /= 2.0;
                    if depth_val < -1.0 {
                        depth_val = -1.0;
                    }
                    depth_val /= 1.4;
                    depth_val /= 2.0;
                } else {
                    if depth_val > 1.0 {
                        depth_val = 1.0;
                    }
                    depth_val /= 8.0;
                }
                idx2d += 1;

                let mut base_depth = total_depth as f64;
                let base_scale = total_scale as f64;
                base_depth += depth_val * 0.2;
                base_depth = base_depth * (s.base_size as f64) / 8.0;
                let base_y = (s.base_size as f64) + base_depth * 4.0;

                for by in 0..33usize {
                    let mut y_offset =
                        ((by as f64) - base_y) * (s.stretch_y as f64) * 128.0 / 256.0 / base_scale;
                    if y_offset < 0.0 {
                        y_offset *= 4.0;
                    }

                    let lower = lower_arr[idx3d] / (s.lower_limit_scale as f64);
                    let upper = upper_arr[idx3d] / (s.upper_limit_scale as f64);
                    let main_t = (main_arr[idx3d] / 10.0 + 1.0) / 2.0;
                    let mut density = denormalize_clamp(lower, upper, main_t) - y_offset;
                    if by > 29 {
                        let top_fade = ((by - 29) as f32 / 3.0f32) as f64;
                        density = density * (1.0 - top_fade) + -10.0 * top_fade;
                    }
                    field[idx3d] = density;
                    idx3d += 1;
                }
            }
        }

        // Trilinearly interpolate from top down to find the highest solid terrain block.
        for cell_y in (0..32usize).rev() {
            let d00 = field[cell_y];
            let d01 = field[33 + cell_y];
            let d10 = field[66 + cell_y];
            let d11 = field[99 + cell_y];
            let dy00 = (field[cell_y + 1] - d00) * 0.125;
            let dy01 = (field[33 + cell_y + 1] - d01) * 0.125;
            let dy10 = (field[66 + cell_y + 1] - d10) * 0.125;
            let dy11 = (field[99 + cell_y + 1] - d11) * 0.125;

            for sub_y in (0..8usize).rev() {
                let sf = sub_y as f64;
                let v00 = d00 + dy00 * sf;
                let v01 = d01 + dy01 * sf;
                let v10 = d10 + dy10 * sf;
                let v11 = d11 + dy11 * sf;
                let vx0 = v00 + (v10 - v00) * sx;
                let vx1 = v01 + (v11 - v01) * sx;
                let val = vx0 + (vx1 - vx0) * sz;
                if val > 0.0 {
                    return (cell_y * 8 + sub_y) as i32;
                }
            }
        }

        self.settings.sea_level as i32
    }

    /// Trilinearly interpolates the `5x33x5` density field into `16x256x16` stone & sea-level
    /// water blocks matching `ChunkProviderGenerate::setBlocksInChunk`.
    pub(super) fn set_blocks_in_chunk(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        biomes_10x10: &[u8; 100],
        chunk: &mut ChunkColumn,
    ) {
        let density_field = self.compute_density_field(chunk_x, chunk_z, biomes_10x10);
        let sea_level = self.settings.sea_level;
        let ocean_block = if self.settings.use_lava_oceans {
            gen_blocks::LAVA
        } else {
            blocks::WATER
        };

        for cell_x in 0..4usize {
            let x0 = cell_x * 5;
            let x1 = (cell_x + 1) * 5;

            for cell_z in 0..4usize {
                let i00 = (x0 + cell_z) * 33;
                let i01 = (x0 + cell_z + 1) * 33;
                let i10 = (x1 + cell_z) * 33;
                let i11 = (x1 + cell_z + 1) * 33;

                for cell_y in 0..32usize {
                    let mut d00 = density_field[i00 + cell_y];
                    let mut d01 = density_field[i01 + cell_y];
                    let mut d10 = density_field[i10 + cell_y];
                    let mut d11 = density_field[i11 + cell_y];
                    let e00 = density_field[i00 + cell_y + 1];
                    let e01 = density_field[i01 + cell_y + 1];
                    let e10 = density_field[i10 + cell_y + 1];
                    let e11 = density_field[i11 + cell_y + 1];

                    let base_y = cell_y * 8;
                    let max_d = d00.max(d01).max(d10).max(d11).max(e00).max(e01).max(e10).max(e11);
                    let min_d = d00.min(d01).min(d10).min(d11).min(e00).min(e01).min(e10).min(e11);

                    // Fast convex-hull uniform cell paths (100% bit-exact: trilinear interpolation
                    // stays strictly inside [min_d, max_d], with 1e-6 safety margin for fp rounding).
                    if max_d < -1.0e-6 {
                        if base_y >= sea_level {
                            continue;
                        }
                        if base_y + 8 <= sea_level {
                            let sy = cell_y >> 1;
                            let ly0 = (cell_y & 1) << 3;
                            let section = chunk.sections[sy]
                                .get_or_insert_with(ChunkSection::new_empty);
                            let lx0 = cell_x * 4;
                            let lz0 = cell_z * 4;
                            for sub_y in 0..8usize {
                                let y_off = (ly0 + sub_y) << 8;
                                for sub_z in 0..4usize {
                                    let row = y_off | ((lz0 + sub_z) << 4) | lx0;
                                    section.states[row] = ocean_block;
                                    section.states[row + 1] = ocean_block;
                                    section.states[row + 2] = ocean_block;
                                    section.states[row + 3] = ocean_block;
                                }
                            }
                            section.non_air_count += 128;
                            continue;
                        }
                    } else if min_d > 1.0e-6 {
                        let sy = cell_y >> 1;
                        let ly0 = (cell_y & 1) << 3;
                        let section = chunk.sections[sy]
                            .get_or_insert_with(ChunkSection::new_empty);
                        let lx0 = cell_x * 4;
                        let lz0 = cell_z * 4;
                        for sub_y in 0..8usize {
                            let y_off = (ly0 + sub_y) << 8;
                            for sub_z in 0..4usize {
                                let row = y_off | ((lz0 + sub_z) << 4) | lx0;
                                section.states[row] = blocks::STONE;
                                section.states[row + 1] = blocks::STONE;
                                section.states[row + 2] = blocks::STONE;
                                section.states[row + 3] = blocks::STONE;
                            }
                        }
                        section.non_air_count += 128;
                        continue;
                    }

                    let dy00 = (e00 - d00) * 0.125;
                    let dy01 = (e01 - d01) * 0.125;
                    let dy10 = (e10 - d10) * 0.125;
                    let dy11 = (e11 - d11) * 0.125;

                    let sy = cell_y >> 1;
                    let ly0 = (cell_y & 1) << 3;
                    let lx0 = cell_x * 4;
                    let lz0 = cell_z * 4;

                    for sub_y in 0..8usize {
                        let y = base_y + sub_y;
                        let y_off = (ly0 + sub_y) << 8;
                        let mut dx0 = d00;
                        let mut dx1 = d01;
                        let ddx0 = (d10 - d00) * 0.25;
                        let ddx1 = (d11 - d01) * 0.25;

                        for sub_x in 0..4usize {
                            let lx = lx0 + sub_x;
                            let ddz = (dx1 - dx0) * 0.25;
                            let mut val = dx0 - ddz;

                            for sub_z in 0..4usize {
                                val += ddz;
                                let blk = if val > 0.0 {
                                    blocks::STONE
                                } else if y < sea_level {
                                    ocean_block
                                } else {
                                    0
                                };
                                if blk != 0 {
                                    let section = chunk.sections[sy]
                                        .get_or_insert_with(ChunkSection::new_empty);
                                    section.states[y_off | ((lz0 + sub_z) << 4) | lx] = blk;
                                    section.non_air_count += 1;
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

    /// Exact port of `ChunkProviderGenerate::replaceBlocksForBiome` and
    /// `BiomeGenBase::generateBiomeTerrain` (plus Mesa strata, Mega Taiga podzol,
    /// Hills cliffs, and Swamp puddle overrides).
    pub(super) fn replace_blocks_for_biome(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        rng: &mut WorldGenRng,
        chunk: &mut ChunkColumn,
    ) -> super::carvers::SurfaceTops {
        // ChunkProviderGenerate.replaceBlocksForBiome iterates Z then X.
        // BiomeGenHills, BiomeGenTaiga and Savanna.Mutated overwrite the
        // biome instance's topBlock. Both later carvers read the last value.
        // Keep it local to this chunk so parallel generation is deterministic.
        let mut tops = [None; 256];
        let scale = 0.03125;
        let mut stone_noise = [0.0f64; 256];
        self.surface_noise.get_region_into(
            &mut stone_noise,
            (chunk_x * 16) as f64,
            (chunk_z * 16) as f64,
            16,
            16,
            scale * 2.0,
            scale * 2.0,
            1.0,
        );
        let sea_level = self.settings.sea_level as i32;
        let max_sy = (0..SECTIONS_PER_CHUNK)
            .rev()
            .find(|&sy| chunk.sections[sy].is_some())
            .unwrap_or(0);
        let empty_top_skips = (SECTIONS_PER_CHUNK - 1 - max_sy) * 16;

        // Matches vanilla `ChunkProviderGenerate.replaceBlocksForBiome`:
        // outer `var7` (z), inner `var8` (x).
        // Vanilla Mojang quirk (`ChunkProviderGenerate.java:153`): `genTerrainBlocks` receives
        // `arg_x = chunk_x * 16 + lz` and `arg_z = chunk_z * 16 + lx`, then indexes `ChunkPrimer`
        // as `(arg_z & 15, y, arg_x & 15) == (lx, y, lz)`, while Swamp noise, Mesa clay bands,
        // and `getFloatTemperature` evaluate directly at `(arg_x, arg_z)`.
        for lz in 0..16usize {
            for lx in 0..16usize {
                let biome_id = chunk.biomes[(lz << 4) | lx];
                let base_biome_id = biomes::terrain_base_id(biome_id);
                let biome = biome_info(biome_id);
                let noise_val = stone_noise[lx + lz * 16];
                let arg_x = chunk_x * 16 + lz as i32;
                let arg_z = chunk_z * 16 + lx as i32;

                // Vanilla `BiomeGenMesa.genTerrainBlocks` terracotta strata + red sand surface + Bryce spires (`165`).
                if matches!(
                    base_biome_id,
                    biomes::MESA | biomes::MESA_PLATEAU | biomes::MESA_PLATEAU_F
                ) {
                    let mut bryce_height = 0.0f64;
                    if biome_id == biomes::MESA_BRYCE {
                        // Exact `BiomeGenMesa.java:72-86` Bryce pillar height calculation
                        // (un-swaps `arg_x`/`arg_z` back to true `(world_x, world_z)`).
                        let bx = (arg_x & !15) + (arg_z & 15);
                        let bz = (arg_z & !15) + (arg_x & 15);
                        let pillar = noise_val.abs().min(
                            self.mesa_pillar_noise
                                .sample_2d(bx as f64 * 0.25, bz as f64 * 0.25),
                        );
                        if pillar > 0.0 {
                            let roof_scale = 0.001953125; // 1.0 / 512.0
                            let roof = self
                                .mesa_pillar_roof_noise
                                .sample_2d(bx as f64 * roof_scale, bz as f64 * roof_scale)
                                .abs();
                            bryce_height = pillar * pillar * 2.5;
                            let max_h = (roof * 50.0).ceil() + 14.0;
                            if bryce_height > max_h {
                                bryce_height = max_h;
                            }
                            bryce_height += 64.0;
                        }
                    }

                    let is_wooded = base_biome_id == biomes::MESA_PLATEAU_F;
                    let surface_depth = (noise_val / 3.0 + 3.0 + rng.next_f64() * 0.25) as i32;
                    let cos_band = (noise_val / 3.0 * std::f64::consts::PI).cos() > 0.0;
                    let mut remaining_depth: i32 = -1;
                    let mut placed_red_sand = false;
                    let mut mesa_filler = gen_blocks::STAINED_CLAY_WHITE;

                    for y in (0..=255usize).rev() {
                        let yi = y as i32;
                        if chunk.get_block(lx, y, lz) == blocks::AIR && yi < bryce_height as i32 {
                            chunk.set_block(lx, y, lz, blocks::STONE);
                        }
                        if yi <= rng.next_int(5) {
                            chunk.set_block(lx, y, lz, blocks::BEDROCK);
                        } else {
                            let existing = chunk.get_block(lx, y, lz);
                            if existing == blocks::AIR {
                                remaining_depth = -1;
                            } else if existing == blocks::STONE {
                                if remaining_depth == -1 {
                                    placed_red_sand = false;
                                    if surface_depth <= 0 {
                                        mesa_filler = blocks::STONE;
                                    } else if yi >= sea_level - 4 && yi <= sea_level + 1 {
                                        mesa_filler = gen_blocks::STAINED_CLAY_WHITE;
                                    }
                                    remaining_depth = surface_depth + (yi - sea_level).max(0);
                                    if yi >= sea_level - 1 {
                                        if is_wooded && yi > 86 + surface_depth * 2 {
                                            let top = if cos_band {
                                                gen_blocks::COARSE_DIRT
                                            } else {
                                                gen_blocks::GRASS
                                            };
                                            chunk.set_block(lx, y, lz, top);
                                        } else if yi > sea_level + 3 + surface_depth {
                                            let clay = if !(64..=127).contains(&y) {
                                                gen_blocks::STAINED_CLAY_ORANGE
                                            } else if cos_band {
                                                gen_blocks::HARDENED_CLAY
                                            } else {
                                                self.mesa_clay_band_at(arg_x, y, arg_z)
                                            };
                                            chunk.set_block(lx, y, lz, clay);
                                        } else {
                                            chunk.set_block(lx, y, lz, gen_blocks::RED_SAND);
                                            placed_red_sand = true;
                                        }
                                    } else {
                                        let below_sea = if blocks::block_id(mesa_filler) == 159 {
                                            gen_blocks::STAINED_CLAY_ORANGE
                                        } else {
                                            mesa_filler
                                        };
                                        chunk.set_block(lx, y, lz, below_sea);
                                    }
                                } else if remaining_depth > 0 {
                                    remaining_depth -= 1;
                                    if placed_red_sand {
                                        chunk.set_block(lx, y, lz, gen_blocks::STAINED_CLAY_ORANGE);
                                    } else {
                                        chunk.set_block(
                                            lx,
                                            y,
                                            lz,
                                            self.mesa_clay_band_at(arg_x, y, arg_z),
                                        );
                                    }
                                }
                            }
                        }
                    }
                    continue;
                }

                // BiomeGenSwamp surface water + lily pad puddles at y = 62
                // (`BiomeGenSwamp.java:42`: uses un-swapped `var4, var5` == `arg_x, arg_z`).
                if base_biome_id == biomes::SWAMPLAND {
                    let swamp_noise = self
                        .grass_color_noise
                        .sample_2d((arg_x as f64) * 0.25, (arg_z as f64) * 0.25);
                    if swamp_noise > 0.0 {
                        for y in (0..=255usize).rev() {
                            let block_state = chunk.get_block(lx, y, lz);
                            if block_state != blocks::AIR {
                                if y == 62 && block_state != blocks::WATER {
                                    chunk.set_block(lx, y, lz, blocks::WATER);
                                    if swamp_noise < 0.12 {
                                        chunk.set_block(lx, y + 1, lz, gen_blocks::WATERLILY);
                                    }
                                }
                                break;
                            }
                        }
                    }
                }

                let (base_top, base_filler) = biome.surface_for_noise(noise_val);
                tops[biome_id as usize] = Some(base_top);
                let mut top_block = Some(base_top);
                let mut filler_block = base_filler;

                let mut remaining_depth: i32 = -1;
                let surface_depth = (noise_val / 3.0 + 3.0 + rng.next_f64() * 0.25) as i32;

                let xz = (lz << 4) | lx;
                let can_form_sandstone =
                    base_filler == gen_blocks::SAND || base_filler == gen_blocks::RED_SAND;
                if !can_form_sandstone {
                    // Non-sand column: `rng` executes ONLY 251 `next_int(5)` discards for
                    // `y = 255..=5`, 4 bedrock rolls for `y = 4..=1`, and 1 discard for `y = 0`.
                    // Batch all RNG work up front in 16-way ILP and scan only `sy = max_sy..=0`!
                    rng.skip_next_int_5_n(251);
                    let br4 = 4 <= rng.next_int(5);
                    let br3 = 3 <= rng.next_int(5);
                    let br2 = 2 <= rng.next_int(5);
                    let br1 = 1 <= rng.next_int(5);
                    rng.skip_next_int_5();

                    for sy in (1..=max_sy).rev() {
                        let Some(section) = chunk.sections[sy].as_mut() else {
                            remaining_depth = -1;
                            continue;
                        };
                        if remaining_depth == 0 && section.non_air_count == 4096 {
                            continue;
                        }
                        let base_y = sy << 4;
                        let states = &mut section.states;
                        for ly in (0..16usize).rev() {
                            let idx = (ly << 8) | xz;
                            let existing = states[idx];
                            if existing == blocks::AIR {
                                remaining_depth = -1;
                            } else if existing == blocks::STONE {
                                if remaining_depth == -1 {
                                    let y = base_y | ly;
                                    let yi = y as i32;
                                    if surface_depth <= 0 {
                                        top_block = None;
                                        filler_block = blocks::STONE;
                                    } else if yi >= sea_level - 4 && yi <= sea_level + 1 {
                                        top_block = Some(base_top);
                                        filler_block = base_filler;
                                    }
                                    if yi < sea_level && top_block.is_none() {
                                        if self.float_temperature(biome, arg_x, y, arg_z) < 0.15 {
                                            top_block = Some(gen_blocks::ICE);
                                        } else {
                                            top_block = Some(blocks::WATER);
                                        }
                                    }
                                    remaining_depth = surface_depth;
                                    let new_blk = if yi >= sea_level - 1 {
                                        top_block.unwrap_or(blocks::AIR)
                                    } else if yi < sea_level - 7 - surface_depth {
                                        top_block = None;
                                        filler_block = blocks::STONE;
                                        gen_blocks::GRAVEL
                                    } else {
                                        filler_block
                                    };
                                    states[idx] = new_blk;
                                    if new_blk == blocks::AIR {
                                        section.non_air_count -= 1;
                                    }
                                } else if remaining_depth > 0 {
                                    remaining_depth -= 1;
                                    states[idx] = filler_block;
                                    if filler_block == blocks::AIR {
                                        section.non_air_count -= 1;
                                    }
                                }
                            }
                        }
                    }

                    // Section `sy = 0` (`y = 15..=0`) with pre-rolled bedrock flags.
                    if remaining_depth == 0
                        && let Some(sec0) = chunk.sections[0].as_mut()
                        && sec0.non_air_count == 4096
                    {
                        if br4 {
                            sec0.states[(4 << 8) | xz] = blocks::BEDROCK;
                        }
                        if br3 {
                            sec0.states[(3 << 8) | xz] = blocks::BEDROCK;
                        }
                        if br2 {
                            sec0.states[(2 << 8) | xz] = blocks::BEDROCK;
                        }
                        if br1 {
                            sec0.states[(1 << 8) | xz] = blocks::BEDROCK;
                        }
                        sec0.states[xz] = blocks::BEDROCK;
                    } else {
                        let br = [true, br1, br2, br3, br4];
                        for y in (0..16usize).rev() {
                            if y <= 4 && br[y] {
                                chunk.set_block(lx, y, lz, blocks::BEDROCK);
                                continue;
                            }
                            let existing = chunk.get_block(lx, y, lz);
                            if existing == blocks::AIR {
                                remaining_depth = -1;
                            } else if existing == blocks::STONE {
                                let yi = y as i32;
                                if remaining_depth == -1 {
                                    if surface_depth <= 0 {
                                        top_block = None;
                                        filler_block = blocks::STONE;
                                    } else if yi >= sea_level - 4 && yi <= sea_level + 1 {
                                        top_block = Some(base_top);
                                        filler_block = base_filler;
                                    }
                                    if yi < sea_level && top_block.is_none() {
                                        if self.float_temperature(biome, arg_x, y, arg_z) < 0.15 {
                                            top_block = Some(gen_blocks::ICE);
                                        } else {
                                            top_block = Some(blocks::WATER);
                                        }
                                    }
                                    remaining_depth = surface_depth;
                                    if yi >= sea_level - 1 {
                                        chunk.set_block(
                                            lx,
                                            y,
                                            lz,
                                            top_block.unwrap_or(blocks::AIR),
                                        );
                                    } else if yi < sea_level - 7 - surface_depth {
                                        top_block = None;
                                        filler_block = blocks::STONE;
                                        chunk.set_block(lx, y, lz, gen_blocks::GRAVEL);
                                    } else {
                                        chunk.set_block(lx, y, lz, filler_block);
                                    }
                                } else if remaining_depth > 0 {
                                    remaining_depth -= 1;
                                    chunk.set_block(lx, y, lz, filler_block);
                                }
                            }
                        }
                    }
                    continue;
                }

                // Sand / Red Sand column: skip all empty sky sections above `max_sy` in one batch.
                if empty_top_skips > 0 {
                    rng.skip_next_int_5_n(empty_top_skips);
                }
                for sy in (0..=max_sy).rev() {
                    if sy > 0 && chunk.sections[sy].is_none() {
                        rng.skip_next_int_5_x16();
                        remaining_depth = -1;
                        continue;
                    }
                    let base_y = sy << 4;
                    if sy > 0 {
                        let section = chunk.sections[sy].as_mut().unwrap();
                        if remaining_depth == 0 && section.non_air_count == 4096 {
                            rng.skip_next_int_5_x16();
                            continue;
                        }
                        for ly in (0..16usize).rev() {
                            rng.skip_next_int_5();
                            let y = base_y | ly;
                            let yi = y as i32;
                            let idx = (ly << 8) | xz;
                            let existing = section.states[idx];
                            if existing == blocks::AIR {
                                remaining_depth = -1;
                            } else if existing == blocks::STONE {
                                if remaining_depth == -1 {
                                    if surface_depth <= 0 {
                                        top_block = None;
                                        filler_block = blocks::STONE;
                                    } else if yi >= sea_level - 4 && yi <= sea_level + 1 {
                                        top_block = Some(base_top);
                                        filler_block = base_filler;
                                    }

                                    if yi < sea_level && top_block.is_none() {
                                        if self.float_temperature(biome, arg_x, y, arg_z) < 0.15 {
                                            top_block = Some(gen_blocks::ICE);
                                        } else {
                                            top_block = Some(blocks::WATER);
                                        }
                                    }

                                    remaining_depth = surface_depth;
                                    let new_blk = if yi >= sea_level - 1 {
                                        top_block.unwrap_or(blocks::AIR)
                                    } else if yi < sea_level - 7 - surface_depth {
                                        top_block = None;
                                        filler_block = blocks::STONE;
                                        gen_blocks::GRAVEL
                                    } else {
                                        filler_block
                                    };
                                    section.states[idx] = new_blk;
                                    if new_blk == blocks::AIR {
                                        section.non_air_count -= 1;
                                    }
                                } else if remaining_depth > 0 {
                                    remaining_depth -= 1;
                                    section.states[idx] = filler_block;
                                    if filler_block == blocks::AIR {
                                        section.non_air_count -= 1;
                                    }
                                    if remaining_depth == 0
                                        && (filler_block == gen_blocks::SAND
                                            || filler_block == gen_blocks::RED_SAND)
                                    {
                                        let is_red = filler_block == gen_blocks::RED_SAND;
                                        remaining_depth = rng.next_int(4) + (yi - 63).max(0);
                                        filler_block = if is_red {
                                            gen_blocks::RED_SANDSTONE
                                        } else {
                                            gen_blocks::SANDSTONE
                                        };
                                    }
                                }
                            }
                        }
                    } else if remaining_depth == 0
                        && let Some(sec0) = chunk.sections[0].as_mut()
                        && sec0.non_air_count == 4096
                    {
                        rng.skip_next_int_5_x11();
                        for y in (1..=4usize).rev() {
                            if (y as i32) <= rng.next_int(5) {
                                sec0.states[(y << 8) | xz] = blocks::BEDROCK;
                            }
                        }
                        rng.skip_next_int_5();
                        sec0.states[xz] = blocks::BEDROCK;
                    } else {
                        for ly in (0..16usize).rev() {
                            let y = ly;
                            let yi = y as i32;
                            if yi <= rng.next_int(5) {
                                chunk.set_block(lx, y, lz, blocks::BEDROCK);
                            } else {
                                let existing = chunk.get_block(lx, y, lz);
                                if existing == blocks::AIR {
                                    remaining_depth = -1;
                                } else if existing == blocks::STONE {
                                    if remaining_depth == -1 {
                                        if surface_depth <= 0 {
                                            top_block = None;
                                            filler_block = blocks::STONE;
                                        } else if yi >= sea_level - 4 && yi <= sea_level + 1 {
                                            top_block = Some(base_top);
                                            filler_block = base_filler;
                                        }

                                        if yi < sea_level && top_block.is_none() {
                                            if self.float_temperature(biome, arg_x, y, arg_z)
                                                < 0.15
                                            {
                                                top_block = Some(gen_blocks::ICE);
                                            } else {
                                                top_block = Some(blocks::WATER);
                                            }
                                        }

                                        remaining_depth = surface_depth;
                                        if yi >= sea_level - 1 {
                                            chunk.set_block(
                                                lx,
                                                y,
                                                lz,
                                                top_block.unwrap_or(blocks::AIR),
                                            );
                                        } else if yi < sea_level - 7 - surface_depth {
                                            top_block = None;
                                            filler_block = blocks::STONE;
                                            chunk.set_block(lx, y, lz, gen_blocks::GRAVEL);
                                        } else {
                                            chunk.set_block(lx, y, lz, filler_block);
                                        }
                                    } else if remaining_depth > 0 {
                                        remaining_depth -= 1;
                                        chunk.set_block(lx, y, lz, filler_block);
                                        if remaining_depth == 0
                                            && (filler_block == gen_blocks::SAND
                                                || filler_block == gen_blocks::RED_SAND)
                                        {
                                            let is_red = filler_block == gen_blocks::RED_SAND;
                                            remaining_depth = rng.next_int(4) + (yi - 63).max(0);
                                            filler_block = if is_red {
                                                gen_blocks::RED_SANDSTONE
                                            } else {
                                                gen_blocks::SANDSTONE
                                            };
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        tops
    }

    pub(super) fn carve_caves(
        &self, chunk_x: i32, chunk_z: i32, chunk: &mut ChunkColumn, tops: &super::carvers::SurfaceTops,
    ) {
        super::carvers::caves(self.seed, chunk_x, chunk_z, chunk, super::carvers::Dimension::Overworld, tops);
    }

    pub(super) fn carve_ravines(
        &self, chunk_x: i32, chunk_z: i32, chunk: &mut ChunkColumn, tops: &super::carvers::SurfaceTops,
    ) {
        super::carvers::ravines(self.seed, chunk_x, chunk_z, chunk, tops);
    }

    /// Generates the raw unpopulated Minecraft 1.8.9 Overworld `ChunkColumn` matching
    /// `ChunkProviderGenerate::provideChunk` (steps 1–4: biome generation, 3D density stone/water,
    /// `replaceBlocksForBiome`, `MapGenCaves`, and `MapGenRavine`).
    pub fn generate_raw_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumn {
        let mut chunk = ChunkColumn::new(ChunkPos::new(chunk_x, chunk_z));
        let mut rng = WorldGenRng::new(
            (chunk_x as i64)
                .wrapping_mul(341_873_128_712)
                .wrapping_add((chunk_z as i64).wrapping_mul(132_897_987_541)),
        );

        // 1. Fetch 1:4 scale `biomes_10x10` (for height blending) and 1:1 scale `col.biomes`
        //    (`biomes[z << 4 | x]`) in a single `GenLayerRiverMix` + `GenLayerVoronoiZoom` pass.
        let mut biomes_10x10 = [biomes::PLAINS; 100];
        self.biome_layers
            .fill_chunk_biomes_and_gen_grid(chunk_x, chunk_z, &mut biomes_10x10, &mut chunk.biomes);

        // 2. 3D density field (`5x33x5`) -> stone & sea-level water (`y < 63`).
        self.set_blocks_in_chunk(chunk_x, chunk_z, &biomes_10x10, &mut chunk);

        // 3. `replaceBlocksForBiome` (bedrock floor y=0..=4, grass/dirt/sand/sandstone/mesa/mycelium).
        let tops = self.replace_blocks_for_biome(chunk_x, chunk_z, &mut rng, &mut chunk);

        // 4. Vanilla 1.8.9 Cave & Ravine Carvers (`MapGenCaves` & `MapGenRavine`).
        if self.settings.use_caves {
            self.carve_caves(chunk_x, chunk_z, &mut chunk, &tops);
        }
        if self.settings.use_ravines {
            self.carve_ravines(chunk_x, chunk_z, &mut chunk, &tops);
        }

        chunk
    }

    pub(super) fn initial_column(&self, cx: i32, cz: i32) -> super::population::BaseColumn {
        super::population::BaseColumn {
            chunk: self.generate_raw_chunk(cx, cz),
            start: super::overworld_structures::geometry::MapSeed::new(self.seed).population(cx, cz),
        }
    }

    /// Generates a deterministic, fully decorated, skylit Minecraft 1.8.9 Overworld `ChunkColumn`.
    pub fn generate_chunk(&self, chunk_x: i32, chunk_z: i32) -> ChunkColumn {
        let mut chunk = self.populate_column(chunk_x, chunk_z);
        Self::finish_column(&mut chunk);
        chunk
    }

    pub(super) fn finish_column(chunk: &mut ChunkColumn) {
        compute_chunk_skylight(chunk);
        compute_chunk_blocklight(chunk);
        chunk.dirty = true;
    }

    /// Checks if `(lx, stand_y, lz)` in `col` is a safe dry surface player spawn column.
    ///
    /// Stops at the highest solid or liquid surface block from sky down so players NEVER spawn
    /// inside subterranean caves or underwater, and rejects water, lava, cactus, and fire hazards.
    pub(super) fn is_safe_spawn_column(&self, chunk: &ChunkColumn, lx: usize, lz: usize) -> Option<i32> {
        let mut surface_y = None;
        for y in (self.settings.sea_level..=250).rev() {
            let block_state = chunk.get_block(lx, y, lz);
            let id = blocks::block_id(block_state);
            // Skip open air, leaves, snow layers, and passable ground flora when scanning down from sky.
            if matches!(id, 0 | 18 | 31 | 32 | 37 | 38 | 78 | 106 | 161 | 175) {
                continue;
            }
            surface_y = Some(y);
            break;
        }
        let ground_y = surface_y?;
        let stand_y = ground_y + 1;
        if stand_y + 1 >= 255 {
            return None;
        }

        let ground = chunk.get_block(lx, ground_y, lz);
        let ground_id = blocks::block_id(ground);
        // Must be solid dry surface ground (rejects water 8/9, lava 10/11, cactus 81, fire 51, ice 79, etc.).
        let valid_ground = matches!(ground_id, 1 | 2 | 3 | 12 | 13 | 24 | 80 | 110 | 159 | 172 | 179);
        if !valid_ground {
            return None;
        }

        // Require 2 passable non-hazardous air blocks above ground (feet + head).
        let feet = chunk.get_block(lx, stand_y, lz);
        let head = chunk.get_block(lx, stand_y + 1, lz);
        if !Self::is_passable_spawn_air(feet) || !Self::is_passable_spawn_air(head) {
            return None;
        }

        // Reject immediate horizontal hazards (lava, fire, cactus) next to feet or ground.
        for (dx, dz) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
            let nx = lx as i32 + dx;
            let nz = lz as i32 + dz;
            if (0..16).contains(&nx) && (0..16).contains(&nz) {
                let (ux, uz) = (nx as usize, nz as usize);
                for check_y in [ground_y, stand_y, stand_y + 1] {
                    let nid = blocks::block_id(chunk.get_block(ux, check_y, uz));
                    if matches!(nid, 10 | 11 | 51 | 81) {
                        return None;
                    }
                }
            }
        }

        Some(stand_y as i32)
    }

    #[inline]
    pub(super) fn is_passable_spawn_air(state: u16) -> bool {
        let id = blocks::block_id(state);
        if matches!(id, 8 | 9 | 10 | 11 | 51 | 81) {
            return false;
        }
        !block_props(state).solid_collision
    }

    /// Finds a deterministic, safe, dry surface spawn point `[x, y, z]` near `(0, 0)` with a
    /// strict bounded chunk-generation budget (`MAX_GENERATED_CHUNKS = 32`) so it never freezes
    /// the main thread even on ocean-heavy seeds.
    ///
    /// Guarantees that `(x, y - 1, z)` is solid dry surface terrain (`y >= sea_level`), not in
    /// a subterranean cave, and both `(x, y, z)` and `(x, y + 1, z)` are unobstructed non-liquid,
    /// non-hazardous space in `generate_chunk`.
    pub fn find_spawn_point(&self) -> [i32; 3] {
        const MAX_RADIUS: i32 = 24;
        const MAX_GENERATED_CHUNKS: usize = 32;
        let max_chunks = ((2 * MAX_RADIUS + 1) * (2 * MAX_RADIUS + 1)) as usize;
        let mut generated_chunks = 0usize;

        // Pass 0: prefer dry non-ocean/non-river land biomes; Pass 1: any biome with dry surface.
        for pass in 0..2 {
            let mut cx = 0i32;
            let mut cz = 0i32;
            let mut step = 1i32;
            let mut visited = 0usize;

            while visited < max_chunks && generated_chunks < MAX_GENERATED_CHUNKS {
                let center_biome = self.select_biome(cx * 16 + 8, cz * 16 + 8);
                let biome_allowed = pass == 1
                    || !matches!(
                        center_biome,
                        biomes::OCEAN
                            | biomes::DEEP_OCEAN
                            | biomes::FROZEN_OCEAN
                            | biomes::RIVER
                            | biomes::FROZEN_RIVER
                            | biomes::SWAMPLAND
                    );
                if biome_allowed {
                    // Cheap surface height pre-filter before paying for full chunk generation.
                    let est_y = self.surface_height_at(cx * 16 + 8, cz * 16 + 8);
                    if pass == 1 || est_y >= self.settings.sea_level as i32 {
                        let chunk = self.generate_chunk(cx, cz);
                        generated_chunks += 1;
                        for offset in [8usize, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15, 0] {
                            for lz in [8usize, 7, 9, 6, 10, 4, 12, 2, 14] {
                                let lx = offset;
                                if let Some(stand_y) = self.is_safe_spawn_column(&chunk, lx, lz) {
                                    return [cx * 16 + lx as i32, stand_y, cz * 16 + lz as i32];
                                }
                            }
                        }
                    }
                }
                visited += 1;

                // Advance deterministic square spiral.
                let dx_dir;
                let dz_dir;
                let phase = (step - 1) & 3;
                match phase {
                    0 => {
                        dx_dir = 1;
                        dz_dir = 0;
                    }
                    1 => {
                        dx_dir = 0;
                        dz_dir = 1;
                    }
                    2 => {
                        dx_dir = -1;
                        dz_dir = 0;
                    }
                    _ => {
                        dx_dir = 0;
                        dz_dir = -1;
                    }
                }
                let leg_len = (step + 1) / 2;
                let leg_start = {
                    let k = (step - 1) / 2;
                    let full_pairs = k * (k + 1);
                    if (step - 1) % 2 == 0 {
                        full_pairs
                    } else {
                        full_pairs + (k + 1)
                    }
                };
                cx += dx_dir;
                cz += dz_dir;
                if visited as i32 >= leg_start + leg_len {
                    step += 1;
                }
            }
        }

        let fallback_y = self.surface_height_at(0, 0).max(self.settings.sea_level as i32) + 1;
        [0, fallback_y, 0]
    }
}

/// Samples the deterministic Overworld terrain surface Y at world coordinates `(x, z)` for `seed`.
#[cfg(test)]
pub(super) fn surface_height(seed: i64, x: i32, z: i32) -> i32 {
    OverworldGenerator::new(seed).surface_height_at(x, z)
}

/// Finds a deterministic, bounded-time safe spawn `[x, y, z]` for the requested `seed` and
/// `world_type` (`"default"`, `"flat"` / `"superflat"` / preset string, `"nether"`, `"end"`).
///
/// Guarantees a solid dry surface block with 2 air blocks above, avoiding water, lava, cactus,
/// fire, and subterranean caves, and strictly bounds chunk evaluations so it never freezes.
#[cfg(test)]
pub(super) fn find_safe_spawn(seed: i64, world_type: &str) -> [i32; 3] {
    let trimmed = world_type.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "flat" || lower == "superflat" {
        let info = FlatGeneratorInfo::default_preset();
        return [0, info.total_height() as i32, 0];
    }
    if trimmed.contains(';') {
        let info = parse_flat_preset(trimmed);
        return [0, info.total_height() as i32, 0];
    }
    match lower.as_str() {
        "nether" | "hell" => NetherGenerator::new(seed).find_spawn_point(),
        "end" | "the_end" | "sky" => EndGenerator::new(seed).find_spawn_point(),
        _ => OverworldGenerator::new(seed).find_spawn_point(),
    }
}

/// Deterministically returns the vanilla 1.8.9 Mob Spawner (`52`) `EntityId` string for any
/// generated spawner at `(dim, x, y, z)`:
/// - Nether (`dim == -1`): `"Blaze"` (Nether Fortress Blaze spawner balconies)
/// - Overworld Stronghold End Portal Room: `"Silverfish"`
/// - Overworld Abandoned Mineshaft: `"CaveSpider"`
/// - Overworld Simple Dungeon: exact vanilla 50% `"Zombie"`, 25% `"Skeleton"`, 25% `"Spider"`
///   matching `WorldGenDungeons.SPAWNERTYPES`.
#[cfg(test)]
pub(super) fn spawner_entity_at(seed: i64, dim: i8, x: i32, y: i32, z: i32) -> &'static str {
    if dim == -1 {
        return "Blaze";
    }
    if dim == 0 {
        let ov = OverworldGenerator::new(seed);
        return ov.spawner_entity_at(x, y, z);
    }

    "Zombie"
}

// ============================================================================
// 5b. Standalone Vanilla 1.8.9 WorldGen Decorators
//     (`WorldGenIceSpike`, `WorldGenIcePath`, `WorldGenBigMushroom`, `WorldGeneratorBonusChest`)
// ============================================================================

#[inline]
fn is_bonus_chest_passable(state: u16) -> bool {
    matches!(
        blocks::block_id(state),
        0 | 18 | 31 | 32 | 37 | 38 | 78 | 106 | 161 | 175
    )
}

#[inline]
fn is_bonus_chest_open(state: u16) -> bool {
    matches!(blocks::block_id(state), 0 | 31 | 32 | 37 | 38 | 78)
}

#[inline]
fn is_solid_top_surface(state: u16) -> bool {
    let id = blocks::block_id(state);
    id != 0 && block_props(state).opaque && !matches!(id, 18 | 161)
}

/// Generates an authentic vanilla 1.8.9 Packed Ice spire (`WorldGenIceSpike.java`)
/// at local column `(lx, lz)` on top of Snow Block (`80`).
///
/// Produces both regular tapered spires (`7..=16` blocks tall above ground) and rare giant
/// spires (`1/60` when `width > 1`, lifting apex `10..=39` blocks higher for `25..=40+` block
/// tall towers) with downward snow/ice/dirt base blending into `Packed Ice` (`174`).
pub fn generate_ice_spike(chunk: &mut ChunkColumn, rng: &mut WorldGenRng, lx: usize, lz: usize) -> bool {
    if lx >= 16 || lz >= 16 {
        return false;
    }

    let Some(mut y) = OverworldGenerator::surface_y(chunk, lx, lz) else {
        return false;
    };
    while y > 2 && matches!(blocks::block_id(chunk.get_block(lx, y, lz)), 0 | 78) {
        y -= 1;
    }
    if chunk.get_block(lx, y, lz) != gen_blocks::SNOW_BLOCK {
        return false;
    }

    let mut origin_y = y as i32 + rng.next_int(4);
    let spike_height = rng.next_int(4) + 7;
    let spike_width = spike_height / 4 + rng.next_int(2);
    if spike_width > 1 && rng.next_int(60) == 0 {
        origin_y += 10 + rng.next_int(30);
    }

    let is_cone_replaceable = |st: u16| matches!(blocks::block_id(st), 0 | 3 | 78 | 79 | 80);

    for dy in 0..spike_height {
        let f = (1.0f32 - (dy as f32) / (spike_height as f32)) * (spike_width as f32);
        let rad = f.ceil() as i32;

        for dx in -rad..=rad {
            let fx = (dx.abs() as f32) - 0.25f32;
            for dz in -rad..=rad {
                let fz = (dz.abs() as f32) - 0.25f32;
                let inside = (dx == 0 && dz == 0) || (fx * fx + fz * fz <= f * f);
                let on_edge = dx == -rad || dx == rad || dz == -rad || dz == rad;
                if inside && (!on_edge || rng.next_f32() <= 0.75f32) {
                    let nx = lx as i32 + dx;
                    let nz = lz as i32 + dz;
                    if (0..16).contains(&nx) && (0..16).contains(&nz) {
                        let ny = origin_y + dy;
                        if (1..255).contains(&ny)
                            && is_cone_replaceable(chunk.get_block(nx as usize, ny as usize, nz as usize))
                        {
                            chunk.set_block(nx as usize, ny as usize, nz as usize, gen_blocks::PACKED_ICE);
                        }
                        if dy != 0 && rad > 1 {
                            let ny_down = origin_y - dy;
                            if (1..255).contains(&ny_down)
                                && is_cone_replaceable(chunk.get_block(
                                    nx as usize,
                                    ny_down as usize,
                                    nz as usize,
                                ))
                            {
                                chunk.set_block(
                                    nx as usize,
                                    ny_down as usize,
                                    nz as usize,
                                    gen_blocks::PACKED_ICE,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    let base_r = (spike_width - 1).clamp(0, 1);
    let ground_yi = y as i32;
    for dx in -base_r..=base_r {
        for dz in -base_r..=base_r {
            let nx = lx as i32 + dx;
            let nz = lz as i32 + dz;
            if !(0..16).contains(&nx) || !(0..16).contains(&nz) {
                continue;
            }
            let mut py = origin_y - 1;
            let mut run = if dx.abs() == 1 && dz.abs() == 1 {
                rng.next_int(5)
            } else {
                50
            };

            // Grounding pass: continuously anchor the central stem (and cardinal base) all the way
            // down into the snow surface so giant or sloped spikes never hover disconnected above ground.
            while py > 50 {
                if py < 255 {
                    let cur = chunk.get_block(nx as usize, py as usize, nz as usize);
                    if !matches!(blocks::block_id(cur), 0 | 2 | 3 | 78 | 79 | 80 | 174) {
                        break;
                    }
                    chunk.set_block(nx as usize, py as usize, nz as usize, gen_blocks::PACKED_ICE);
                }
                py -= 1;
                if py <= ground_yi || (dx.abs() == 1 && dz.abs() == 1) {
                    run -= 1;
                    if run <= 0 {
                        // Only introduce vanilla gaps below ground level on the stem, or skip corner icicles
                        // once below the snow surface so no disconnected ice blocks float in mid-air.
                        if py > ground_yi {
                            if dx == 0 && dz == 0 {
                                run = 50;
                            } else {
                                break;
                            }
                        } else {
                            py -= rng.next_int(5) + 1;
                            run = rng.next_int(5);
                        }
                    }
                }
            }
        }
    }

    true
}

/// Generates an authentic vanilla 1.8.9 circular Packed Ice ground patch (`WorldGenIcePath.java`)
/// at local column `(lx, lz)` on top of Snow Block (`80`).
pub fn generate_ice_path(
    chunk: &mut ChunkColumn,
    rng: &mut WorldGenRng,
    lx: usize,
    lz: usize,
    base_path_width: i32,
) -> bool {
    if lx >= 16 || lz >= 16 {
        return false;
    }

    let Some(mut y) = OverworldGenerator::surface_y(chunk, lx, lz) else {
        return false;
    };
    while y > 2 && matches!(blocks::block_id(chunk.get_block(lx, y, lz)), 0 | 78) {
        y -= 1;
    }
    if chunk.get_block(lx, y, lz) != gen_blocks::SNOW_BLOCK {
        return false;
    }

    let radius = rng.next_int((base_path_width - 2).max(1)) + 2;
    for dx in -radius..=radius {
        for dz in -radius..=radius {
            if dx * dx + dz * dz <= radius * radius {
                let nx = lx as i32 + dx;
                let nz = lz as i32 + dz;
                if (0..16).contains(&nx) && (0..16).contains(&nz) {
                    for dy in -1i32..=1 {
                        let ny = y as i32 + dy;
                        if (1..255).contains(&ny) {
                            let cur = chunk.get_block(nx as usize, ny as usize, nz as usize);
                            if matches!(blocks::block_id(cur), 3 | 79 | 80) {
                                chunk.set_block(
                                    nx as usize,
                                    ny as usize,
                                    nz as usize,
                                    gen_blocks::PACKED_ICE,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    true
}

/// Generates an authentic vanilla 1.8.9 Huge Brown (`99`) or Huge Red (`100`) Mushroom
/// (`WorldGenBigMushroom.java`) standing on `(lx, ground_y, lz)`.
///
/// - Height: `4..=6` stem blocks (`meta = 10`).
/// - Huge Brown Mushroom (`99`): flat `7x7` cap (corners omitted) with exact `BlockHugeMushroom`
///   directional cap metadata `1..=9`.
/// - Huge Red Mushroom (`100`): domed `5x5` cap (`3x3` top + 3 skirt rings) with exact
///   `BlockHugeMushroom` directional cap metadata `1..=9`.
/// - When `is_red` is `None`, randomly picks Red or Brown via `rng.next_bool()`.
pub fn generate_big_mushroom(
    chunk: &mut ChunkColumn,
    rng: &mut WorldGenRng,
    lx: usize,
    ground_y: usize,
    lz: usize,
    is_red: Option<bool>,
) -> bool {
    let is_red = is_red.unwrap_or_else(|| rng.next_bool());
    let height = (rng.next_int(3) + 4) as usize;
    let base_y = ground_y + 1;
    let cap_r: i32 = if is_red { 2 } else { 3 };
    if base_y < 1 || base_y + height + 1 >= 256 {
        return false;
    }
    if (lx as i32) < cap_r
        || (lx as i32) + cap_r >= 16
        || (lz as i32) < cap_r
        || (lz as i32) + cap_r >= 16
    {
        return false;
    }
    let ground = chunk.get_block(lx, ground_y, lz);
    // Exact `WorldGenBigMushroom.java:58`: accepts any `Blocks.dirt` variant (Dirt, Coarse Dirt, Podzol), Grass, or Mycelium.
    if !matches!(blocks::block_id(ground), 2 | 3 | 110) {
        return false;
    }

    for y in base_y..=(base_y + height + 1) {
        let r = if y <= base_y + 3 { 0 } else { cap_r };
        for dx in -r..=r {
            for dz in -r..=r {
                let nx = (lx as i32 + dx) as usize;
                let nz = (lz as i32 + dz) as usize;
                if !OverworldGenerator::is_tree_replaceable(chunk.get_block(nx, y, nz)) {
                    return false;
                }
            }
        }
    }

    let block_base = if is_red {
        gen_blocks::RED_MUSHROOM_BLOCK
    } else {
        gen_blocks::BROWN_MUSHROOM_BLOCK
    };
    let min_cap_y = if is_red {
        base_y + height - 3
    } else {
        base_y + height
    };

    for y in min_cap_y..=(base_y + height) {
        let mut r = 1i32;
        if y < base_y + height {
            r += 1;
        }
        if !is_red {
            r = 3;
        }

        let min_x = lx as i32 - r;
        let max_x = lx as i32 + r;
        let min_z = lz as i32 - r;
        let max_z = lz as i32 + r;

        for x in min_x..=max_x {
            for z in min_z..=max_z {
                let mut meta: i32 = 5;
                if x == min_x {
                    meta -= 1;
                } else if x == max_x {
                    meta += 1;
                }
                if z == min_z {
                    meta -= 3;
                } else if z == max_z {
                    meta += 3;
                }

                if !is_red || y < base_y + height {
                    if (x == min_x || x == max_x) && (z == min_z || z == max_z) {
                        continue;
                    }
                    if (x == lx as i32 - (r - 1) && z == min_z)
                        || (x == min_x && z == lz as i32 - (r - 1))
                    {
                        meta = 1; // NORTH_WEST
                    }
                    if (x == lx as i32 + (r - 1) && z == min_z)
                        || (x == max_x && z == lz as i32 - (r - 1))
                    {
                        meta = 3; // NORTH_EAST
                    }
                    if (x == lx as i32 - (r - 1) && z == max_z)
                        || (x == min_x && z == lz as i32 + (r - 1))
                    {
                        meta = 7; // SOUTH_WEST
                    }
                    if (x == lx as i32 + (r - 1) && z == max_z)
                        || (x == max_x && z == lz as i32 + (r - 1))
                    {
                        meta = 9; // SOUTH_EAST
                    }
                }

                if meta == 5 && y < base_y + height {
                    // `BlockHugeMushroom.EnumType.ALL_INSIDE` is omitted for height >= 4.
                    continue;
                }

                let nx = x as usize;
                let nz = z as usize;
                if OverworldGenerator::is_tree_replaceable(chunk.get_block(nx, y, nz)) {
                    chunk.set_block(nx, y, nz, block_base | (meta as u16));
                }
            }
        }
    }

    let stem = block_base | 10;
    for dy in 0..height {
        if OverworldGenerator::is_tree_replaceable(chunk.get_block(lx, base_y + dy, lz)) {
            chunk.set_block(lx, base_y + dy, lz, stem);
        }
    }

    true
}

/// Places a vanilla 1.8.9 Bonus Chest (`WorldGeneratorBonusChest.java`) on solid ground
/// near `(spawn_x, spawn_z)` inside its chunk, surrounded by up to 4 Torches (`50`) on
/// adjacent open ground.
///
/// Returns `Some((chest_x, chest_y, chest_z))` in world coordinates on success, or `None`
/// if `(spawn_x, spawn_z)` is outside `chunk` or no solid surface position exists.
pub fn generate_bonus_chest(
    chunk: &mut ChunkColumn,
    seed: i64,
    spawn_x: i32,
    spawn_z: i32,
) -> Option<(i32, i32, i32)> {
    let chunk_x = chunk.pos.x;
    let chunk_z = chunk.pos.z;
    if spawn_x.div_euclid(16) != chunk_x || spawn_z.div_euclid(16) != chunk_z {
        return None;
    }

    let rng_seed = seed
        ^ (spawn_x as i64).wrapping_mul(341_873_128_712)
        ^ (spawn_z as i64).wrapping_mul(132_897_987_541)
        ^ 0xB040_C4E5;
    let mut rng = WorldGenRng::new(rng_seed);

    let place_at = |chunk: &mut ChunkColumn, lx: usize, y: usize, lz: usize| -> (i32, i32, i32) {
        chunk.set_block(lx, y, lz, gen_blocks::CHEST_NORTH);
        for (dx, dz) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
            let nx = lx as i32 + dx;
            let nz = lz as i32 + dz;
            if (0..16).contains(&nx) && (0..16).contains(&nz) {
                let ux = nx as usize;
                let uz = nz as usize;
                if is_bonus_chest_open(chunk.get_block(ux, y, uz))
                    && is_solid_top_surface(chunk.get_block(ux, y - 1, uz))
                {
                    chunk.set_block(ux, y, uz, gen_blocks::TORCH_UP);
                } else if let Some(mut sy) = OverworldGenerator::surface_y(chunk, ux, uz) {
                    while sy > 1 && is_bonus_chest_passable(chunk.get_block(ux, sy, uz)) {
                        sy -= 1;
                    }
                    if sy >= 1
                        && sy + 1 < 255
                        && (sy as i32 - (y as i32 - 1)).abs() <= 2
                        && is_bonus_chest_open(chunk.get_block(ux, sy + 1, uz))
                        && is_solid_top_surface(chunk.get_block(ux, sy, uz))
                    {
                        chunk.set_block(ux, sy + 1, uz, gen_blocks::TORCH_UP);
                    }
                }
            }
        }
        compute_chunk_blocklight(chunk);
        (chunk.pos.x * 16 + lx as i32, y as i32, chunk.pos.z * 16 + lz as i32)
    };

    let find_ground_y = |chunk: &ChunkColumn, lx: usize, lz: usize| -> Option<usize> {
        let mut y = OverworldGenerator::surface_y(chunk, lx, lz)?;
        while y > 1 && is_bonus_chest_passable(chunk.get_block(lx, y, lz)) {
            y -= 1;
        }
        if y >= 1 && y + 1 < 255 {
            Some(y)
        } else {
            None
        }
    };

    // Exact vanilla `WorldServer.createBonusChest` (10 outer tries) x `WorldGeneratorBonusChest` (4 inner tries),
    // sampling the true terrain surface height at each candidate `(cx, cz)` so slopes/hills never bury the chest.
    for _ in 0..10 {
        let tx = spawn_x + rng.next_int(6) - rng.next_int(6);
        let tz = spawn_z + rng.next_int(6) - rng.next_int(6);
        if tx.div_euclid(16) != chunk_x || tz.div_euclid(16) != chunk_z {
            continue;
        }
        if find_ground_y(chunk, tx.rem_euclid(16) as usize, tz.rem_euclid(16) as usize).is_none() {
            continue;
        }

        for _ in 0..4 {
            let cx = tx + rng.next_int(4) - rng.next_int(4);
            let _y_jitter = rng.next_int(3) - rng.next_int(3);
            let cz = tz + rng.next_int(4) - rng.next_int(4);
            if cx.div_euclid(16) != chunk_x || cz.div_euclid(16) != chunk_z {
                continue;
            }
            let lx = cx.rem_euclid(16) as usize;
            let lz = cz.rem_euclid(16) as usize;
            let Some(gy) = find_ground_y(chunk, lx, lz) else {
                continue;
            };
            let uy = gy + 1;
            if is_bonus_chest_open(chunk.get_block(lx, uy, lz))
                && is_solid_top_surface(chunk.get_block(lx, gy, lz))
            {
                return Some(place_at(chunk, lx, uy, lz));
            }
        }
    }

    // Fallback directly at `(spawn_x, spawn_z)` if random offsets all landed outside chunk or off solid ground.
    let lx = spawn_x.rem_euclid(16) as usize;
    let lz = spawn_z.rem_euclid(16) as usize;
    if let Some(gy) = find_ground_y(chunk, lx, lz) {
        let uy = gy + 1;
        if is_bonus_chest_open(chunk.get_block(lx, uy, lz))
            && is_solid_top_surface(chunk.get_block(lx, gy, lz))
        {
            return Some(place_at(chunk, lx, uy, lz));
        }
    }

    None
}
