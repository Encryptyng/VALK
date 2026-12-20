//! Gradient noise for flat columns and volumetric terrain.

use super::{WorldGenRng, floor_double_long, noise_seed};

/// Exact port of `net.minecraft.world.gen.NoiseGeneratorImproved`.
#[derive(Debug, Clone)]
pub struct NoiseGeneratorImproved {
    permutations: [u8; 512],
    pub x_coord: f64,
    pub y_coord: f64,
    pub z_coord: f64,
}

impl NoiseGeneratorImproved {
    /// Exact `field_152381_e` gradient X table.
    const GRAD_X: [f64; 16] = [
        1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0,
    ];
    /// Exact `field_152382_f` gradient Y table.
    const GRAD_Y: [f64; 16] = [
        1.0, 1.0, -1.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0, 1.0, -1.0,
    ];
    /// Exact `field_152383_g` gradient Z table.
    const GRAD_Z: [f64; 16] = [
        0.0, 0.0, 0.0, 0.0, 1.0, 1.0, -1.0, -1.0, 1.0, 1.0, -1.0, -1.0, 0.0, 1.0, 0.0, -1.0,
    ];
    /// Initializes the random coordinate offsets and shuffled 512-entry permutation table
    /// matching `NoiseGeneratorImproved(Random)`.
    pub fn new(rng: &mut WorldGenRng) -> Self {
        let ([x_coord, y_coord, z_coord], permutations) = noise_seed(rng);
        Self {
            permutations,
            x_coord,
            y_coord,
            z_coord,
        }
    }

    #[inline]
    pub const fn lerp(t: f64, a: f64, b: f64) -> f64 {
        a + t * (b - a)
    }

    /// Exact Ken Perlin quintic fade curve `6t^5 - 15t^4 + 10t^3`.
    #[inline]
    pub const fn fade(t: f64) -> f64 {
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }

    /// Exact `NoiseGeneratorImproved.func_76309_a` (branchless table lookup — zero mispredicts!).
    #[inline(always)]
    pub const fn grad_2d(hash: i32, x: f64, z: f64) -> f64 {
        let idx = (hash & 15) as usize;
        Self::GRAD_X[idx] * x + Self::GRAD_Z[idx] * z
    }

    /// Exact `NoiseGeneratorImproved.grad` (branchless table lookup — zero mispredicts!).
    #[inline(always)]
    pub const fn grad(hash: i32, x: f64, y: f64, z: f64) -> f64 {
        let idx = (hash & 15) as usize;
        Self::GRAD_X[idx] * x + Self::GRAD_Y[idx] * y + Self::GRAD_Z[idx] * z
    }

    #[inline]
    fn axis(value: f64) -> (usize, f64, f64) {
        let integer = valkyria_core::jmath::floor_double(value);
        let fraction = value - integer as f64;
        ((integer & 0xFF) as usize, fraction, Self::fade(fraction))
    }

    /// Interpolation along Y reuses the four X blends until the *wrapped*
    /// lattice index changes. This deliberately uses the first sample in
    /// that cell, even when later samples have different fractional heights.
    #[inline]
    fn populate_volume(
        &self,
        out: &mut [f64],
        [x_size, y_size, z_size]: [usize; 3],
        inv_scale: f64,
        x_axis: impl Fn(usize) -> (usize, f64, f64),
        y_axis: impl Fn(usize) -> (usize, f64, f64),
        z_axis: impl Fn(usize) -> (usize, f64, f64),
    ) {
        let perm = &self.permutations;
        let mut idx = 0usize;
        for lx in 0..x_size {
            let (px, x, u) = x_axis(lx);
            let x_m1 = x - 1.0;
            let p_x0 = perm[px] as usize;
            let p_x1 = perm[px + 1] as usize;
            for lz in 0..z_size {
                let (pz, z, w) = z_axis(lz);
                let z_m1 = z - 1.0;
                let mut prev_py = usize::MAX;
                let mut l1 = 0.0;
                let mut l2 = 0.0;
                let mut l3 = 0.0;
                let mut l4 = 0.0;
                for ly in 0..y_size {
                    let (py_u, y, v) = y_axis(ly);
                    if py_u != prev_py {
                        prev_py = py_u;
                        let a = p_x0 + py_u;
                        let aa = perm[a] as usize + pz;
                        let ab = perm[a + 1] as usize + pz;
                        let b = p_x1 + py_u;
                        let ba = perm[b] as usize + pz;
                        let bb = perm[b + 1] as usize + pz;
                        let y_m1 = y - 1.0;

                        l1 = Self::lerp(
                            u,
                            Self::grad(perm[aa] as i32, x, y, z),
                            Self::grad(perm[ba] as i32, x_m1, y, z),
                        );
                        l2 = Self::lerp(
                            u,
                            Self::grad(perm[ab] as i32, x, y_m1, z),
                            Self::grad(perm[bb] as i32, x_m1, y_m1, z),
                        );
                        l3 = Self::lerp(
                            u,
                            Self::grad(perm[aa + 1] as i32, x, y, z_m1),
                            Self::grad(perm[ba + 1] as i32, x_m1, y, z_m1),
                        );
                        l4 = Self::lerp(
                            u,
                            Self::grad(perm[ab + 1] as i32, x, y_m1, z_m1),
                            Self::grad(perm[bb + 1] as i32, x_m1, y_m1, z_m1),
                        );
                    }

                    let y1 = Self::lerp(v, l1, l2);
                    let y2 = Self::lerp(v, l3, l4);
                    let val = Self::lerp(w, y1, y2);
                    out[idx] += val * inv_scale;
                    idx += 1;
                }
            }
        }
    }

