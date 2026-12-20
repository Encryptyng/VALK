//! Exact Java `java.util.Random` 48-bit LCG (`0x5DEECE66D`, `+0xB`) and vanilla 1.8.9
//! 2D Simplex noise (`NoiseGeneratorSimplex`) shared across all workspace crates.

const JAVA_LCG_MULTIPLIER: u64 = 0x5DEE_CE66_D;
const JAVA_LCG_ADDEND: u64 = 0xB;
const JAVA_LCG_MASK: u64 = (1u64 << 48) - 1;

/// Compact 8-byte exact 48-bit `java.util.Random` LCG without Gaussian cache.
///
/// Use [`JavaLcg`] in hot loops or structs requiring `Eq`/`Hash` (worldgen, fluid/crop ticks,
/// biome noise); use [`JavaRandom`] when `next_gaussian()` is needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct JavaLcg {
    seed: u64,
}

impl JavaLcg {
    /// Creates a new LCG seeded identically to `new java.util.Random(seed)`.
    #[inline]
    #[must_use]
    pub const fn new(seed: i64) -> Self {
        Self {
            seed: ((seed as u64) ^ JAVA_LCG_MULTIPLIER) & JAVA_LCG_MASK,
        }
    }

    /// Creates a new LCG from an unsigned 64-bit seed (bit-cast identically to `i64`).
    #[inline]
    #[must_use]
    pub const fn from_u64(seed: u64) -> Self {
        Self::new(seed as i64)
    }

    /// Reseeds identically to `Random.setSeed(long seed)`.
    #[inline]
    pub fn set_seed(&mut self, seed: i64) {
        self.seed = ((seed as u64) ^ JAVA_LCG_MULTIPLIER) & JAVA_LCG_MASK;
    }

    /// Returns the raw 48-bit internal LCG state.
    #[inline]
    #[must_use]
    pub const fn raw_seed(&self) -> u64 {
        self.seed
    }

    /// Advances the LCG by one step and returns the top `bits` (`1..=32`) bits as `u32`.
    #[inline]
    pub fn next_bits(&mut self, bits: u32) -> u32 {
        self.seed = (self
            .seed
            .wrapping_mul(JAVA_LCG_MULTIPLIER)
            .wrapping_add(JAVA_LCG_ADDEND))
            & JAVA_LCG_MASK;
        (self.seed >> (48 - bits)) as u32
    }

    /// Exact `Random.next(int bits)` returning signed `i32`.
    #[inline]
    pub fn next(&mut self, bits: u32) -> i32 {
        self.next_bits(bits) as i32
    }

    /// Exact `Random.nextInt()` (unbounded signed 32-bit integer).
    #[inline]
    pub fn next_i32(&mut self) -> i32 {
        self.next(32)
    }

    /// Exact `Random.nextInt(int bound)` with Java power-of-two fast path & rejection sampling.
    #[inline]
    pub fn next_int(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "JavaLcg::next_int bound must be positive");
        let b = bound as u32;
        if (b & (b - 1)) == 0 {
            return (((b as u64) * (self.next_bits(31) as u64)) >> 31) as i32;
        }
        loop {
            let bits = self.next_bits(31) as i32;
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }

    /// Alias matching callers using `next_int_bound(bound: i32)`.
    #[inline]
    pub fn next_int_bound(&mut self, bound: i32) -> i32 {
        self.next_int(bound)
    }

    /// Exact `Random.nextInt(int bound)` for unsigned bounds `1..=i32::MAX as u32`.
    #[inline]
    pub fn next_int_u32(&mut self, bound: u32) -> u32 {
        if bound <= 1 {
            return 0;
        }
        self.next_int(bound as i32) as u32
    }

    /// Uniform inclusive integer in `min..=max`.
    #[inline]
    pub fn next_int_range(&mut self, min: u32, max: u32) -> u32 {
        if max <= min {
            return min;
        }
        min + self.next_int_u32(max - min + 1)
    }

    /// Exact `Random.nextLong()`.
    #[inline]
    pub fn next_long(&mut self) -> i64 {
        let hi = self.next(32) as i64;
        let lo = self.next(32) as i64;
        (hi << 32).wrapping_add(lo)
    }

