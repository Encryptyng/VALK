//! Simplex samples and multi-octave regions used by biome and surface generation.

use super::{WorldGenRng, noise_seed};

/// Exact port of `net.minecraft.world.gen.NoiseGeneratorSimplex` (2D Simplex noise).
#[derive(Debug, Clone)]
pub struct NoiseGeneratorSimplex {
    permutations: [u8; 512],
    perm_mod12: [u8; 512],
    pub x_coord: f64,
    pub y_coord: f64,
    pub z_coord: f64,
}

impl NoiseGeneratorSimplex {
    const GRAD2: [[f64; 2]; 16] = [
        [1.0, 1.0],
        [-1.0, 1.0],
        [1.0, -1.0],
        [-1.0, -1.0],
        [1.0, 0.0],
        [-1.0, 0.0],
        [1.0, 0.0],
        [-1.0, 0.0],
        [0.0, 1.0],
        [0.0, -1.0],
        [0.0, 1.0],
        [0.0, -1.0],
        [0.0, 0.0],
        [0.0, 0.0],
        [0.0, 0.0],
        [0.0, 0.0],
    ];

    pub fn new(rng: &mut WorldGenRng) -> Self {
        let ([x_coord, y_coord, z_coord], permutations) = noise_seed(rng);
        let mut perm_mod12 = [0u8; 512];
        for i in 0..512 {
            perm_mod12[i] = permutations[i] % 12;
        }
        Self {
            permutations,
            perm_mod12,
            x_coord,
            y_coord,
            z_coord,
        }
    }

    #[inline]
    fn fast_floor(v: f64) -> i32 {
        if v > 0.0 { v as i32 } else { (v as i32) - 1 }
    }

    #[inline(always)]
    fn contribution(gradient: usize, x: f64, y: f64) -> f64 {
        let weight = 0.5 - x * x - y * y;
        let w2 = weight * weight;
        let [gx, gy] = Self::GRAD2[gradient & 15];
        let val = w2 * w2 * (gx * x + gy * y);
        if weight < 0.0 { 0.0 } else { val }
    }

    /// Exact port of `NoiseGeneratorSimplex.func_151605_a(double x, double y)`.
    #[inline]
    pub fn sample_2d(&self, xin: f64, yin: f64) -> f64 {
        const SQRT3: f64 = 1.7320508075688772;
        const F2: f64 = 0.5 * (SQRT3 - 1.0);
        const G2: f64 = (3.0 - SQRT3) / 6.0;

        let s = (xin + yin) * F2;
        let i = Self::fast_floor(xin + s);
        let j = Self::fast_floor(yin + s);
        let t = ((i + j) as f64) * G2;
        let x0 = xin - (i as f64 - t);
        let y0 = yin - (j as f64 - t);

        let (i1, j1) = if x0 > y0 { (1usize, 0usize) } else { (0usize, 1usize) };
        let x1 = x0 - (i1 as f64) + G2;
        let y1 = y0 - (j1 as f64) + G2;
        let x2 = x0 - 1.0 + 2.0 * G2;
        let y2 = y0 - 1.0 + 2.0 * G2;

        let ii = (i & 0xFF) as usize;
        let jj = (j & 0xFF) as usize;
        let gi0 = self.perm_mod12[(ii + self.permutations[jj] as usize) & 511] as usize;
        let gi1 = self.perm_mod12[(ii + i1 + self.permutations[(jj + j1) & 511] as usize) & 511] as usize;
        let gi2 = self.perm_mod12[(ii + 1 + self.permutations[(jj + 1) & 511] as usize) & 511] as usize;

        let n0 = Self::contribution(gi0, x0, y0);
        let n1 = Self::contribution(gi1, x1, y1);
        let n2 = Self::contribution(gi2, x2, y2);
        70.0 * (n0 + n1 + n2)
    }