    /// Exact port of `NoiseGeneratorImproved.populateNoiseArray`, accumulating scaled Perlin
    /// samples into `out` in `(x, z, y)` order (or `(x, z)` order when `y_size == 1`).
    #[allow(clippy::too_many_arguments)]
    pub fn populate_noise_array(
        &self,
        out: &mut [f64],
        x_offset: f64,
        y_offset: f64,
        z_offset: f64,
        x_size: usize,
        y_size: usize,
        z_size: usize,
        x_scale: f64,
        y_scale: f64,
        z_scale: f64,
        noise_scale: f64,
    ) {
        let inv_scale = 1.0 / noise_scale;
        let perm = &self.permutations;
        let total = x_size * y_size * z_size;
        assert!(out.len() >= total);

        let x_axis = |i: usize| Self::axis(x_offset + (i as f64) * x_scale + self.x_coord);
        let y_axis = |i: usize| Self::axis(y_offset + (i as f64) * y_scale + self.y_coord);
        let z_axis = |i: usize| Self::axis(z_offset + (i as f64) * z_scale + self.z_coord);
        let size = [x_size, y_size, z_size];

        if y_size == 1 {
            // The flat path ignores Y entirely, including the generator offset.
            let mut idx = 0usize;
            for lx in 0..x_size {
                let (px, x, u) = x_axis(lx);
                let pa = perm[perm[px] as usize] as usize;
                let pb = perm[perm[px + 1] as usize] as usize;
                for lz in 0..z_size {
                    let (pz, z, w) = z_axis(lz);
                    let aa = pa + pz;
                    let ba = pb + pz;

                    let l1 = Self::lerp(
                        u,
                        Self::grad_2d(perm[aa] as i32, x, z),
                        Self::grad(perm[ba] as i32, x - 1.0, 0.0, z),
                    );
                    let l2 = Self::lerp(
                        u,
                        Self::grad(perm[aa + 1] as i32, x, 0.0, z - 1.0),
                        Self::grad(perm[ba + 1] as i32, x - 1.0, 0.0, z - 1.0),
                    );
                    let val = Self::lerp(w, l1, l2);
                    out[idx] += val * inv_scale;
                    idx += 1;
                }
            }
            return;
        }

        // Standard terrain requests fit stack tables. Larger requests use
        // the same volume traversal with on-demand coordinates.
        if y_size <= 33 && z_size <= 16 {
            let mut z_tab = [(0, 0.0, 0.0); 16];
            let mut y_tab = [(0, 0.0, 0.0); 33];
            for (i, slot) in z_tab[..z_size].iter_mut().enumerate() {
                *slot = z_axis(i);
            }
            for (i, slot) in y_tab[..y_size].iter_mut().enumerate() {
                *slot = y_axis(i);
            }
            self.populate_volume_tab(out, x_size, y_size, z_size, inv_scale, x_axis, &y_tab[..y_size], &z_tab[..z_size], None);
        } else {
            self.populate_volume(out, size, inv_scale, x_axis, y_axis, z_axis);
        }
    }

