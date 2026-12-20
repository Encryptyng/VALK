//! Java GenLayer seed mixing and cell-local random draws.

const LCG_MULT: i64 = 6_364_136_223_846_793_005;
const LCG_ADD: i64 = 1_442_695_040_888_963_407;

#[inline]
fn step_seed(s: i64, salt: i64) -> i64 {
    s.wrapping_mul(s.wrapping_mul(LCG_MULT).wrapping_add(LCG_ADD))
        .wrapping_add(salt)
}

#[inline]
pub(super) fn compute_base_seed(salt: i64) -> i64 {
    let s = step_seed(salt, salt);
    let s = step_seed(s, salt);
    step_seed(s, salt)
}

#[inline]
pub(super) fn compute_world_gen_seed(world_seed: i64, base_seed: i64) -> i64 {
    let s = step_seed(world_seed, base_seed);
    let s = step_seed(s, base_seed);
    step_seed(s, base_seed)
}

#[derive(Clone, Copy)]
pub(super) struct LayerRng {
    world_gen_seed: i64,
    chunk_seed: i64,
}

impl LayerRng {
    #[inline]
    pub(super) fn new(world_gen_seed: i64) -> Self {
        Self {
            world_gen_seed,
            chunk_seed: 0,
        }
    }

    #[inline]
    pub(super) fn init_chunk_seed(&mut self, x: i64, z: i64) {
        let mut s = self.world_gen_seed;
        s = step_seed(s, x);
        s = step_seed(s, z);
        s = step_seed(s, x);
        s = step_seed(s, z);
        self.chunk_seed = s;
    }

    #[inline]
    pub(super) fn next_int(&mut self, bound: i32) -> i32 {
        let mut i = ((self.chunk_seed >> 24) % (bound as i64)) as i32;
        if i < 0 {
            i += bound;
        }
        self.chunk_seed = step_seed(self.chunk_seed, self.world_gen_seed);
        i
    }

    /// Exact bit-identical equivalent of `next_int(bound)` when `bound` is a power of two
    /// (`mask = bound - 1`): avoids 64-bit signed division and negative-remainder fixup.
    #[inline(always)]
    pub(super) fn next_int_pow2_mask(&mut self, mask: i32) -> i32 {
        let i = ((self.chunk_seed >> 24) as i32) & mask;
        self.chunk_seed = step_seed(self.chunk_seed, self.world_gen_seed);
        i
    }

    #[inline(always)]
    pub(super) fn select_random_2(&mut self, a: i32, b: i32) -> i32 {
        if self.next_int_pow2_mask(1) == 0 { a } else { b }
    }

    #[inline(always)]
    pub(super) fn select_random_4(&mut self, a: i32, b: i32, c: i32, d: i32) -> i32 {
        match self.next_int_pow2_mask(3) {
            0 => a,
            1 => b,
            2 => c,
            _ => d,
        }
    }

    #[inline(always)]
    pub(super) fn select_mode_or_random(&mut self, a: i32, b: i32, c: i32, d: i32) -> i32 {
        if b == c && c == d {
            b
        } else if a == b {
            if c != d { a } else { self.select_random_4(a, b, c, d) }
        } else if a == c {
            if b != d { a } else { self.select_random_4(a, b, c, d) }
        } else if a == d {
            if b != c { a } else { self.select_random_4(a, b, c, d) }
        } else if b == c {
            b
        } else if b == d {
            b
        } else if c == d {
            c
        } else {
            self.select_random_4(a, b, c, d)
        }
    }
}