    /// Exact `Random.nextBoolean()`.
    #[inline]
    pub fn next_boolean(&mut self) -> bool {
        self.next_bits(1) != 0
    }

    /// Exact `Random.nextFloat()`: uniform `f32` in `[0.0, 1.0)`.
    #[inline]
    pub fn next_float(&mut self) -> f32 {
        self.next_bits(24) as f32 / ((1u32 << 24) as f32)
    }

    /// Exact `Random.nextDouble()`: uniform `f64` in `[0.0, 1.0)`.
    #[inline]
    pub fn next_double(&mut self) -> f64 {
        let hi = (self.next_bits(26) as u64) << 27;
        let lo = self.next_bits(27) as u64;
        (hi + lo) as f64 / ((1u64 << 53) as f64)
    }

    /// Marsaglia polar Gaussian draw using this compact LCG without caching a spare sample
    /// (for callers holding an `Eq`-deriving `JavaLcg`; use [`JavaRandom::next_gaussian`]
    /// when exact two-sample Java caching is required).
    pub fn next_gaussian_stateless(&mut self) -> f64 {
        loop {
            let v1 = 2.0 * self.next_double() - 1.0;
            let v2 = 2.0 * self.next_double() - 1.0;
            let s = v1 * v1 + v2 * v2;
            if s > 0.0 && s < 1.0 {
                let mult = (-2.0 * s.ln() / s).sqrt();
                return v1 * mult;
            }
        }
    }

    /// Advances the 48-bit LCG by exactly `steps` steps in O(log steps) (100% bit-exact).
    #[inline]
    pub fn skip_steps(&mut self, mut steps: u64) {
        let mut cur_mul = JAVA_LCG_MULTIPLIER;
        let mut cur_add = JAVA_LCG_ADDEND;
        let mut acc_mul = 1u64;
        let mut acc_add = 0u64;
        while steps != 0 {
            if (steps & 1) != 0 {
                acc_mul = acc_mul.wrapping_mul(cur_mul) & JAVA_LCG_MASK;
                acc_add = (acc_add.wrapping_mul(cur_mul).wrapping_add(cur_add)) & JAVA_LCG_MASK;
            }
            cur_add = (cur_add.wrapping_mul(cur_mul).wrapping_add(cur_add)) & JAVA_LCG_MASK;
            cur_mul = cur_mul.wrapping_mul(cur_mul) & JAVA_LCG_MASK;
            steps >>= 1;
        }
        self.seed = (self.seed.wrapping_mul(acc_mul).wrapping_add(acc_add)) & JAVA_LCG_MASK;
    }

    /// Advances the RNG identically to calling `next_double()` `n` times (exact `2 * n` LCG steps).
    #[inline]
    pub fn skip_next_double_n(&mut self, n: usize) {
        if n > 0 {
            self.skip_steps((n as u64) * 2);
        }
    }

    /// Fast skip of `next_int(5)` (for vanilla bedrock loop fast-forward).
    #[inline]
    pub fn skip_next_int_5(&mut self) {
        loop {
            self.seed = self
                .seed
                .wrapping_mul(JAVA_LCG_MULTIPLIER)
                .wrapping_add(JAVA_LCG_ADDEND)
                & JAVA_LCG_MASK;
            let bits = (self.seed >> 17) as i32;
            if bits < 2_147_483_645 {
                return;
            }
        }
    }

    /// Computes exact `(A^k mod 2^48, C_k mod 2^48)` at compile time for parallel LCG stepping.
    const fn lcg_pow(k: usize) -> (u64, u64) {
        let mut m = 1u64;
        let mut a = 0u64;
        let mut i = 0usize;
        while i < k {
            m = m.wrapping_mul(JAVA_LCG_MULTIPLIER) & JAVA_LCG_MASK;
            a = a.wrapping_mul(JAVA_LCG_MULTIPLIER).wrapping_add(JAVA_LCG_ADDEND) & JAVA_LCG_MASK;
            i += 1;
        }
        (m, a)
    }