    /// Masked variant of [`Self::populate_noise_array`] for `y_size <= 33, z_size <= 16`:
    /// evaluates ONLY `ly` bits set in `col_masks[lx * z_size + lz]` while preserving Mojang's
    /// exact first-sample-in-cell `prev_py` carryover quirk 100% bit-for-bit!
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn populate_noise_array_masked(
        &self,
        out: &mut [f64],
        x_offset: f64,
        y_offset: f64,
        z_offset: f64,
        x_size: usize,
        y_size: usize,
        z_size: usize,
        x_scale: f64,
        y_scale: f64,
        z_scale: f64,
        noise_scale: f64,
        col_masks: &[u64],
    ) {
        debug_assert!(y_size > 1 && y_size <= 33 && z_size <= 16);
        let inv_scale = 1.0 / noise_scale;
        let x_axis = |i: usize| Self::axis(x_offset + (i as f64) * x_scale + self.x_coord);
        let y_axis = |i: usize| Self::axis(y_offset + (i as f64) * y_scale + self.y_coord);
        let z_axis = |i: usize| Self::axis(z_offset + (i as f64) * z_scale + self.z_coord);
        let mut z_tab = [(0, 0.0, 0.0); 16];
        let mut y_tab = [(0, 0.0, 0.0); 33];
        for (i, slot) in z_tab[..z_size].iter_mut().enumerate() {
            *slot = z_axis(i);
        }
        for (i, slot) in y_tab[..y_size].iter_mut().enumerate() {
            *slot = y_axis(i);
        }
        self.populate_volume_tab(
            out,
            x_size,
            y_size,
            z_size,
            inv_scale,
            x_axis,
            &y_tab[..y_size],
            &z_tab[..z_size],
            Some(col_masks),
        );
    }