    /// Exact port of `NoiseGeneratorSimplex.func_151606_a`.
    #[allow(clippy::too_many_arguments)]
    pub fn add_2d(
        &self,
        out: &mut [f64],
        x_offset: f64,
        y_offset: f64,
        x_size: usize,
        y_size: usize,
        x_scale: f64,
        y_scale: f64,
        amplitude: f64,
    ) {
        let mut idx = 0usize;
        for ly in 0..y_size {
            let yin = (y_offset + ly as f64) * y_scale + self.y_coord;
            for lx in 0..x_size {
                let xin = (x_offset + lx as f64) * x_scale + self.x_coord;
                out[idx] += self.sample_2d(xin, yin) * amplitude;
                idx += 1;
            }
        }
    }
}

/// Exact port of `net.minecraft.world.gen.NoiseGeneratorPerlin` (multi-octave 2D Simplex noise).
#[derive(Debug, Clone)]
pub struct NoiseGeneratorPerlin {
    generators: Vec<NoiseGeneratorSimplex>,
}

impl NoiseGeneratorPerlin {
    pub fn new(rng: &mut WorldGenRng, octaves: usize) -> Self {
        let mut generators = Vec::with_capacity(octaves);
        for _ in 0..octaves {
            generators.push(NoiseGeneratorSimplex::new(rng));
        }
        Self { generators }
    }

    /// Exact port of `NoiseGeneratorPerlin.func_151601_a(double x, double z)`.
    pub fn sample_2d(&self, x: f64, z: f64) -> f64 {
        let mut sum = 0.0;
        let mut freq = 1.0;
        for octave in &self.generators {
            sum += octave.sample_2d(x * freq, z * freq) / freq;
            freq /= 2.0;
        }
        sum
    }

    /// Exact port of `NoiseGeneratorPerlin.func_151599_a`.
    #[allow(clippy::too_many_arguments)]
    pub fn get_region(
        &self,
        out: Option<Vec<f64>>,
        x_offset: f64,
        y_offset: f64,
        x_size: usize,
        y_size: usize,
        x_scale: f64,
        y_scale: f64,
        scale_exponent: f64,
    ) -> Vec<f64> {
        self.get_region_ex(
            out,
            x_offset,
            y_offset,
            x_size,
            y_size,
            x_scale,
            y_scale,
            scale_exponent,
            0.5,
        )
    }

    /// Zero-allocation slice variant of [`Self::get_region`].
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn get_region_into(
        &self,
        buf: &mut [f64],
        x_offset: f64,
        y_offset: f64,
        x_size: usize,
        y_size: usize,
        x_scale: f64,
        y_scale: f64,
        scale_exponent: f64,
    ) {
        let len = x_size * y_size;
        buf[..len].fill(0.0);
        self.accumulate_region(
            &mut buf[..len],
            [x_offset, y_offset],
            [x_size, y_size],
            [x_scale, y_scale],
            scale_exponent,
            0.5,
        );
    }

    /// Exact port of `NoiseGeneratorPerlin.func_151600_a`.
    #[allow(clippy::too_many_arguments)]
    pub fn get_region_ex(
        &self,
        out: Option<Vec<f64>>,
        x_offset: f64,
        y_offset: f64,
        x_size: usize,
        y_size: usize,
        x_scale: f64,
        y_scale: f64,
        scale_exponent: f64,
        persistence: f64,
    ) -> Vec<f64> {
        let len = x_size * y_size;
        let mut buf = match out {
            Some(mut v) if v.len() >= len => {
                v.fill(0.0);
                v
            }
            _ => vec![0.0; len],
        };

        self.accumulate_region(
            &mut buf[..len],
            [x_offset, y_offset],
            [x_size, y_size],
            [x_scale, y_scale],
            scale_exponent,
            persistence,
        );
        buf
    }

    fn accumulate_region(
        &self,
        buf: &mut [f64],
        [x_offset, y_offset]: [f64; 2],
        [x_size, y_size]: [usize; 2],
        [x_scale, y_scale]: [f64; 2],
        scale_exponent: f64,
        persistence: f64,
    ) {
        let mut freq = 1.0f64;
        let mut amp_scale = 1.0f64;
        for octave in &self.generators {
            octave.add_2d(
                buf,
                x_offset,
                y_offset,
                x_size,
                y_size,
                x_scale * amp_scale * freq,
                y_scale * amp_scale * freq,
                0.55 / freq,
            );
            amp_scale *= scale_exponent;
            freq *= persistence;
        }
    }
}