    /// Fast 16-way ILP parallel skip of `n` consecutive `next_int(5)` calls (100% bit-exact,
    /// falling back to scalar on the ~1.4e-9/step rejection path).
    #[inline]
    pub fn skip_next_int_5_n(&mut self, mut n: usize) {
        const P: [(u64, u64); 16] = [
            JavaLcg::lcg_pow(1),
            JavaLcg::lcg_pow(2),
            JavaLcg::lcg_pow(3),
            JavaLcg::lcg_pow(4),
            JavaLcg::lcg_pow(5),
            JavaLcg::lcg_pow(6),
            JavaLcg::lcg_pow(7),
            JavaLcg::lcg_pow(8),
            JavaLcg::lcg_pow(9),
            JavaLcg::lcg_pow(10),
            JavaLcg::lcg_pow(11),
            JavaLcg::lcg_pow(12),
            JavaLcg::lcg_pow(13),
            JavaLcg::lcg_pow(14),
            JavaLcg::lcg_pow(15),
            JavaLcg::lcg_pow(16),
        ];
        if n == 0 {
            return;
        }
        let orig = self.seed;
        let orig_n = n;
        let mut cur = orig;
        let mut rej = 0u32;
        while n >= 16 {
            for &(m, a) in &P[..15] {
                let s = cur.wrapping_mul(m).wrapping_add(a);
                rej |= (((s >> 17) as u32) & 0x7FFF_FFFF) + 3;
            }
            let (m16, a16) = P[15];
            cur = cur.wrapping_mul(m16).wrapping_add(a16);
            rej |= (((cur >> 17) as u32) & 0x7FFF_FFFF) + 3;
            n -= 16;
        }
        if n > 0 {
            for &(m, a) in &P[..n - 1] {
                let s = cur.wrapping_mul(m).wrapping_add(a);
                rej |= (((s >> 17) as u32) & 0x7FFF_FFFF) + 3;
            }
            let (mn, an) = P[n - 1];
            cur = cur.wrapping_mul(mn).wrapping_add(an);
            rej |= (((cur >> 17) as u32) & 0x7FFF_FFFF) + 3;
        }
        if (rej & 0x8000_0000) == 0 {
            self.seed = cur & JAVA_LCG_MASK;
        } else {
            self.seed = orig;
            for _ in 0..orig_n {
                self.skip_next_int_5();
            }
        }
    }

    /// Fast 16-way ILP skip of 16 consecutive `next_int(5)` calls (100% bit-exact).
    #[inline]
    pub fn skip_next_int_5_x16(&mut self) {
        self.skip_next_int_5_n(16);
    }

    /// Fast skip of 11 consecutive `next_int(5)` calls (`y = 15..=5` in `sy = 0`, 100% bit-exact).
    #[inline]
    pub fn skip_next_int_5_x11(&mut self) {
        self.skip_next_int_5_n(11);
    }
}

/// Full `java.util.Random` implementation including exact Marsaglia polar `next_gaussian()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JavaRandom {
    lcg: JavaLcg,
    next_next_gaussian: f64,
    have_next_next_gaussian: bool,
}

impl JavaRandom {
    /// Creates a new `java.util.Random` seeded identically to `new Random(seed)`.
    #[inline]
    #[must_use]
    pub const fn new(seed: i64) -> Self {
        Self {
            lcg: JavaLcg::new(seed),
            next_next_gaussian: 0.0,
            have_next_next_gaussian: false,
        }
    }

    /// Creates a new `JavaRandom` from an unsigned 64-bit seed.
    #[inline]
    #[must_use]
    pub const fn from_u64(seed: u64) -> Self {
        Self::new(seed as i64)
    }

    /// Resets the PRNG state identically to `Random.setSeed(long seed)`.
    #[inline]
    pub fn set_seed(&mut self, seed: i64) {
        self.lcg.set_seed(seed);
        self.have_next_next_gaussian = false;
    }

    /// Returns the raw 48-bit internal LCG state.
    #[inline]
    #[must_use]
    pub const fn raw_seed(&self) -> u64 {
        self.lcg.raw_seed()
    }

    #[inline]
    pub fn next_bits(&mut self, bits: u32) -> u32 {
        self.lcg.next_bits(bits)
    }

    #[inline]
    pub fn next(&mut self, bits: u32) -> i32 {
        self.lcg.next(bits)
    }

    #[inline]
    pub fn next_i32(&mut self) -> i32 {
        self.lcg.next_i32()
    }

    #[inline]
    pub fn next_int(&mut self, bound: i32) -> i32 {
        self.lcg.next_int(bound)
    }