    #[allow(clippy::too_many_arguments)]
    #[inline]
    fn populate_volume_tab(
        &self,
        out: &mut [f64],
        x_size: usize,
        y_size: usize,
        z_size: usize,
        inv_scale: f64,
        x_axis: impl Fn(usize) -> (usize, f64, f64),
        y_tab: &[(usize, f64, f64)],
        z_tab: &[(usize, f64, f64)],
        col_masks: Option<&[u64]>,
    ) {
        #[derive(Clone, Copy)]
        struct YRun {
            py_u: usize,
            y: f64,
            y_m1: f64,
            mask: u64,
        }
        let perm = &self.permutations;
        let mut runs = [YRun { py_u: 0, y: 0.0, y_m1: 0.0, mask: 0 }; 33];
        let mut n_runs = 0usize;
        let mut prev_py = usize::MAX;
        for (ly, &(py_u, y, _)) in y_tab.iter().enumerate() {
            if py_u != prev_py {
                prev_py = py_u;
                runs[n_runs] = YRun {
                    py_u,
                    y,
                    y_m1: y - 1.0,
                    mask: 1u64 << ly,
                };
                n_runs += 1;
            } else {
                runs[n_runs - 1].mask |= 1u64 << ly;
            }
        }
        let all_bits = if y_size == 64 { u64::MAX } else { (1u64 << y_size) - 1 };

        if n_runs == y_size {
            // Fast path (high-frequency octaves — 10 of 16 in Overworld!): every `ly` is an
            // independent lattice Y-cell, so iterate directly over set bits of `col_mask`.
            for lx in 0..x_size {
                let (px, x, u) = x_axis(lx);
                let x_m1 = x - 1.0;
                let p_x0 = perm[px] as usize;
                let p_x1 = perm[px + 1] as usize;
                for (lz, &(pz, z, w)) in z_tab.iter().enumerate() {
                    let col_idx = lx * z_size + lz;
                    let mut active = match col_masks {
                        Some(m) => m[col_idx],
                        None => all_bits,
                    };
                    if active == 0 {
                        continue;
                    }
                    let z_m1 = z - 1.0;
                    let col_base = col_idx * y_size;
                    while active != 0 {
                        let ly = active.trailing_zeros() as usize;
                        active &= active - 1;
                        let (py_u, y, v) = y_tab[ly];
                        let y_m1 = y - 1.0;
                        let a = p_x0 + py_u;
                        let aa = perm[a] as usize + pz;
                        let ab = perm[a + 1] as usize + pz;
                        let b = p_x1 + py_u;
                        let ba = perm[b] as usize + pz;
                        let bb = perm[b + 1] as usize + pz;

                        let l1 = Self::lerp(
                            u,
                            Self::grad(perm[aa] as i32, x, y, z),
                            Self::grad(perm[ba] as i32, x_m1, y, z),
                        );
                        let l2 = Self::lerp(
                            u,
                            Self::grad(perm[ab] as i32, x, y_m1, z),
                            Self::grad(perm[bb] as i32, x_m1, y_m1, z),
                        );
                        let l3 = Self::lerp(
                            u,
                            Self::grad(perm[aa + 1] as i32, x, y, z_m1),
                            Self::grad(perm[ba + 1] as i32, x_m1, y, z_m1),
                        );
                        let l4 = Self::lerp(
                            u,
                            Self::grad(perm[ab + 1] as i32, x, y_m1, z_m1),
                            Self::grad(perm[bb + 1] as i32, x_m1, y_m1, z_m1),
                        );
                        let y1 = Self::lerp(v, l1, l2);
                        let y2 = Self::lerp(v, l3, l4);
                        out[col_base + ly] += Self::lerp(w, y1, y2) * inv_scale;
                    }
                }
            }
        } else {
            // Low-frequency octaves: consecutive `ly` share `py_u` -> compute `l1..l4` ONCE per
            // active run using the exact first `ly` of the run, skipping completely masked-off runs!
            let active_runs = &runs[..n_runs];
            for lx in 0..x_size {
                let (px, x, u) = x_axis(lx);
                let x_m1 = x - 1.0;
                let p_x0 = perm[px] as usize;
                let p_x1 = perm[px + 1] as usize;
                for (lz, &(pz, z, w)) in z_tab.iter().enumerate() {
                    let col_idx = lx * z_size + lz;
                    let col_mask = match col_masks {
                        Some(m) => m[col_idx],
                        None => all_bits,
                    };
                    if col_mask == 0 {
                        continue;
                    }
                    let z_m1 = z - 1.0;
                    let col_base = col_idx * y_size;
                    for run in active_runs {
                        let mut active = col_mask & run.mask;
                        if active == 0 {
                            continue;
                        }
                        let a = p_x0 + run.py_u;
                        let aa = perm[a] as usize + pz;
                        let ab = perm[a + 1] as usize + pz;
                        let b = p_x1 + run.py_u;
                        let ba = perm[b] as usize + pz;
                        let bb = perm[b + 1] as usize + pz;
                        let y = run.y;
                        let y_m1 = run.y_m1;

                        let l1 = Self::lerp(
                            u,
                            Self::grad(perm[aa] as i32, x, y, z),
                            Self::grad(perm[ba] as i32, x_m1, y, z),
                        );
                        let l2 = Self::lerp(
                            u,
                            Self::grad(perm[ab] as i32, x, y_m1, z),
                            Self::grad(perm[bb] as i32, x_m1, y_m1, z),
                        );
                        let l3 = Self::lerp(
                            u,
                            Self::grad(perm[aa + 1] as i32, x, y, z_m1),
                            Self::grad(perm[ba + 1] as i32, x_m1, y, z_m1),
                        );
                        let l4 = Self::lerp(
                            u,
                            Self::grad(perm[ab + 1] as i32, x, y_m1, z_m1),
                            Self::grad(perm[bb + 1] as i32, x_m1, y_m1, z_m1),
                        );
                        while active != 0 {
                            let ly = active.trailing_zeros() as usize;
                            active &= active - 1;
                            let v = y_tab[ly].2;
                            let y1 = Self::lerp(v, l1, l2);
                            let y2 = Self::lerp(v, l3, l4);
                            out[col_base + ly] += Self::lerp(w, y1, y2) * inv_scale;
                        }
                    }
                }
            }
        }
    }
}

/// Reduce only the integer part of horizontal offsets using Java's signed remainder.
#[inline]
fn wrapped_offset(offset: i32, frequency: f64, scale: f64) -> f64 {
    let value = offset as f64 * frequency * scale;
    let integer = floor_double_long(value);
    (value - integer as f64) + (integer % 16_777_216) as f64
}

/// Exact port of `net.minecraft.world.gen.NoiseGeneratorOctaves` (multi-octave fBm).
#[derive(Debug, Clone)]
pub struct NoiseGeneratorOctaves {
    generators: Vec<NoiseGeneratorImproved>,
}

