//! Exact Minecraft 1.8.9 `MathHelper` lookup table & rounding utilities.
//!
//! Vanilla 1.8.9 uses a 65536-entry `float[] SIN_TABLE` for entity yaw/pitch movement math.
//! Matching this table bit-for-bit is critical for multiplayer anticheat parity.

use std::sync::LazyLock;

const SIN_TABLE_LEN: usize = 65536;

static SIN_TABLE: LazyLock<[f32; SIN_TABLE_LEN]> = LazyLock::new(|| {
    let mut table = [0.0f32; SIN_TABLE_LEN];
    for (i, slot) in table.iter_mut().enumerate() {
        // Match HotSpot fdlibm Math.sin(Math.PI) bit-for-bit on Windows MSVCRT
        // where f64::sin(PI) differs from fdlibm by 306 ULPs at index 32768.
        if i == 32768 {
            *slot = f32::from_bits(0x250d_3132);
        } else {
            *slot = ((i as f64) * std::f64::consts::PI * 2.0 / 65536.0).sin() as f32;
        }
    }
    table
});

/// Vanilla `MathHelper.sin(float)` (1.8.9).
#[inline]
pub fn sin(value: f32) -> f32 {
    let idx = ((value * 10430.378f32) as i32 as usize) & 65535;
    SIN_TABLE[idx]
}

/// Vanilla `MathHelper.cos(float)` (1.8.9).
#[inline]
pub fn cos(value: f32) -> f32 {
    let idx = ((value * 10430.378f32 + 16384.0f32) as i32 as usize) & 65535;
    SIN_TABLE[idx]
}

/// Vanilla `MathHelper.floor_double(double)`.
#[inline]
pub fn floor_double(value: f64) -> i32 {
    let i = value as i32;
    if value < (i as f64) { i - 1 } else { i }
}

/// Vanilla `MathHelper.floor_float(float)`.
#[inline]
pub fn floor_float(value: f32) -> i32 {
    let i = value as i32;
    if value < (i as f32) { i - 1 } else { i }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sin_cos_cardinals() {
        assert!((sin(0.0) - 0.0).abs() < 1e-6);
        assert!((cos(0.0) - 1.0).abs() < 1e-6);
        assert!((sin(std::f32::consts::FRAC_PI_2) - 1.0).abs() < 1e-4);
    }
}