    #[inline]
    pub fn next_int_bound(&mut self, bound: i32) -> i32 {
        self.lcg.next_int(bound)
    }

    #[inline]
    pub fn next_int_u32(&mut self, bound: u32) -> u32 {
        self.lcg.next_int_u32(bound)
    }

    #[inline]
    pub fn next_int_range(&mut self, min: u32, max: u32) -> u32 {
        self.lcg.next_int_range(min, max)
    }

    #[inline]
    pub fn next_long(&mut self) -> i64 {
        self.lcg.next_long()
    }

    #[inline]
    pub fn next_boolean(&mut self) -> bool {
        self.lcg.next_boolean()
    }

    #[inline]
    pub fn next_float(&mut self) -> f32 {
        self.lcg.next_float()
    }

    #[inline]
    pub fn next_double(&mut self) -> f64 {
        self.lcg.next_double()
    }

    /// Exact `Random.nextGaussian()` (Marsaglia polar method).
    pub fn next_gaussian(&mut self) -> f64 {
        if self.have_next_next_gaussian {
            self.have_next_next_gaussian = false;
            return self.next_next_gaussian;
        }
        loop {
            let v1 = 2.0 * self.next_double() - 1.0;
            let v2 = 2.0 * self.next_double() - 1.0;
            let s = v1 * v1 + v2 * v2;
            if s < 1.0 && s != 0.0 {
                let multiplier = (-2.0 * s.ln() / s).sqrt();
                self.next_next_gaussian = v2 * multiplier;
                self.have_next_next_gaussian = true;
                return v1 * multiplier;
            }
        }
    }
}

/// Exact vanilla 1.8.9 1-octave 2D `NoiseGeneratorSimplex` (used for Swampland grass dither
/// and biome temperature/foliage noise).
#[derive(Debug, Clone)]
pub struct SimplexNoise2d {
    perm: [u8; 512],
}

impl SimplexNoise2d {
    /// Constructs a 1-octave 2D Simplex table seeded identically to
    /// `new NoiseGeneratorSimplex(new Random(seed))`.
    #[must_use]
    pub fn new(seed: i64) -> Self {
        let mut rng = JavaLcg::new(seed);
        // Consume 3 offset doubles matching `NoiseGeneratorSimplex(Random)`.
        let _ = rng.next_double();
        let _ = rng.next_double();
        let _ = rng.next_double();
        let mut perm = [0u8; 512];
        for (i, slot) in perm[..256].iter_mut().enumerate() {
            *slot = i as u8;
        }
        for i in 0..256usize {
            let j = rng.next_int(256 - i as i32) as usize + i;
            perm.swap(i, j);
            perm[i + 256] = perm[i];
        }
        Self { perm }
    }

    #[inline]
    fn fast_floor(v: f64) -> i32 {
        if v > 0.0 { v as i32 } else { (v as i32) - 1 }
    }