impl NoiseGeneratorOctaves {
    /// Creates an `octaves`-layer Perlin noise generator consuming RNG state identically
    /// to `new NoiseGeneratorOctaves(rand, octaves)`.
    pub fn new(rng: &mut WorldGenRng, octaves: usize) -> Self {
        let mut generators = Vec::with_capacity(octaves);
        for _ in 0..octaves {
            generators.push(NoiseGeneratorImproved::new(rng));
        }
        Self { generators }
    }

    /// Returns the number of octaves.
    #[inline]
    pub fn octaves(&self) -> usize {
        self.generators.len()
    }

    /// Zero-allocation slice variant of [`Self::generate_noise_octaves`].
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn generate_noise_octaves_into(
        &self,
        buf: &mut [f64],
        x_offset: i32,
        y_offset: i32,
        z_offset: i32,
        x_size: usize,
        y_size: usize,
        z_size: usize,
        x_scale: f64,
        y_scale: f64,
        z_scale: f64,
    ) {
        let len = x_size * y_size * z_size;
        let out = &mut buf[..len];
        out.fill(0.0);

        let mut freq = 1.0f64;
        for octave in &self.generators {
            let dx = wrapped_offset(x_offset, freq, x_scale);
            let dy = (y_offset as f64) * freq * y_scale;
            let dz = wrapped_offset(z_offset, freq, z_scale);

            octave.populate_noise_array(
                out,
                dx,
                dy,
                dz,
                x_size,
                y_size,
                z_size,
                x_scale * freq,
                y_scale * freq,
                z_scale * freq,
                freq,
            );
            freq /= 2.0;
        }
    }

    /// Masked zero-allocation slice variant of [`Self::generate_noise_octaves_into`] for
    /// `y_size <= 33, z_size <= 16`: only accumulates into `(lx, lz, ly)` positions whose bit is
    /// set in `col_masks[lx * z_size + lz]`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn generate_noise_octaves_into_masked(
        &self,
        buf: &mut [f64],
        x_offset: i32,
        y_offset: i32,
        z_offset: i32,
        x_size: usize,
        y_size: usize,
        z_size: usize,
        x_scale: f64,
        y_scale: f64,
        z_scale: f64,
        col_masks: &[u64],
    ) {
        let len = x_size * y_size * z_size;
        let out = &mut buf[..len];
        out.fill(0.0);

        let mut freq = 1.0f64;
        for octave in &self.generators {
            let dx = wrapped_offset(x_offset, freq, x_scale);
            let dy = (y_offset as f64) * freq * y_scale;
            let dz = wrapped_offset(z_offset, freq, z_scale);

            octave.populate_noise_array_masked(
                out,
                dx,
                dy,
                dz,
                x_size,
                y_size,
                z_size,
                x_scale * freq,
                y_scale * freq,
                z_scale * freq,
                freq,
                col_masks,
            );
            freq /= 2.0;
        }
    }

    /// Exact port of `NoiseGeneratorOctaves.generateNoiseOctaves` (3D).
    #[allow(clippy::too_many_arguments)]
    pub fn generate_noise_octaves(
        &self,
        out: Option<Vec<f64>>,
        x_offset: i32,
        y_offset: i32,
        z_offset: i32,
        x_size: usize,
        y_size: usize,
        z_size: usize,
        x_scale: f64,
        y_scale: f64,
        z_scale: f64,
    ) -> Vec<f64> {
        let len = x_size * y_size * z_size;
        let mut buf = match out {
            Some(v) if v.len() == len => v,
            _ => vec![0.0; len],
        };
        self.generate_noise_octaves_into(
            &mut buf, x_offset, y_offset, z_offset, x_size, y_size, z_size, x_scale, y_scale, z_scale,
        );
        buf
    }

    /// Exact port of 2D `NoiseGeneratorOctaves.generateNoiseOctaves` overload (`y_offset = 10`, `y_size = 1`).
    #[allow(clippy::too_many_arguments)]
    pub fn generate_noise_octaves_2d(
        &self,
        out: Option<Vec<f64>>,
        x_offset: i32,
        z_offset: i32,
        x_size: usize,
        z_size: usize,
        x_scale: f64,
        z_scale: f64,
        _exponent: f64,
    ) -> Vec<f64> {
        self.generate_noise_octaves(out, x_offset, 10, z_offset, x_size, 1, z_size, x_scale, 1.0, z_scale)
    }
}