    /// Evaluates `NoiseGeneratorSimplex.func_151605_a(x, y)`.
    #[must_use]
    pub fn sample_2d(&self, x: f64, y: f64) -> f64 {
        const GRADS: [[f64; 2]; 12] = [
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
        ];
        const SQRT_3: f64 = 1.732_050_807_568_877_2;
        const F2: f64 = 0.5 * (SQRT_3 - 1.0);
        const G2: f64 = (3.0 - SQRT_3) / 6.0;

        let s = (x + y) * F2;
        let i = Self::fast_floor(x + s);
        let j = Self::fast_floor(y + s);
        let t = (i + j) as f64 * G2;
        let x0 = x - (i as f64 - t);
        let y0 = y - (j as f64 - t);

        let (i1, j1) = if x0 > y0 { (1usize, 0usize) } else { (0usize, 1usize) };
        let x1 = x0 - i1 as f64 + G2;
        let y1 = y0 - j1 as f64 + G2;
        let x2 = x0 - 1.0 + 2.0 * G2;
        let y2 = y0 - 1.0 + 2.0 * G2;

        let ii = (i & 255) as usize;
        let jj = (j & 255) as usize;
        let gi0 = (self.perm[ii + self.perm[jj] as usize] as usize) % 12;
        let gi1 = (self.perm[ii + i1 + self.perm[jj + j1] as usize] as usize) % 12;
        let gi2 = (self.perm[ii + 1 + self.perm[jj + 1] as usize] as usize) % 12;

        let n0 = {
            let mut t0 = 0.5 - x0 * x0 - y0 * y0;
            if t0 < 0.0 {
                0.0
            } else {
                t0 *= t0;
                t0 * t0 * (GRADS[gi0][0] * x0 + GRADS[gi0][1] * y0)
            }
        };
        let n1 = {
            let mut t1 = 0.5 - x1 * x1 - y1 * y1;
            if t1 < 0.0 {
                0.0
            } else {
                t1 *= t1;
                t1 * t1 * (GRADS[gi1][0] * x1 + GRADS[gi1][1] * y1)
            }
        };
        let n2 = {
            let mut t2 = 0.5 - x2 * x2 - y2 * y2;
            if t2 < 0.0 {
                0.0
            } else {
                t2 *= t2;
                t2 * t2 * (GRADS[gi2][0] * x2 + GRADS[gi2][1] * y2)
            }
        };
        70.0 * (n0 + n1 + n2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches_reference_jdk_sequence() {
        let mut r = JavaRandom::new(12345);
        assert_eq!(r.next_int(100), 51);
        assert_eq!(r.next_int(100), 80);
        assert_eq!(r.next_int(100), 41);
        let g1 = r.next_gaussian();
        let g2 = r.next_gaussian();
        assert!(g1.is_finite() && g2.is_finite() && g1 != g2);
    }

    #[test]
    fn simplex_noise_2d_is_deterministic_and_bounded() {
        let s = SimplexNoise2d::new(2345);
        let v = s.sample_2d(10.0 * 0.0225, -42.0 * 0.0225);
        assert!(v.is_finite() && (-1.5..=1.5).contains(&v));
        assert_eq!(v, s.sample_2d(10.0 * 0.0225, -42.0 * 0.0225));
    }

    #[test]
    fn skip_next_int_5_n_matches_scalar_including_rejection_boundary() {
        // Compute modular inverse of JAVA_LCG_MULTIPLIER mod 2^48 to craft exact seeds
        // whose k-th step hits `bits == 0x7FFF_FFFC..=0x7FFF_FFFF`.
        let inv_a: u64 = {
            let mut x = 1u64;
            for _ in 0..48 {
                x = x.wrapping_mul(2u64.wrapping_sub(JAVA_LCG_MULTIPLIER.wrapping_mul(x)));
            }
            x & JAVA_LCG_MASK
        };
        let step_back = |mut s: u64, steps: usize| -> u64 {
            for _ in 0..steps {
                s = s.wrapping_sub(JAVA_LCG_ADDEND).wrapping_mul(inv_a) & JAVA_LCG_MASK;
            }
            s
        };

        for &n in &[0usize, 1, 7, 8, 11, 15, 16, 17, 24, 31, 32, 64, 128, 251] {
            for seed in [0i64, 1, 42, -987654321, 0x0BAD_F00D_1234_5678] {
                let mut fast = JavaLcg::new(seed);
                let mut slow = JavaLcg::new(seed);
                fast.skip_next_int_5_n(n);
                for _ in 0..n {
                    let _ = slow.next_int(5);
                }
                assert_eq!(fast.raw_seed(), slow.raw_seed(), "mismatch for n={n}, seed={seed}");
            }
        }

        // Crafted seeds hitting rejection boundary at step 1, step 8, step 248, and step 251!
        for &hit_step in &[1usize, 4, 8, 9, 16, 100, 248, 249, 251] {
            for &bits in &[0x7FFF_FFFCu64, 0x7FFF_FFFD, 0x7FFF_FFFE, 0x7FFF_FFFF] {
                let target_state = (bits << 17) | 0x1_ABCD;
                let init_raw = step_back(target_state, hit_step);
                let mut fast = JavaLcg { seed: init_raw };
                let mut slow = JavaLcg { seed: init_raw };
                fast.skip_next_int_5_n(251);
                for _ in 0..251 {
                    let _ = slow.next_int(5);
                }
                assert_eq!(
                    fast.raw_seed(),
                    slow.raw_seed(),
                    "rejection mismatch at hit_step={hit_step}, bits=0x{bits:x}"
                );
            }
        }
    }
}
